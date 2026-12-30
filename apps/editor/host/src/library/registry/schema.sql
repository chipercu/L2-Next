PRAGMA application_id=1278365267;
PRAGMA user_version=2;
CREATE TABLE project(singleton INTEGER PRIMARY KEY CHECK(singleton=1), revision BLOB NOT NULL);
INSERT INTO project VALUES(1,randomblob(32));
CREATE TABLE root_maps(pos INTEGER PRIMARY KEY,path TEXT NOT NULL);
CREATE TABLE assets(
 id TEXT PRIMARY KEY, ordinal INTEGER NOT NULL UNIQUE,kind TEXT NOT NULL,name TEXT NOT NULL,
 path TEXT NOT NULL UNIQUE COLLATE NOCASE,source TEXT NOT NULL,imported_blake3 TEXT NOT NULL,
 folder TEXT NOT NULL,search TEXT NOT NULL,digest TEXT NOT NULL,bytes INTEGER NOT NULL,
 modified INTEGER GENERATED ALWAYS AS (digest<>imported_blake3) VIRTUAL
);
CREATE INDEX assets_folder ON assets(folder,name COLLATE NOCASE,id);
CREATE INDEX assets_kind ON assets(kind,name);
CREATE INDEX assets_source ON assets(source);
CREATE INDEX assets_name ON assets(name COLLATE NOCASE,id);
CREATE VIEW folders AS SELECT folder,count(*) AS entries FROM assets GROUP BY folder;
CREATE VIEW packages AS SELECT substr(source,1,instr(source,'#')-1) AS package,count(*) AS entries FROM assets WHERE instr(source,'#')>1 GROUP BY package;
CREATE TABLE mesh_settings(id TEXT PRIMARY KEY REFERENCES assets ON DELETE CASCADE,collision TEXT NOT NULL,original0 TEXT,original1 TEXT,distance0 REAL,distance1 REAL);
CREATE TABLE mesh_parameters(id TEXT REFERENCES mesh_settings ON DELETE CASCADE,kind TEXT,name TEXT,value REAL NOT NULL,PRIMARY KEY(id,kind,name)) WITHOUT ROWID;
CREATE TABLE mesh_sockets(id TEXT REFERENCES mesh_settings ON DELETE CASCADE,pos INTEGER,name TEXT,bone TEXT,x REAL,y REAL,z REAL,rx REAL,ry REAL,rz REAL,sx REAL,sy REAL,sz REAL,PRIMARY KEY(id,pos)) WITHOUT ROWID;
CREATE TABLE mesh_hull(id TEXT REFERENCES mesh_settings ON DELETE CASCADE,pos INTEGER,x REAL,y REAL,z REAL,PRIMARY KEY(id,pos)) WITHOUT ROWID;
CREATE TABLE mesh_lods(id TEXT REFERENCES assets ON DELETE CASCADE,skeletal INTEGER,pos INTEGER,target TEXT NOT NULL,PRIMARY KEY(id,skeletal,pos)) WITHOUT ROWID;
CREATE INDEX lod_target ON mesh_lods(target);
CREATE TABLE assignments(id TEXT REFERENCES assets ON DELETE CASCADE,slot INTEGER,kind TEXT,target TEXT,PRIMARY KEY(id,slot)) WITHOUT ROWID;
CREATE INDEX assignment_target ON assignments(target);
CREATE TABLE sound_settings(id TEXT PRIMARY KEY REFERENCES assets ON DELETE CASCADE,category TEXT,volume REAL,pitch REAL,repeat INTEGER,spatial INTEGER,near REAL,far REAL,priority INTEGER,loading TEXT);
CREATE TABLE texture_settings(id TEXT REFERENCES assets ON DELETE CASCADE,custom INTEGER,mode TEXT,alpha_ref INTEGER,two_sided INTEGER,PRIMARY KEY(id,custom)) WITHOUT ROWID;
CREATE TABLE documents(id TEXT PRIMARY KEY REFERENCES assets ON DELETE CASCADE,body BLOB NOT NULL);
CREATE TABLE materials(id TEXT PRIMARY KEY REFERENCES assets ON DELETE CASCADE,class TEXT,texture TEXT,mode TEXT,two_sided INTEGER,uv INTEGER,opacity INTEGER,alpha_ref INTEGER);
CREATE TABLE material_parameters(id TEXT REFERENCES materials ON DELETE CASCADE,name TEXT,value ANY,PRIMARY KEY(id,name)) STRICT, WITHOUT ROWID;
CREATE TABLE animations(id TEXT PRIMARY KEY REFERENCES assets ON DELETE CASCADE,frames INTEGER,rate REAL,tracks INTEGER);
CREATE TABLE animation_events(id TEXT REFERENCES animations ON DELETE CASCADE,pos INTEGER,time REAL,name TEXT,reference INTEGER,PRIMARY KEY(id,pos)) WITHOUT ROWID;
CREATE TABLE texture_frames(id TEXT REFERENCES assets ON DELETE CASCADE,pos INTEGER,texture TEXT,PRIMARY KEY(id,pos)) WITHOUT ROWID;
CREATE TABLE mesh_info(
 id TEXT PRIMARY KEY REFERENCES assets ON DELETE CASCADE,
 stamp TEXT NOT NULL, digest BLOB NOT NULL CHECK(length(digest)=32),
 vertices INTEGER NOT NULL,triangles INTEGER NOT NULL,sections INTEGER NOT NULL,
 bone_count INTEGER NOT NULL,has_head INTEGER NOT NULL
);
CREATE TABLE mesh_slots(
 id TEXT REFERENCES mesh_info ON DELETE CASCADE,pos INTEGER,slot INTEGER NOT NULL,
 asset TEXT,file TEXT,reference INTEGER,object TEXT,resolved TEXT,
 PRIMARY KEY(id,pos)
) WITHOUT ROWID;
CREATE INDEX mesh_user ON mesh_slots(resolved);
CREATE INDEX motion_prefix ON assets(source,name) WHERE kind='motion';
CREATE INDEX event_reference ON animation_events(id,reference);
CREATE VIEW dependencies AS SELECT id,target,'lod' kind FROM mesh_lods UNION ALL SELECT id,target,kind FROM assignments WHERE target IS NOT NULL UNION ALL SELECT id,texture,'texture' FROM materials WHERE texture<>'' UNION ALL SELECT id,texture,'frame' FROM texture_frames UNION ALL SELECT p.id,a.id,'field' FROM material_parameters p JOIN assets a ON a.id=p.value UNION ALL SELECT m.id,m.resolved,'mesh' FROM mesh_slots m WHERE m.resolved IS NOT NULL AND NOT EXISTS(SELECT 1 FROM assignments a WHERE a.id=m.id AND m.slot=a.slot) UNION ALL SELECT id,substr(name,8),'sound' FROM animation_events WHERE substr(name,1,7)='@sound/' UNION ALL SELECT id,original0,'original' FROM mesh_settings WHERE original0 IS NOT NULL UNION ALL SELECT id,original1,'original' FROM mesh_settings WHERE original1 IS NOT NULL;
CREATE TABLE items(id INTEGER PRIMARY KEY,name TEXT NOT NULL,slot TEXT,icon TEXT,image TEXT,origin TEXT,armor_type TEXT,hand INTEGER,hide_mask INTEGER,mesh_slots INTEGER,look_slots INTEGER,has_counts INTEGER);
CREATE INDEX item_page ON items(slot,name,id);
CREATE TABLE equipment_variants(item INTEGER REFERENCES items ON DELETE CASCADE,kind TEXT,variant INTEGER,pos INTEGER,ref TEXT NOT NULL,PRIMARY KEY(item,kind,variant,pos)) WITHOUT ROWID;
CREATE INDEX item_profile ON equipment_variants(variant,item);
CREATE INDEX item_ref ON equipment_variants(ref COLLATE NOCASE);
CREATE TABLE item_counts(item INTEGER REFERENCES items ON DELETE CASCADE,pos INTEGER,n INTEGER,PRIMARY KEY(item,pos)) WITHOUT ROWID;
CREATE TABLE character_profiles(id INTEGER PRIMARY KEY,name TEXT,radius REAL,half_height REAL);
CREATE TABLE weapons(id INTEGER PRIMARY KEY,grip INTEGER,scale REAL);
CREATE TABLE weapon_mounts(side TEXT,grip INTEGER,bone TEXT,x REAL,y REAL,z REAL,pitch INTEGER,yaw INTEGER,roll INTEGER,PRIMARY KEY(side,grip)) WITHOUT ROWID;
CREATE TABLE hair_locations(model TEXT COLLATE NOCASE,style INTEGER,x REAL,y REAL,z REAL,pitch REAL,yaw REAL,roll REAL,PRIMARY KEY(model,style)) WITHOUT ROWID;
CREATE TABLE cloth(name TEXT PRIMARY KEY COLLATE NOCASE,body BLOB NOT NULL);
CREATE TABLE config_files(name TEXT PRIMARY KEY,encoding TEXT NOT NULL,digest TEXT NOT NULL);
CREATE TABLE config_values(file TEXT REFERENCES config_files ON DELETE CASCADE,line INTEGER,section TEXT,key TEXT,value TEXT,PRIMARY KEY(file,line)) WITHOUT ROWID;
CREATE INDEX config_key ON config_values(file,section,key);
CREATE TABLE import_history(id INTEGER PRIMARY KEY,revision BLOB NOT NULL,created TEXT DEFAULT CURRENT_TIMESTAMP,files INTEGER);
CREATE TABLE client_names(id INTEGER PRIMARY KEY,name TEXT NOT NULL);
CREATE TABLE item_names(id INTEGER PRIMARY KEY,name TEXT NOT NULL);
CREATE TABLE client_equipment(id INTEGER PRIMARY KEY,icon TEXT,hand INTEGER,hide_mask INTEGER,profiles INTEGER);
CREATE TABLE client_equipment_refs(item INTEGER REFERENCES client_equipment ON DELETE CASCADE,kind TEXT,variant INTEGER,pos INTEGER,ref TEXT,count INTEGER,PRIMARY KEY(item,kind,variant,pos)) WITHOUT ROWID;
CREATE INDEX client_ref ON client_equipment_refs(ref COLLATE NOCASE);
CREATE VIEW armors AS SELECT * FROM client_equipment WHERE hand IS NULL;
CREATE VIEW weapon_models AS SELECT * FROM client_equipment WHERE hand IS NOT NULL;
CREATE VIEW config_sections AS SELECT file,section,min(line) AS first_line FROM config_values GROUP BY file,section;
CREATE TABLE client_sources(file TEXT PRIMARY KEY,digest TEXT NOT NULL);
CREATE TABLE import_queue(source TEXT,revision TEXT,package INTEGER,position INTEGER,indices BLOB NOT NULL,PRIMARY KEY(source,revision,package)) WITHOUT ROWID;
CREATE TABLE texture_revision(singleton INTEGER PRIMARY KEY CHECK(singleton=1),token BLOB NOT NULL);
INSERT INTO texture_revision VALUES (1,randomblob(16));
CREATE TRIGGER texture_add AFTER INSERT ON assets WHEN new.kind='texture' BEGIN UPDATE texture_revision SET token=randomblob(16); END;
CREATE TRIGGER texture_edit AFTER UPDATE ON assets WHEN new.kind='texture' OR old.kind='texture' BEGIN UPDATE texture_revision SET token=randomblob(16); END;
CREATE TRIGGER texture_remove AFTER DELETE ON assets WHEN old.kind='texture' BEGIN UPDATE texture_revision SET token=randomblob(16); END;
CREATE TABLE effect_packages(file TEXT PRIMARY KEY COLLATE NOCASE,digest TEXT NOT NULL);
CREATE TABLE effects(path TEXT PRIMARY KEY COLLATE NOCASE,package TEXT NOT NULL REFERENCES effect_packages ON DELETE CASCADE,reference INTEGER NOT NULL,base TEXT);
CREATE TABLE emitters(
 effect TEXT COLLATE NOCASE REFERENCES effects ON DELETE CASCADE,reference INTEGER,
 name TEXT NOT NULL,kind TEXT NOT NULL,texture TEXT,mesh TEXT,child TEXT,simple TEXT,bone TEXT,
 max_particles INTEGER,rate REAL,opacity REAL,fade_in REAL,fade_out REAL,scale REAL,
 issue TEXT,PRIMARY KEY(effect,reference)
) WITHOUT ROWID;
CREATE INDEX emitter_class ON emitters(kind,effect);
CREATE INDEX emitter_child ON emitters(child COLLATE NOCASE);
CREATE TABLE notifications(
 package TEXT COLLATE NOCASE REFERENCES effect_packages ON DELETE CASCADE,reference INTEGER,
 kind TEXT NOT NULL,effect TEXT COLLATE NOCASE,bone TEXT,tag TEXT,attach INTEGER,
 x REAL,y REAL,z REAL,pitch INTEGER,yaw INTEGER,roll INTEGER,draw_scale REAL,effect_scale REAL,issue TEXT,
 PRIMARY KEY(package,reference)
) WITHOUT ROWID;
CREATE INDEX notification_effect ON notifications(effect,package,reference);
CREATE INDEX notification_kind ON notifications(kind,package,reference);
CREATE INDEX asset_object ON assets(substr(source,instr(source,':')+1) COLLATE NOCASE);
CREATE INDEX animation_package ON assets(substr(source,1,instr(source,'#')-1) COLLATE NOCASE) WHERE kind='motion';
CREATE VIEW clip_notifications AS
 SELECT a.id AS clip,a.name AS animation,e.pos,e.time,n.package,n.reference,n.kind,n.effect,n.bone,n.tag,n.attach,n.x,n.y,n.z,n.pitch,n.yaw,n.roll,n.draw_scale,n.effect_scale,n.issue
 FROM assets a JOIN animation_events e ON e.id=a.id JOIN notifications n ON n.package=substr(a.source,1,instr(a.source,'#')-1) AND n.reference=e.reference
 WHERE a.kind='motion';
CREATE VIEW emitter_refs AS SELECT effect,reference,texture AS object,'texture' AS kind FROM emitters WHERE texture IS NOT NULL
 UNION ALL SELECT effect,reference,mesh,'mesh' FROM emitters WHERE mesh IS NOT NULL;
CREATE VIEW effect_assets AS SELECT r.effect,r.reference,r.object,r.kind,a.id FROM emitter_refs r LEFT JOIN assets a INDEXED BY asset_object
 ON substr(a.source,instr(a.source,':')+1) COLLATE NOCASE=+r.object
 AND ((r.kind='texture' AND a.kind IN ('texture','material','textureAnimation')) OR (r.kind='mesh' AND a.kind IN ('model','skeletal')));
