-- Derive an independent, portable report in memory. No project overrides are applied.
CREATE TABLE scenarios AS
SELECT c.ref AS owner, c.path AS skill, s.properties->>'SkillID' AS package_id,
       e.reference IS NOT NULL AS indexed, s.properties AS explicit_properties
FROM classes c JOIN skills s ON s.ref=c.ref
LEFT JOIN project.effects e ON e.path=c.path AND e.base='Engine.L2SkillEffect'
WHERE c.base='Engine.L2SkillEffect';
CREATE UNIQUE INDEX scenario_path ON scenarios(skill COLLATE NOCASE);
CREATE UNIQUE INDEX scenario_owner ON scenarios(owner);

CREATE TABLE variants AS
SELECT s.skill, v.skill_id, c.title, v.cast_style, v.range_cm, v.cast_time, v.recovery,
       a.code, b.loop_slot, b.first, b.second, b.third, count(*) AS level_rows
FROM project.skill_variants v JOIN scenarios s ON s.skill=v.effect COLLATE NOCASE
JOIN project.skill_choices a USING(row_no)
LEFT JOIN project.animation_combos b USING(code)
LEFT JOIN project.skill_catalog c ON c.effect=v.effect AND c.skill_id=v.skill_id
GROUP BY s.skill,v.skill_id,c.title,v.cast_style,v.range_cm,v.cast_time,v.recovery,a.code;
CREATE INDEX variant_skill ON variants(skill);
CREATE INDEX variant_id ON variants(skill_id);

CREATE TABLE launches AS
SELECT s.skill, l.ref, o.name, p.parameters->>'Action' AS phase,
       e.child, e.simple, c.base AS child_base, c.props AS child_defaults,
       f.path IS NOT NULL AS indexed_child, fs.path IS NOT NULL AS indexed_simple,
       CASE
            WHEN e.child IS NOT NULL AND c.path IS NULL THEN 'missing_export'
            WHEN c.props->>'bUseQuake'=1 THEN 'quake'
            WHEN c.base='Engine.NSkillProjectile' AND c.props IS NOT NULL THEN 'projectile'
            WHEN f.path IS NOT NULL THEN 'indexed'
            WHEN e.child IS NOT NULL THEN 'other_class'
            WHEN l.properties->>'EffectPawnClassID' IS NOT NULL THEN 'pawn'
            WHEN l.properties->>'EtcEffect' IS NOT NULL THEN 'etc'
            WHEN l.properties->>'bChangeHand'=1 THEN 'change_hand'
            WHEN l.properties->>'BR_Tag' IS NOT NULL THEN 'tag'
            ELSE 'no_class' END AS kind,
       l.properties->>'EffectPawnClassID' AS pawn_id, l.properties->>'SequenceName' AS pawn_sequence,
       et.label AS special, ep.label AS special_param,
       p.parameters->>'AttachOn' AS attachment,e.bone,e.scale,
       p.parameters->>'bSpawnOnTarget' AS spawn_target,
       p.parameters->>'bRelativeToCylinder' AS relative,
       coalesce(p.parameters->>'bOnMultiTarget',0) AS multi_target,
       coalesce(p.parameters->>'bChaining',0) AS chaining,
       coalesce(p.parameters->>'bChanneling',0) AS channeling,
       l.properties AS explicit_properties,p.parameters AS imported
FROM raw_launches l JOIN objects o ON o.ref=l.ref JOIN scenarios s ON s.owner=o.owner
LEFT JOIN project.emitters e ON e.effect=s.skill AND e.reference=l.ref
LEFT JOIN project.skill_emitter_parameters p ON p.effect=s.skill AND p.reference=l.ref
LEFT JOIN project.effects f ON f.path=e.child LEFT JOIN project.effects fs ON fs.path=e.simple
LEFT JOIN classes c ON c.path=e.child COLLATE NOCASE
LEFT JOIN enums et ON et.name='EtcEffectType' AND et.code=l.properties->>'EtcEffect'
LEFT JOIN enums ep ON ep.name='EtcEffectParam' AND ep.code=l.properties->>'EtcEffectInfo';
CREATE UNIQUE INDEX launch_ref ON launches(ref);
CREATE INDEX launch_skill ON launches(skill);

-- The array index is local to the phase. Zero and foreign references retain their slot.
CREATE TABLE phase_entries AS
WITH slots AS (
 SELECT s.skill, a.key AS phase, j.key AS position, j.value AS ref
 FROM scenarios s,json_each(s.explicit_properties) a,json_each(CASE WHEN a.type='array' THEN a.value END) j
 WHERE a.type='array' AND a.key GLOB '*Action'
)
SELECT x.*, l.skill AS actual_owner,
       CASE WHEN x.ref=0 THEN 'empty' WHEN l.ref IS NULL THEN 'unknown'
            WHEN x.skill<>l.skill THEN 'foreign' ELSE 'local' END AS relation,
       row_number() OVER (PARTITION BY x.skill,x.phase,x.ref ORDER BY x.position) AS occurrence
FROM slots x LEFT JOIN launches l ON l.ref=x.ref;
CREATE UNIQUE INDEX entry_position ON phase_entries(skill,phase,position);
CREATE INDEX entry_ref ON phase_entries(ref);

CREATE TABLE cameras AS
SELECT s.skill, t.key AS field, t.value AS camera, c.base
FROM scenarios s,json_each(s.explicit_properties) t
LEFT JOIN classes c ON c.path=t.value COLLATE NOCASE
WHERE t.key GLOB '*CameraEffectInfoClass';

CREATE VIEW coverage AS
SELECT s.skill, s.indexed, count(l.ref) AS launches, coalesce(sum(l.indexed_child),0) AS resolved,
       count(l.ref)-coalesce(sum(l.indexed_child),0) AS unresolved,
       coalesce(max(l.multi_target),0) AS multi_target, coalesce(max(l.chaining),0) AS chaining,
       (SELECT count(DISTINCT skill_id) FROM variants v WHERE v.skill=s.skill) AS skill_ids,
       (SELECT count(DISTINCT cast_style) FROM variants v WHERE v.skill=s.skill) AS styles
FROM scenarios s LEFT JOIN launches l ON l.skill=s.skill GROUP BY s.skill;
CREATE VIEW properties AS
SELECT 'class' AS scope,k.key AS property,count(*) AS occurrences,count(DISTINCT s.skill) AS scenarios
FROM scenarios s,json_each(s.explicit_properties) k GROUP BY k.key
UNION ALL
SELECT 'launch',k.key,count(*),count(DISTINCT l.skill)
FROM launches l,json_each(l.explicit_properties) k GROUP BY k.key;
CREATE VIEW order_changes AS
WITH seq AS (
 SELECT *,lag(ref) OVER (PARTITION BY skill,phase ORDER BY position) AS previous
 FROM phase_entries WHERE relation='local'
)
SELECT * FROM seq WHERE ref<previous;
DROP TABLE skills;
DROP TABLE raw_launches;
DROP TABLE objects;
DROP TABLE classes;

-- Candidates for a first preview with multiple recipients. This is a structural
-- filter, not a prediction of target count, faction, radius or gameplay rules.
CREATE VIEW multi_target_candidates AS
SELECT DISTINCT skill FROM launches
WHERE kind='indexed' AND spawn_target AND phase='ShotAction' AND multi_target
AND skill NOT IN (
 SELECT skill FROM launches WHERE chaining OR channeling OR phase='ChannelingAction' OR child_base='Engine.NSkillProjectile'
 OR kind<>'indexed' OR (multi_target AND (NOT spawn_target OR phase<>'ShotAction'))
)
AND skill IN (SELECT skill FROM variants)
AND skill NOT IN (SELECT skill FROM variants WHERE cast_style=4);

CREATE VIEW special_commands AS
SELECT skill,phase,ref,name,kind,child,child_base,child_defaults,pawn_id,pawn_sequence,special,special_param,explicit_properties
FROM launches WHERE kind<>'indexed';

CREATE VIEW phase_exceptions AS
SELECT * FROM phase_entries WHERE relation<>'local' OR occurrence>1;
