use super::*;
mod cloth_surface;
use serde_json::{Value, json};
type Matrix = [[f32; 4]; 4];
fn rig(data: &[u8]) -> io::Result<Vec<(String, Option<String>, Matrix)>> {
    let g = gltf::Gltf::from_slice(data).map_err(|e| invalid(e.to_string()))?;
    let d = material::mesh_json(data)?;
    let name = |i: usize| {
        d["nodes"][i]["name"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .replace(' ', "_")
    };
    let parents: BTreeMap<_, _> = g
        .nodes()
        .flat_map(|p| p.children().map(move |n| (n.index(), p.index())))
        .collect();

    g.skins()
        .next()
        .ok_or_else(|| invalid("Нет скелета"))?
        .joints()
        .zip(skin::joint_frames(&g)?)
        .map(|(n, m)| {
            let key = name(n.index());
            if key.is_empty() {
                return Err(invalid("Неоднозначная кость"));
            }
            Ok((key, parents.get(&n.index()).map(|i| name(*i)), m))
        })
        .collect()
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Part {
    #[serde(default)]
    head_style: Option<usize>,
    #[serde(default)]
    attachment: Option<Socket>,
    id: String,
    sections: Vec<usize>,
    #[serde(default)]
    surfaces: BTreeMap<usize, String>,
}
type Placement = ([f32; 3], [f32; 3]);
#[derive(Deserialize, Serialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
enum Socket {
    Right,
    Left,
    Shield,
    Cape,
    BodyBack,
    Shoulder(Shoulder),
    StowedRight(u32),
    StowedLeft(u32),
    FistRight(u32),
    FistLeft(u32),
}
// Armorgrp socket codes are positional, including empty left/right slots.
// The two pairs match different bind frames on the character skeleton.
#[derive(Deserialize, Serialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Shoulder {
    Rr,
    Ar,
    Hr,
    Sr,
}
use equipment::warrior::{CharacterData, Mount};
struct SocketPose<'a> {
    bone: &'a str,
    offset: [f32; 3],
    angles: [f32; 3],
    scale: f32,
}
impl Socket {
    fn needs_table(self) -> bool {
        matches!(
            self,
            Self::StowedRight(_) | Self::StowedLeft(_) | Self::FistRight(_) | Self::FistLeft(_)
        )
    }
    fn resolve(self, table: Option<&CharacterData>, ertheia: bool) -> io::Result<SocketPose<'_>> {
        let mut pose = SocketPose {
            bone: "",
            offset: [0.; 3],
            angles: [0.; 3],
            scale: 1.,
        };
        pose.bone = match self {
            Self::Right => "weapon_r_bone",
            Self::Left => "weapon_l_bone",
            Self::Shield => "shield_l_bone",
            Self::Cape | Self::BodyBack => "cape_bone",
            Self::Shoulder(Shoulder::Rr) => "bip01_r_upperarm",
            Self::Shoulder(Shoulder::Ar) => "bip01_l_upperarm",
            Self::Shoulder(Shoulder::Hr) => "shoulder_r_bone",
            Self::Shoulder(Shoulder::Sr) => "shoulder_l_bone",
            Self::StowedRight(id) | Self::StowedLeft(id) => {
                let table = table.ok_or_else(|| invalid("Нет таблицы креплений"))?;
                let &(hand, _) = table
                    .weapons
                    .get(&id)
                    .ok_or_else(|| invalid("Нет типа оружия"))?;
                let side = if matches!(self, Self::StowedRight(_)) {
                    &table.right
                } else {
                    &table.left
                };
                let Mount {
                    bone,
                    offset: [x, y, z],
                    rotation,
                } = side
                    .get(&hand)
                    .ok_or_else(|| invalid("Нет крепления для этого оружия"))?;
                (pose.offset, pose.angles) =
                    client_placement(([*x, *y, *z], rotation.map(|v| v as f32)));
                bone
            }
            Self::FistRight(id) | Self::FistLeft(id) => {
                let Some(&(7, k)) = table.and_then(|t| t.weapons.get(&id)) else {
                    return Err(invalid("Нет масштаба кастетов"));
                };
                if !ertheia || !k.is_finite() || k <= 0. {
                    return Err(invalid("Масштаб недоступен для этого персонажа"));
                }
                pose.scale = k;
                if matches!(self, Self::FistRight(_)) {
                    "weapon_r_bone"
                } else {
                    "weapon_l_bone"
                }
            }
        };
        Ok(pose)
    }
}
// A rigid cloak extends along local -X. Unlike Cape_Bone, the Kamael spine
// points down. Use the measured neck slope and seat the front of the collar
// at the neck in bind space. The skin still follows the animated upper spine.
fn kamael_cape(spine: Matrix, neck: Matrix, front: f32) -> io::Result<Matrix> {
    let [x, y, z, _] = neck[3];
    let dy = y - spine[3][1];
    let dz = z - spine[3][2];
    let len = dy.hypot(dz);
    if !len.is_finite() || dy <= 0. || !front.is_finite() {
        return Err(invalid("Некорректное крепление плаща Камаэль"));
    }
    let (c, s) = (dy / len, dz / len);
    Ok([
        [0., c, -s, 0.],
        [-1., 0., 0., 0.],
        [0., s, c, 0.],
        [x, y - front * s, z - front * c, 1.],
    ])
}

#[test]
fn rigid_kamael_cape_hangs_down() {
    let frame = |y, z| {
        [
            [1., 0., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., y, z, 1.],
        ]
    };
    let neck = frame(0.4216, 0.0083);
    let m = kamael_cape(frame(0.3599, 0.0007), neck, -0.0257).unwrap();
    let h = Attachment {
        scale: 1.,
        index: 0,
        frame: m,
        offset: [0.; 3],
        angles: [0.; 3],
    };
    let collar = h.transform([0., 0., -0.0257], true);
    let hem = h.transform([-0.29, 0., 0.0337], true);
    assert!((collar[1] - 0.4216).abs() < 1e-5 && (collar[2] - 0.0083).abs() < 1e-5);
    assert!(hem[1] < collar[1] - 0.25 && hem[2] > collar[2]);
    assert!(kamael_cape(neck, neck, 0.).is_err());
}

fn has_placement(pose: &Placement) -> bool {
    *pose != ([0.; 3], [0.; 3])
}

// Same UE bone space for headwear and stowed weapons. The mesh is already
// in (-X, Z, -Y) axes. Apply the entire rotator, including the quarter-turn
// pitch and half-turn yaw of headwear, before translating in bone space.
fn client_placement(([x, y, z], rotation): Placement) -> Placement {
    (
        [-x, z, -y].map(|v| v / 100.),
        rotation.map(|v| -v * std::f32::consts::TAU / 65536.),
    )
}

struct Attachment {
    scale: f32,
    index: u16,
    frame: Matrix,
    offset: [f32; 3],
    angles: [f32; 3],
}
impl Attachment {
    fn new(
        root: &Path,
        path: &str,
        bytes: &[u8],
        bones: &[(String, Option<String>, Matrix)],
        style: usize,
    ) -> io::Result<Self> {
        let (index, bone) = bones
            .iter()
            .enumerate()
            .find(|(_, b)| b.0 == "bip01_head")
            .ok_or_else(|| invalid("Нет кости головы"))?;
        let doc = material::mesh_json(bytes)?;
        let e = &doc["asset"]["extras"];
        let mut pose: Placement = (
            serde_json::from_value(e["origin"].clone())?,
            serde_json::from_value(e["rotation"].clone())?,
        );
        if let Some(p) = equipment::store::hair(root, path, style)?.filter(has_placement) {
            pose = p;
        } else if style != 0 && !has_placement(&pose) {
            // Some rigid accessories have an empty mesh pose and only a few
            // populated style rows. Use the default style for extra hair meshes.
            if let Some(p) = equipment::store::hair(root, path, 0)?.filter(has_placement) {
                pose = p;
            }
        }
        let (offset, angles) = client_placement(pose);
        Ok(Self {
            scale: 1.,
            index: index as u16,
            frame: bone.2,
            offset,
            angles,
        })
    }
    fn transform(&self, [x, y, z]: [f32; 3], point: bool) -> [f64; 3] {
        let mut v = [x, y, z];
        if point {
            v = v.map(|x| x * self.scale);
        }
        for (i, j, angle) in [
            (1, 2, self.angles[2]),
            (0, 1, self.angles[0]),
            (2, 0, self.angles[1]),
        ] {
            let (s, c) = angle.sin_cos();
            let a = v[i];
            v[i] = a * c - v[j] * s;
            v[j] = a * s + v[j] * c;
        }
        std::array::from_fn(|i| {
            let mut value = if point { self.frame[3][i] } else { 0. };
            for k in 0..3 {
                value += self.frame[k][i] * (v[k] + if point { self.offset[k] } else { 0. });
            }
            value.into()
        })
    }
}
fn compose(
    root: &Path,
    project: &Project,
    base: &str,
    parts: &[Part],
) -> io::Result<(Vec<u8>, Value)> {
    if parts.is_empty() || parts.len() > 24 {
        return Err(invalid("Выберите от 1 до 24 деталей"));
    }
    let load = |id: &str| {
        let a = project
            .assets
            .iter()
            .find(|a| a.id == id && a.kind == "skeletal")
            .ok_or_else(|| invalid("Модель отсутствует"))?;
        read_limited(&local(root, &a.path)?, MODEL_LIMIT)
    };
    let anchor = load(base)?;
    let table: Option<CharacterData> = if parts
        .iter()
        .any(|p| p.attachment.is_some_and(Socket::needs_table))
    {
        Some(serde_json::from_slice(&character_data(root)?)?)
    } else {
        None
    };
    let ertheia = project
        .assets
        .iter()
        .any(|a| a.id == base && a.name.eq_ignore_ascii_case("_00_FErtheia_all"));
    let bones = rig(&anchor)?;
    // Kamael has no Cape_Bone. Both the rigid mount and the UIX anchors
    // already live in bind space. Follow the last spine joint below the neck.
    let kamael = project.assets.iter().any(|a| {
        a.id == base
            && ["_00_fkamael_all", "_00_mkamael_all"]
                .iter()
                .any(|n| a.name.eq_ignore_ascii_case(n))
    });
    let cape = || {
        bones.iter().position(|b| b.0 == "cape_bone").or_else(|| {
            if !kamael {
                return None;
            }
            let neck = bones.iter().find(|b| b.0 == "bip01_neck")?;
            let parent = neck.1.as_deref()?;
            bones
                .iter()
                .position(|b| b.0 == parent && parent == "bip01_spine3")
        })
    };
    if bones
        .iter()
        .map(|b| &b.0)
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        != bones.len()
    {
        return Err(invalid("Неоднозначная кость основы"));
    }

    let scale = material::mesh_json(&anchor)?["asset"]["extras"]["scale"].clone();
    let mut b = skin::Binary::new();
    let (mut positions, mut normals, mut uv, mut joints, mut weights, mut sections) =
        (vec![], vec![], vec![], vec![], vec![], vec![]);
    let mut fabric: Vec<Value> = vec![];
    let mut next_joint = bones.len();
    let mut wing_id = None;
    let mut skirt_id = None;
    let path = |id: &str| {
        project
            .assets
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.path.as_str())
            .unwrap_or_default()
    };
    let has_skirt = kamael
        && parts
            .iter()
            .any(|p| motion::wing::skirt_matches(path(base), path(&p.id)));
    let mut contacts = None;
    for part in parts {
        if part.surfaces.values().any(|id| {
            !project
                .assets
                .iter()
                .any(|a| a.id == *id && matches!(a.kind.as_str(), "texture" | "material"))
        }) {
            return Err(invalid("Нет материала или текстуры"));
        }
        if let Some(name) = part.id.strip_prefix("cloth:") {
            if fabric.iter().any(|v| v.get("parents").is_none())
                || part.sections.is_empty()
                || part.sections.len() > 64 - sections.len()
                || !part.sections.iter().copied().eq(0..part.sections.len())
            {
                return Err(invalid("Неверная секция плаща"));
            }
            let db = registry::open(root)?;
            let mut cloth = equipment::store::fabric(&db, name)?;
            let hem_source = equipment::cloth::hem::template(name, &cloth);
            if let Some(key) = hem_source {
                let reference = equipment::store::fabric(&db, key)?;
                equipment::cloth::hem::bind(&mut cloth, &reference)
                    .ok_or_else(|| invalid("Не подтверждена привязка подола Камаэль"))?;
            }
            let mut grids = cloth
                .grids
                .values()
                .filter(|g| g.node_to_point.contains_key(&0));
            let grid = grids
                .next()
                .ok_or_else(|| invalid("Не подтверждена сетка ткани"))?;
            if grids.next().is_some() {
                return Err(invalid("Несколько сеток ткани"));
            }
            let level = cloth
                .levels
                .first()
                .ok_or_else(|| invalid("Нет геометрии ткани"))?;
            let order = &grid.node_to_point[&0];
            let count = level.positions.len();
            if order.len() != grid.springs.len()
                || order.len() != count
                || order.iter().any(|i| *i >= count)
                || grid.anchors.iter().any(|i| *i >= count)
                || next_joint + count > 256
                || positions.len() + level.wedges.len() > 65535
            {
                return Err(invalid("Неверный размер сетки ткани"));
            }
            let bone = cape().ok_or_else(|| invalid("Нет кости плаща"))?;
            let factor = scale[0].as_f64().ok_or_else(|| invalid("Нет масштаба"))? / 100.;
            let points: Vec<_> = level
                .positions
                .iter()
                .map(|p| skin::rig::translate(p.map(f64::from), factor, 0.))
                .collect();
            let anchors: Vec<_> = grid.anchors.iter().map(|&i| order[i]).collect();
            let mut links = vec![];
            let mut responses = vec![];
            for (i, row) in grid.springs.iter().enumerate() {
                for s in row {
                    responses.push(
                        u8::try_from(s.responsiveness.unwrap_or(0))
                            .map_err(|_| invalid("Invalid UIX response"))?,
                    );
                    let j = *order
                        .get(s.neighbour.unwrap_or(0))
                        .ok_or_else(|| invalid("Связь ткани"))?;
                    links.push((
                        order[i],
                        j,
                        f64::from(s.distance.ok_or_else(|| invalid("Длина связи"))?) * factor,
                    ));
                }
            }
            let mut body = vec![];
            let mut caps = vec![];
            for contact in &grid.contacts {
                if contact.a >= bones.len() || contact.b >= bones.len() {
                    return Err(invalid("Индекс кости столкновения UIX"));
                }
                body.push((contact.a, contact.b, f64::from(contact.radius) * factor));
                caps.push(contact.caps);
            }
            let mut sensitivity = vec![[1.; 3]; count];
            if grid.sensitivity.len() == count {
                for (&j, &[x, y, z]) in order.iter().zip(&grid.sensitivity) {
                    sensitivity[j] = [x, z, y];
                }
            } else if let Some(&[x, y, z]) = grid.sensitivity.first() {
                if !grid.sensitivity.iter().all(|&v| v == [x, y, z]) {
                    return Err(invalid("Неоднозначная чувствительность UIX"));
                }
                sensitivity.fill([x, z, y]);
            }
            let profile = l2_motion::cloth::Profile {
                scale: factor as f32,
                cues: cloth.cues,
                sensitivity,
                caps,
                responses,
            };
            // A wedge carries UVs, but the normal and joint belong to its physical point.
            let mut faces = Vec::with_capacity(level.faces.len());
            for &(tri, _) in &level.faces {
                if tri.iter().any(|&i| i >= level.wedges.len()) {
                    return Err(invalid("Треугольник ткани"));
                }
                faces.push(tri.map(|i| level.wedges[i].0));
            }
            let rest: Vec<_> = points.iter().map(|p| p.map(|x| x as f32)).collect();
            let mut shading = vec![[0.; 3]; count];
            if faces.is_empty()
                || !l2_motion::cloth::surface_normals(&rest, &faces, &mut shading)
                || shading.contains(&[0.; 3])
            {
                return Err(invalid("Нет нормалей ткани"));
            }
            fabric.push(json!({"body":body,"points":points,"bone":bone,"anchors":anchors,"links":links,"faces":faces,"profile":profile,"neighbours":grid.neighbours,"hemSource":hem_source}));
            contacts = Some((fabric.len() - 1, body));
            let surface = cloth_surface::Patch {
                points: &points,
                normals: &shading,
                wedges: &level.wedges,
                first_joint: next_joint,
            }
            .build(&level.faces, part.sections.len(), positions.len())?;
            for v in surface.vertices {
                positions.push(v.position);
                normals.push(v.normal);
                uv.push(v.uv);
                joints.push(v.joints);
                weights.push(v.weights);
            }
            next_joint += count;
            for indices in surface.sections {
                if indices.is_empty() {
                    return Err(invalid("Нет геометрии секции ткани"));
                }
                sections.push(
                    b.shorts(indices.into_iter())
                        .map_err(|e| invalid(e.to_string()))?,
                );
            }
            continue;
        }
        let bytes = load(&part.id)?;
        let g = gltf::Gltf::from_slice(&bytes).map_err(|e| invalid(e.to_string()))?;
        let local_bones = rig(&bytes)?;
        // Hair-only rigs already have body-space vertices. Follow the head
        // without applying the socket translation a second time.
        let hair_rig = local_bones.first().is_some_and(|b| b.0 == "hair01")
            && local_bones.iter().all(|b| b.0.starts_with("hair"));
        let is_skirt = kamael && motion::wing::skirt_matches(path(base), path(&part.id));
        let auxiliary_start = if is_skirt {
            if skirt_id.is_some()
                || !fabric.is_empty()
                || part.attachment.is_some()
                || part.head_style.is_some()
                || part.sections != [0]
                || next_joint + local_bones.len() > 256
                || !local_bones.first().is_some_and(|b| {
                    matches!(
                        b.0.as_str(),
                        "main_skirt" | "skirt_main" | "skirt_main01" | "skirt_main_2"
                    )
                })
            {
                return Err(invalid("Несовместимые полотнища Камаэль"));
            }
            let start = next_joint;
            next_joint += local_bones.len();
            skirt_id = Some(&part.id);
            Some(start)
        } else if local_bones.first().is_some_and(|b| b.0 == "main_wing") {
            // The motion panel appends the secondary tracks before any dynamic joints.
            if !motion::wing::matches(path(base), path(&part.id))
                || next_joint != bones.len()
                || local_bones.len() != 18
                || part.attachment.is_some()
                || part.head_style.is_some()
                || part.sections != [0]
                || next_joint + local_bones.len() > 256
            {
                return Err(invalid("Несовместимое крыло Камаэль"));
            }
            let start = next_joint;
            next_joint += local_bones.len();
            wing_id = Some(&part.id);
            Some(start)
        } else if hair_rig && part.attachment.is_none() && part.head_style.is_none() {
            let bone = bones
                .iter()
                .position(|b| b.0 == "bip01_head")
                .ok_or_else(|| invalid("Нет кости головы"))?;
            let start = next_joint;
            next_joint += local_bones.len();
            if next_joint > 256 || local_bones.len() < 2 {
                return Err(invalid("Размер скелета волос"));
            }
            let points: Vec<[f32; 3]> = local_bones
                .iter()
                .map(|b| [b.2[3][0], b.2[3][1], b.2[3][2]])
                .collect();
            let mut parents = vec![0usize];
            let mut anchors = vec![0usize];
            let mut links = vec![];
            for (i, b) in local_bones.iter().enumerate().skip(1) {
                let p = local_bones[..i]
                    .iter()
                    .position(|x| Some(&x.0) == b.1.as_ref())
                    .ok_or_else(|| invalid("Иерархия волос"))?;
                parents.push(p);
                if p == 0 {
                    anchors.push(i);
                }
                let length = (0..3)
                    .map(|k| (points[i][k] - points[p][k]).powi(2))
                    .sum::<f32>()
                    .sqrt();
                if !length.is_finite() || length <= 0. {
                    return Err(invalid("Длина пряди"));
                }
                links.push((p, i, length));
            }
            let mut body = vec![];
            for (name, radius) in [("bip01_neck", 0.028), ("bip01_spine2", 0.052)] {
                if let Some(k) = bones.iter().position(|b| b.0 == name) {
                    body.push((k, k, radius));
                }
            }
            fabric.push(json!({"body":body,"points":points,"bone":bone,"anchors":anchors,"links":links,"parents":parents}));
            Some(start)
        } else {
            None
        };
        let local_scale: [f32; 3] = serde_json::from_value(
            material::mesh_json(&bytes)?["asset"]["extras"]["scale"].clone(),
        )?;
        let base_scale: [f32; 3] = serde_json::from_value(scale.clone())?;
        let ratio = base_scale[0] / local_scale[0];
        if matches!(part.attachment, Some(Socket::Shoulder(_)) | None)
            && part.head_style.is_none()
            && (!ratio.is_finite()
                || ratio <= 0.
                || (0..3).any(|i| (base_scale[i] - ratio * local_scale[i]).abs() > 0.00001))
        {
            return Err(invalid("Несовместимые пропорции скелетов"));
        }
        let mount = if let Some(socket) = part.attachment {
            if part.head_style.is_some() {
                return Err(invalid("Несколько точек крепления"));
            }
            let pose = socket.resolve(table.as_ref(), ertheia)?;
            let i = if matches!(socket, Socket::BodyBack | Socket::Cape) {
                cape()
            } else {
                bones.iter().position(|b| b.0 == pose.bone)
            }
            .ok_or_else(|| invalid("Нет кости крепления"))?;
            let bone = &bones[i];
            Some(Attachment {
                index: i as u16,
                // Shoulder and back meshes already include their rest position.
                // Bind to the animated joint without adding its translation twice.
                frame: if matches!(socket, Socket::BodyBack | Socket::Shoulder(_)) {
                    std::array::from_fn(|i| std::array::from_fn(|j| if i == j { 1. } else { 0. }))
                } else if kamael && bone.0 == "bip01_spine3" && matches!(socket, Socket::Cape) {
                    let neck = bones
                        .iter()
                        .find(|b| b.0 == "bip01_neck")
                        .ok_or_else(|| invalid("Нет кости шеи"))?;
                    let front = g
                        .meshes()
                        .next()
                        .and_then(|m| m.primitives().next())
                        .ok_or_else(|| invalid("Нет геометрии плаща"))?
                        .bounding_box()
                        .min[2];
                    kamael_cape(bone.2, neck.2, front)?
                } else {
                    bone.2
                },
                offset: pose.offset,
                angles: pose.angles,
                scale: if matches!(socket, Socket::Shoulder(_)) {
                    ratio
                } else {
                    pose.scale
                },
            })
        } else if let Some(style) = part.head_style {
            let source = &project
                .assets
                .iter()
                .find(|a| a.id == part.id)
                .unwrap()
                .source;
            let name = source
                .split_once("#Engine.SkeletalMesh:")
                .map(|x| x.1)
                .ok_or_else(|| invalid("Ожидается головной аксессуар"))?;
            // Several hats are exported by Branch packages. Check the client
            // mesh reference and the actual slot instead of guessing by package.
            if !name.to_ascii_lowercase().starts_with("lineageaccessory") {
                let db = registry::open(root)?;
                if !registry::sql(db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM client_equipment_refs r JOIN items i ON i.id=r.item
                     WHERE r.ref=? COLLATE NOCASE AND r.kind='mesh' AND i.slot IN ('hair','hair2','hairall'))",
                    [name],|r|r.get::<_,bool>(0)))? {
                    return Err(invalid("Ожидается головной аксессуар"));
                }
            }
            if local_bones.len() != 1 || style >= 15 {
                return Err(invalid("Несовместимое крепление"));
            }
            Some(Attachment::new(root, name, &bytes, &bones, style)?)
        } else {
            None
        };
        // FElf lower-body pieces can rotate the skirt chains in their bind pose.
        // Only match garment descendants, never general numbered body joints.
        let elf_skirt = path(&part.id).rsplit('/').next().is_some_and(|name| {
            let key = name.to_ascii_lowercase();
            key.starts_with("felf_m") && key.ends_with("_l.glb")
        }) && local_bones
            .iter()
            .any(|(n, p, _)| n == "skirt_l_bone" && p.as_deref() == Some("bone01"));
        let mut map = vec![];
        for (name, parent, m) in &local_bones {
            if mount.is_some() || auxiliary_start.is_some() {
                break;
            }
            let same_pose = |target: &Matrix| {
                (0..4).all(|j| {
                    (0..3).all(|k| {
                        (target[j][k] - m[j][k] * if j == 3 { ratio } else { 1. }).abs()
                            <= if j == 3 { 0.005 } else { 0.001 }
                    })
                })
            };
            let exact = bones.iter().position(|(n, p, _)| n == name && p == parent);
            // Some exports mislabel a finger or reparent a joint. Require a unique
            // matching bind frame as well as either its parent or its own name.
            let mut candidates = bones.iter().enumerate().filter(|(_, (n, p, t))| {
                (n == name || (parent.is_some() && p == parent)) && same_pose(t)
            });
            let first = candidates.next();
            let matched = exact.or_else(|| {
                first
                    .filter(|_| candidates.next().is_none())
                    .map(|(i, _)| i)
            });
            let Some(i) = matched else {
                map.push((0, [0.; 3], true));
                continue;
            };
            let target = bones[i].2;
            let incompatible = !same_pose(&target);
            // Secondary garment chains are already in body space. Rebind their
            // weights to the same named chain without moving the rest vertices.
            if incompatible
                && exact.is_some()
                && ((elf_skirt
                    && matches!(
                        parent.as_deref(),
                        Some(
                            "bone01"
                                | "skirt_l_bone"
                                | "skirt_r_bone"
                                | "bone03"
                                | "bone08"
                                | "bone06"
                                | "bone11"
                        )
                    )
                    && (name.starts_with("skirt_")
                        || name
                            .strip_prefix("bone")
                            .is_some_and(|s| s.parse::<u16>().is_ok())))
                    || name.strip_prefix("bone").is_some_and(|s| {
                        s.split_once('-').is_some_and(|(a, b)| {
                            a.parse::<u16>().is_ok() && b.parse::<u16>().is_ok()
                        })
                    }))
                && local_bones.len() == bones.len()
                && local_bones
                    .iter()
                    .zip(&bones)
                    .all(|(a, b)| a.0 == b.0 && a.1 == b.1)
                && (ratio - 1.).abs() < 1e-5
            {
                map.push((i as u16, [0.; 3], false));
                continue;
            }
            map.push((
                i as u16,
                std::array::from_fn::<_, 3, _>(|k| target[3][k] - m[3][k] * ratio),
                incompatible,
            ));
        }
        let mesh = g.meshes().next().ok_or_else(|| invalid("Нет геометрии"))?;
        let mut used = BTreeMap::new();
        for &index in &part.sections {
            let p = mesh
                .primitives()
                .nth(index)
                .ok_or_else(|| invalid("Нет секции"))?;
            if p.mode() != gltf::mesh::Mode::Triangles || sections.len() >= 64 {
                return Err(invalid("Неверный формат или лимит секций"));
            }
            let miss = || invalid("Не хватает данных секции");
            let r = p.reader(|_| g.blob.as_deref());
            let key = p.get(&gltf::Semantic::Positions).ok_or_else(miss)?.index();
            let offset = if let Some(&n) = used.get(&key) {
                n
            } else {
                let n = positions.len();
                let pos = r.read_positions().ok_or_else(miss)?;
                let count = pos.len();
                if n + count > 65535 {
                    return Err(invalid("Более 65535 вершин"));
                }
                for ((((v, norm), tex), j), w) in pos
                    .zip(r.read_normals().ok_or_else(miss)?)
                    .zip(r.read_tex_coords(0).ok_or_else(miss)?.into_f32())
                    .zip(r.read_joints(0).ok_or_else(miss)?.into_u16())
                    .zip(r.read_weights(0).ok_or_else(miss)?.into_f32())
                {
                    if let Some(start) = auxiliary_start {
                        if j.iter().any(|&i| i as usize >= local_bones.len()) {
                            return Err(miss());
                        }
                        positions.push(v.map(|x| f64::from(if is_skirt { x * ratio } else { x })));
                        normals.push(norm.map(f64::from));
                        uv.push(tex.map(f64::from));
                        joints.push(j.map(|i| start as u16 + i));
                        weights.push(w);
                        continue;
                    }
                    if let Some(h) = &mount {
                        positions.push(h.transform(v, true));
                        normals.push(h.transform(norm, false));
                        joints.push([h.index, 0, 0, 0]);
                        weights.push([1., 0., 0., 0.]);
                        uv.push(tex.map(f64::from));
                        continue;
                    }
                    if j.iter().any(|&x| x as usize >= map.len()) {
                        return Err(miss());
                    }
                    let links = j.map(|x| map[x as usize]);
                    // Auxiliary socket bones may differ between exports. Only weighted joints affect this skin.
                    for h in 0..4 {
                        if w[h] > 0. && links[h].2 {
                            return Err(invalid(format!(
                                "Несовместимая поза · {}",
                                bones[links[h].0 as usize].0
                            )));
                        }
                    }
                    positions.push(std::array::from_fn::<_, 3, _>(|k| {
                        f64::from(v[k] * ratio + (0..4).map(|h| w[h] * links[h].1[k]).sum::<f32>())
                    }));
                    joints.push(links.map(|x| x.0));
                    weights.push(w);
                    normals.push(norm.map(f64::from));
                    uv.push(tex.map(f64::from))
                }
                if positions.len() != n + count {
                    return Err(miss());
                }
                used.insert(key, n);
                n
            };

            let indices = r
                .read_indices()
                .ok_or_else(miss)?
                .into_u32()
                .map(|x| offset + x as usize);
            if part.id == base && index == 1 && has_skirt {
                // The full Kamael mesh includes a second, rigid copy of the panels
                // in the upper-body material. Only discard isolated root triangles.
                let mut rest = Vec::new();
                let mut removed = 0;
                for tri in indices.collect::<Vec<_>>().chunks_exact(3) {
                    let mut rigid = 0;
                    for &i in tri {
                        let js = joints.get(i).ok_or_else(miss)?;
                        if js
                            .iter()
                            .zip(weights[i])
                            .all(|(&joint, weight)| weight == 0. || joint == 0)
                        {
                            rigid += 1;
                        }
                    }
                    match rigid {
                        0 => rest.extend(tri.iter().map(|&i| [i])),
                        3 => removed += 1,
                        _ => return Err(invalid("Полотнище соединено с телом")),
                    }
                }
                if removed
                    != if path(base).to_lowercase().contains("_fkamael_") {
                        224
                    } else {
                        94
                    }
                {
                    return Err(invalid("Неизвестная сетка полотнищ Камаэль"));
                }
                sections.push(
                    b.shorts(rest.into_iter())
                        .map_err(|e| invalid(e.to_string()))?,
                );
            } else {
                sections.push(
                    b.shorts(indices.map(|i| [i]))
                        .map_err(|e| invalid(e.to_string()))?,
                );
            }
        }
    }
    if sections.is_empty() {
        return Err(invalid("Нет выбранных секций"));
    }
    if let Some((index, body)) = contacts {
        fabric[index]["zones"] = json!(
            body.iter()
                .map(|&(a, b, _)| [&bones[a].0, &bones[b].0])
                .collect::<Vec<_>>()
        );
    }
    let p = b
        .floats(positions, true)
        .map_err(|e| invalid(e.to_string()))?;
    let n = b
        .floats(normals, false)
        .map_err(|e| invalid(e.to_string()))?;
    let t = b.floats(uv, false).map_err(|e| invalid(e.to_string()))?;
    b.doc["meshes"] = json!([{"primitives":sections.iter().map(|i|json!({"attributes":{"POSITION":p,"NORMAL":n,"TEXCOORD_0":t},"indices":i})).collect::<Vec<_>>()}]);
    b.doc["nodes"] = json!([{"mesh":0}]);
    b.doc["scenes"] = json!([{"nodes":[0]}]);
    b.doc["scene"] = json!(0);
    let glb = b.finish().map_err(|e| invalid(e.to_string()))?;
    Ok((
        glb,
        json!({"fabric":fabric,"joints":joints,"weights":weights,"wing":wing_id,"skirt":skirt_id}),
    ))
}
impl Library {
    pub(crate) fn character(&mut self, root: &Path, q: &Value) -> io::Result<Vec<u8>> {
        let base = q["id"].as_str().ok_or_else(|| invalid("Нет основы"))?;
        if q.get("save").is_some() {
            return Err(invalid("Просмотр персонажа доступен только для чтения"));
        }
        let parts: Vec<Part> = serde_json::from_value(q["parts"].clone())?;
        let project: Project = registry::current(root)?;
        let (data, mut out) = compose(root, &project, base, &parts)?;
        let id = format!("avatar-{}", &blake3::hash(&data).to_hex()[..32]);
        let url = format!("/assets/library/{id}.glb");
        // The browser can still be fetching a prior assembly after the user
        // changes a second slot. Keep a bounded set of distinct preview models.
        self.recent_avatars.retain(|previous| previous != &url);
        self.recent_avatars.push_back(url.clone());
        if self.recent_avatars.len() > 4
            && let Some(old) = self.recent_avatars.pop_front()
        {
            self.files.remove(&old);
        }
        self.files.insert(url, data);
        out["id"] = json!(id);
        Ok(serde_json::to_vec(&out)?)
    }
}
#[test]
#[ignore = "requires DarkElf"]
fn character_assembly() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()?;
    let project: Project = registry::current(&root)?;
    let id = |name: &str| {
        project
            .assets
            .iter()
            .find(|a| a.name == name)
            .unwrap()
            .id
            .clone()
    };
    let base = id("_00_FDarkElf_ALL");
    let parts = ["FDarkElf_m015_u", "FDarkElf_m000_f", "FDarkElf_m001_m00_ah"].map(|n| Part {
        head_style: None,
        attachment: None,
        id: id(n),
        surfaces: BTreeMap::new(),
        sections: vec![0],
    });
    let (bytes, out) = compose(&root, &project, &base, &parts)?;
    let g = gltf::Gltf::from_slice(&bytes).unwrap();
    assert_eq!(g.meshes().next().unwrap().primitives().count(), 3);
    assert_eq!(
        out["joints"].as_array().unwrap().len(),
        out["weights"].as_array().unwrap().len()
    );
    assert!(
        compose(
            &root,
            &project,
            &base,
            &[Part {
                head_style: None,
                attachment: None,
                id: id("karik_m00"),
                surfaces: BTreeMap::new(),
                sections: vec![0]
            }]
        )
        .is_err()
    );

    let tmp = root
        .parent()
        .unwrap()
        .join("target")
        .join("tmp")
        .join(format!("avatar-{}", std::process::id()));
    fs::create_dir(&tmp)?;
    let mut library = Library::open(&tmp)?;
    let mut isolated: Project = registry::current(&root)?;
    isolated
        .assets
        .retain(|a| a.id == base || parts.iter().any(|p| p.id == a.id));
    for a in &isolated.assets {
        let path = tmp.join(&a.path);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::copy(local(&root, &a.path)?, path)?;
    }
    registry::fixture(&tmp, &mut isolated)?;
    let q = json!({"id":base,"parts":parts});
    let result: Value = serde_json::from_slice(&library.character(&tmp, &q)?)?;
    assert!(result["id"].as_str().unwrap().starts_with("avatar-"));
    assert!(
        library
            .character(&tmp, &json!({"id":base,"parts":parts,"save":true}))
            .is_err()
    );
    assert!(!tmp.join("characters").exists());
    fs::remove_dir_all(tmp)
}

#[test]
#[ignore = "requires imported DarkElf suits and accessories"]
fn wardrobe_assembly() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()?;
    let project: Project = registry::current(&root)?;
    let id = |n: &str| {
        project
            .assets
            .iter()
            .find(|x| x.name.eq_ignore_ascii_case(n))
            .unwrap()
            .id
            .clone()
    };
    for (base, upper, lower, hat) in [
        (
            "_00_MDarkElf_ALL",
            "MDarkElf_m004_u",
            "MDarkElf_m007_l",
            "MDarkElf_partymask_m000_a",
        ),
        (
            "_00_FDarkElf_ALL",
            "FDarkElf_m010_u",
            "FDarkElf_m010_l",
            "FDarkElf_cat_ear_m000_a",
        ),
    ] {
        let parts = [base, upper, lower, hat].map(|n| Part {
            id: id(n),
            sections: if n == base { (3..8).collect() } else { vec![0] },
            surfaces: Default::default(),
            head_style: (n == hat).then_some(0),
            attachment: None,
        });
        let (data, out) = compose(&root, &project, &id(base), &parts)?;
        assert_eq!(
            gltf::Gltf::from_slice(&data)
                .unwrap()
                .meshes()
                .next()
                .unwrap()
                .primitives()
                .count(),
            8
        );
        assert_eq!(out["joints"].as_array().unwrap().last().unwrap()[0], 6);
    }
    Ok(())
}

#[test]
#[ignore = "requires imported LineageWeapons and DarkElf"]
fn weapon_mounts() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()?;
    let project: Project = registry::current(&root)?;
    let asset = |name: &str| {
        project
            .assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(name))
            .unwrap()
    };
    for name in ["_00_FDarkElf_ALL", "_00_MDarkElf_ALL"] {
        let base = asset(name);
        let bones = rig(&fs::read(root.join(&base.path))?)?;
        for (mesh, socket) in [
            ("long_sword_m00_wp", Socket::Right),
            ("long_sword_m00_wp", Socket::Left),
            ("leather_shield_m00_sh", Socket::Shield),
            ("cotton_cloak_m00_mt", Socket::Cape),
        ] {
            let part = Part {
                id: asset(mesh).id.clone(),
                sections: vec![0],
                surfaces: Default::default(),
                head_style: None,
                attachment: Some(socket),
            };
            let (_, out) = compose(&root, &project, &base.id, &[part])?;
            let target = socket.resolve(None, false)?.bone;
            let joint = bones.iter().position(|b| b.0 == target).unwrap();
            let links = out["joints"].as_array().unwrap();
            assert!(!links.is_empty() && links.iter().all(|j| j[0] == joint));
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires DarkElf and imported cloth"]
fn cloth_assembly() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()?;
    let project: Project = registry::current(&root)?;
    let base = project
        .assets
        .iter()
        .find(|a| a.name == "_00_FDarkElf_ALL")
        .unwrap();
    let part = |id: String| Part {
        id,
        sections: vec![0],
        surfaces: BTreeMap::new(),
        head_style: None,
        attachment: None,
    };
    let parts = [
        part(base.id.clone()),
        part("cloth:FDarkElfSimulation.FDarkElf_m013_Lsm_ad11".into()),
    ];
    let (bytes, skin) = compose(&root, &project, &base.id, &parts)?;
    let g = gltf::Gltf::from_slice(&bytes).unwrap();
    assert_eq!(g.meshes().next().unwrap().primitives().count(), 2);
    assert_eq!(skin["fabric"][0]["body"].as_array().unwrap().len(), 12);
    let mut outfit = part(base.id.clone());
    outfit.sections = vec![0, 1, 2, 3, 4];
    let (_, full) = compose(
        &root,
        &project,
        &base.id,
        &[outfit, part(parts[1].id.clone())],
    )?;
    assert_eq!(skin["fabric"][0]["body"], full["fabric"][0]["body"]);
    assert_eq!(full["fabric"][0]["zones"][0][0], "bip01_r_thigh");
    let profile: &Value = &skin["fabric"][0]["profile"];
    assert_eq!(
        profile["cues"]["run_hand_fdarkelf"][0]["force"],
        json!([0., -50., -30.])
    );
    assert_eq!(profile["responses"].as_array().unwrap().len(), 672);
    assert_eq!(
        skin["fabric"][0]["neighbours"].as_array().unwrap().len(),
        84
    );
    assert_eq!(skin["fabric"][0]["points"].as_array().unwrap().len(), 84);
    assert_eq!(skin["fabric"][0]["anchors"].as_array().unwrap().len(), 14);
    assert_eq!(skin["fabric"][0]["links"].as_array().unwrap().len(), 672);
    let hair = project
        .assets
        .iter()
        .find(|x| x.name.eq_ignore_ascii_case("FDarkElf_m008_m00_bh") && x.kind == "skeletal")
        .unwrap();
    for order in [true, false] {
        let mut pair = [part(hair.id.clone()), part(parts[1].id.clone())];
        if order {
            pair.reverse();
        }
        let (_, mix) = compose(&root, &project, &base.id, &pair)?;
        let groups = mix["fabric"].as_array().unwrap();
        assert_eq!(groups.len(), 2);
        let strands = &groups[usize::from(order)];
        assert_eq!(strands["parents"].as_array().unwrap().len(), 13);
        assert_eq!(strands["anchors"].as_array().unwrap().len(), 4);
        let first = rig(&fs::read(root.join(&base.path))?)?.len() as u64;
        let offsets: std::collections::BTreeSet<_> = mix["joints"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row[0].as_u64().unwrap() - first)
            .collect();
        assert!(offsets.len() > 84 && offsets.last().unwrap() < &97);
    }
    let mut guild = part("cloth:FDarkElfSimulation.FDarkElf_Hsm_ad00".into());
    assert!(compose(&root, &project, &base.id, std::slice::from_ref(&guild)).is_err());
    guild.sections.push(1);
    let (data, rig) = compose(&root, &project, &base.id, &[guild])?;
    let mesh = gltf::Gltf::from_slice(&data).unwrap();
    let sizes: Vec<_> = mesh
        .meshes()
        .next()
        .unwrap()
        .primitives()
        .map(|p| p.indices().unwrap().count())
        .collect();
    assert_eq!(sizes, [108 * 3 * 9, 24 * 3 * 9]);
    assert_eq!(rig["fabric"][0]["faces"].as_array().unwrap().len(), 132);
    let primitive = mesh.meshes().next().unwrap().primitives().next().unwrap();
    let ns: Vec<_> = primitive
        .reader(|_| mesh.blob.as_deref())
        .read_normals()
        .unwrap()
        .collect();
    assert!(
        ns.iter()
            .all(|n| (n.iter().map(|x| x * x).sum::<f32>() - 1.).abs() < 0.001)
    );
    assert!(ns.windows(2).any(|w| w[0] != w[1]));
    assert_eq!(rig["fabric"][0]["points"].as_array().unwrap().len(), 84);
    assert!(compose(&root, &project, &base.id, &[part("cloth:missing".into())]).is_err());
    Ok(())
}

#[test]
#[ignore = "requires imported Salvation base models and hairstyles"]
fn all_profiles() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()?;
    let library = Library::open(&root)?;
    let doc: Value = serde_json::from_slice(&library.test_catalog())?;
    let project: Project = registry::current(&root)?;
    let mut seen = std::collections::BTreeSet::new();
    let mut failed = vec![];
    for base in doc["models"].as_array().unwrap() {
        let Some(column) = base["profile"]["column"].as_u64() else {
            continue;
        };
        assert!(seen.insert(column));
        let body = base["profile"]["body"]
            .as_str()
            .unwrap()
            .to_ascii_lowercase();
        let id = base["id"].as_str().unwrap();
        let mut total = 0;
        for model in project.assets.iter().filter(|x| x.kind == "skeletal") {
            let name = model.name.to_ascii_lowercase();
            if !name.starts_with(&(body.clone() + "_"))
                || !(name.ends_with("_ah") || name.ends_with("_bh"))
            {
                continue;
            }
            total += 1;
            let part = Part {
                id: model.id.clone(),
                sections: vec![0],
                surfaces: BTreeMap::new(),
                attachment: None,
                head_style: None,
            };
            if let Err(e) = compose(&root, &project, id, &[part]) {
                failed.push((name, e.to_string()))
            }
        }
        println!("{column}: {body} {total}");
        assert!(total > 0)
    }
    println!(
        "failures {} {:?}",
        failed.len(),
        failed.iter().take(14).collect::<Vec<_>>()
    );
    assert_eq!(seen.len(), 17);
    assert!(failed.is_empty());
    Ok(())
}

#[test]
#[ignore = "requires Salvation armor 21, 28, 35, 48 for all profiles"]
fn all_profile_armor() -> io::Result<()> {
    check_equipment(&[21, 28, 35, 48], false)
}
#[test]
#[ignore = "requires Salvation accessories 5808 and 6843 for all profiles"]
fn all_profile_headwear() -> io::Result<()> {
    check_equipment(&[5808, 6843], true)
}
#[cfg(test)]
fn check_equipment(ids: &[u64], head: bool) -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()?;
    let library = Library::open(&root)?;
    let doc: Value = serde_json::from_slice(&library.test_catalog())?;
    let project: Project = registry::current(&root)?;
    let items: Vec<Value> = serde_json::from_slice(&equipment(&root, None)?)?;
    let mut seen = std::collections::BTreeSet::new();
    let mut failed = vec![];
    for base in doc["models"].as_array().unwrap() {
        let Some(column) = base["profile"]["column"].as_u64() else {
            continue;
        };
        assert!(seen.insert(column));

        let mut parts = vec![];
        for &id in ids {
            let item = items.iter().find(|row| row["id"] == id).unwrap();
            let name = item["meshes"][column as usize][0].as_str().unwrap();
            let Some(model) = project.assets.iter().find(|m| {
                m.kind == "skeletal"
                    && m.source
                        .split_once("#Engine.SkeletalMesh:")
                        .is_some_and(|(_, s)| s.eq_ignore_ascii_case(name))
            }) else {
                failed.push((column, format!("missing {name}")));
                continue;
            };
            let g = fs::read(root.join(&model.path))?;
            let gltf = gltf::Gltf::from_slice(&g).unwrap();
            parts.push(Part {
                id: model.id.clone(),
                sections: (0..gltf.meshes().next().unwrap().primitives().count()).collect(),
                surfaces: BTreeMap::new(),
                attachment: None,
                head_style: (head && gltf.skins().next().unwrap().joints().count() == 1)
                    .then_some(0),
            });
        }
        if let Err(e) = compose(&root, &project, base["id"].as_str().unwrap(), &parts) {
            failed.push((column, e.to_string()));
        }
    }
    assert_eq!(seen.len(), 17);
    assert!(failed.is_empty(), "{failed:?}");
    Ok(())
}

#[test]
fn rigid_headwear_uses_bone_space() {
    // FKamael Santa cap. Roll must tilt the brim without turning the
    // left-to-right axis of the cap away from the ears.
    let (offset, angles) = client_placement(([2.1, 0.45, 0.52], [16384., 32768., 64000.]));
    let mount = Attachment {
        scale: 1.,
        index: 0,
        frame: [
            [0., -1., 0., 0.],
            [-1., 0., 0., 0.],
            [0., 0., -1., 0.],
            [0., 0.4, 0., 1.],
        ],
        offset,
        angles,
    };
    let close = |a: [f64; 3], b: [f64; 3]| {
        assert!(
            a.into_iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6),
            "{a:?} vs {b:?}"
        )
    };
    close(mount.transform([0.; 3], true), [-0.0052, 0.421, 0.0045]);
    close(mount.transform([1., 0., 0.], false), [1., 0., 0.]);
    close(
        mount.transform([0., 1., 0.], false),
        [0., 0.98917651, 0.14673047],
    );
    assert!(!has_placement(&([0.; 3], [0.; 3])));
    assert!(has_placement(&([1., 0., 0.], [0.; 3])));
}

#[test]
#[ignore = "requires imported Dynasty pauldrons"]
fn dynasty_shoulders_follow_the_bind_pose() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()?;
    let project: Project = registry::current(&root)?;
    let asset = |name: &str| {
        project
            .assets
            .iter()
            .find(|a| a.kind == "skeletal" && a.name.eq_ignore_ascii_case(name))
            .unwrap()
    };
    for (body, mesh, tag, joint) in [
        (
            "0_MFIGHTER_FULL",
            "MFighter_m201_Hrh_ad00",
            Shoulder::Hr,
            "shoulder_r_bone",
        ),
        (
            "0_MFIGHTER_FULL",
            "MFighter_m201_Hrs_ad00",
            Shoulder::Sr,
            "shoulder_l_bone",
        ),
        (
            "_00_FDarkElf_ALL",
            "FDarkElf_m006_Hra_ad00",
            Shoulder::Ar,
            "bip01_l_upperarm",
        ),
        (
            "_00_FKamael_ALL",
            "FKamael_m009_Lrr_ad00",
            Shoulder::Rr,
            "bip01_r_upperarm",
        ),
    ] {
        let base = asset(body);
        let pad = asset(mesh);
        let skeleton = rig(&fs::read(root.join(&base.path))?)?;
        let target = skeleton.iter().position(|b| b.0 == joint).unwrap();
        let part = Part {
            id: pad.id.clone(),
            sections: vec![0],
            surfaces: Default::default(),
            head_style: None,
            attachment: Some(Socket::Shoulder(tag)),
        };
        let (bytes, meta) = compose(&root, &project, &base.id, &[part])?;
        let joints = meta["joints"].as_array().unwrap();
        assert!(!joints.is_empty() && joints.iter().all(|j| j[0] == target));
        let bounds = |data: &[u8]| {
            gltf::Gltf::from_slice(data)
                .unwrap()
                .meshes()
                .next()
                .unwrap()
                .primitives()
                .next()
                .unwrap()
                .bounding_box()
                .min
        };
        let src = fs::read(root.join(&pad.path))?;
        let scale = material::mesh_json(&src)?["asset"]["extras"]["scale"][0]
            .as_f64()
            .unwrap() as f32;
        for (x, y) in bounds(&src).into_iter().zip(bounds(&bytes)) {
            assert!((x / scale - y).abs() < 1e-5, "{mesh}");
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires imported FElf creation armor"]
fn elf_creation_skirt() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()?;
    let project: Project = registry::current(&root)?;
    let asset = |name: &str| {
        project
            .assets
            .iter()
            .find(|a| a.kind == "skeletal" && a.name.eq_ignore_ascii_case(name))
            .unwrap()
    };
    let base = asset("_00_FElf_all");
    let part = Part {
        id: asset("FElf_m010_l").id.clone(),
        sections: vec![0],
        surfaces: Default::default(),
        head_style: None,
        attachment: None,
    };
    let (_, out) = compose(&root, &project, &base.id, &[part])?;
    let bones = rig(&fs::read(root.join(&base.path))?)?;
    let index = bones.iter().position(|b| b.0 == "bone06").unwrap();
    assert!(
        out["joints"].as_array().unwrap().iter().any(|j| j
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x == &index))
    );
    Ok(())
}

#[test]
fn shoulder_codes_select_distinct_bones() -> io::Result<()> {
    for (code, expected) in [
        ("rr", "bip01_r_upperarm"),
        ("ar", "bip01_l_upperarm"),
        ("hr", "shoulder_r_bone"),
        ("sr", "shoulder_l_bone"),
    ] {
        let socket: Socket = serde_json::from_value(json!({"shoulder":code}))?;
        assert_eq!(socket.resolve(None, false)?.bone, expected);
        assert!(!socket.needs_table());
    }
    assert!(serde_json::from_value::<Socket>(json!({"shoulder":"w_"})).is_err());
    Ok(())
}

#[test]
fn scale_around_bone_origin() {
    let mount = Attachment {
        scale: 0.5,
        index: 0,
        frame: std::array::from_fn(|i| std::array::from_fn(|j| if i == j { 1. } else { 0. })),
        offset: [1., 0., 0.],
        angles: [0.; 3],
    };
    assert_eq!(mount.transform([0., 1., 0.], true), [1., 0.5, 0.]);
    assert_eq!(mount.transform([0., 1., 0.], false), [0., 1., 0.]);
}

#[test]
#[ignore = "requires L2_SOURCE_ROOT with the Salvation client"]
fn client_weapon_poses() -> io::Result<()> {
    let client = PathBuf::from(std::env::var_os("L2_SOURCE_ROOT").expect("set L2_SOURCE_ROOT"));
    let tmp = std::env::temp_dir().join(format!("l2-weapon-poses-{}", std::process::id()));
    fs::create_dir(&tmp)?;
    let root = tmp.canonicalize()?;
    let mut library = Library::open(&root)?;
    let mut digest = String::new();
    for pass in 0..2 {
        let mut batch = Batch::new(&root)?;
        let wanted = [
            "0_mfighter_full",
            "_00_fdwarf_all",
            "_m_orc_full",
            "_00_fdarkelf_all",
            "_00_mdarkelf_all",
            "_00_fertheia_all",
            "small_sword_m00_wp",
            "sirr_blade_m00_wp",
            "spike_glove_m00_wp",
        ];
        for file in [
            "DarkElf.ukx",
            "Ertheia.ukx",
            "LineageWeapons.ukx",
            "Fighter.ukx",
            "Dwarf.ukx",
            "Orc.ukx",
        ] {
            let bytes = fs::read(client.join("Animations").join(file))?;
            let src = l2_import::Source::new(file, &bytes).map_err(invalid)?;
            for id in src.skeletal_ids() {
                let path = src.object_path(id).map_err(invalid)?;
                let name = path.rsplit('.').next().unwrap().to_ascii_lowercase();
                if wanted.contains(&name.as_str()) {
                    batch.skeletal(file, &path, skin::all_levels(&src, id)?)?;
                }
            }
        }
        let report = batch.finish(&mut library, json!({}), &digest, &mut |_| Ok(()))?;
        if pass == 0 {
            digest = serde_json::from_slice::<Value>(&report)?["digest"]
                .as_str()
                .unwrap()
                .to_owned();
        }
    }
    import_character_data(&root, &client)?;

    let table: CharacterData = serde_json::from_slice(&character_data(&root)?)?;
    let project: Project = registry::current(&root)?;
    let asset = |name: &str| {
        project
            .assets
            .iter()
            .find(|a| a.kind == "skeletal" && a.name.eq_ignore_ascii_case(name))
            .unwrap_or_else(|| panic!("missing {name}"))
    };
    assert!(Socket::FistRight(253).resolve(Some(&table), false).is_err());
    assert_eq!(
        Socket::FistLeft(253).resolve(Some(&table), true)?.scale,
        0.7
    );
    assert!(
        Socket::StowedRight(253)
            .resolve(Some(&table), false)
            .is_err()
    );
    assert_eq!(
        Socket::StowedLeft(52).resolve(Some(&table), false)?.offset,
        [0.02, 0.02, 0.]
    );
    // Compare the actual vertex cloud before and after mounting. The RMS
    // distance from the centroid is independent of translation and rotation.
    fn rms(bytes: &[u8]) -> f64 {
        let glb = gltf::Gltf::from_slice(bytes).unwrap();
        let points: Vec<_> = glb
            .meshes()
            .next()
            .unwrap()
            .primitives()
            .next()
            .unwrap()
            .reader(|_| glb.blob.as_deref())
            .read_positions()
            .unwrap()
            .collect();
        let n = points.len() as f64;
        (0..3)
            .map(|axis| {
                let mean = points.iter().map(|p| p[axis] as f64).sum::<f64>() / n;
                points
                    .iter()
                    .map(|p| (p[axis] as f64 - mean).powi(2))
                    .sum::<f64>()
                    / n
            })
            .sum::<f64>()
            .sqrt()
    }
    for (body, weapon, socket, target) in [
        (
            "0_MFIGHTER_FULL",
            "small_sword_m00_wp",
            Socket::Right,
            "weapon_r_bone",
        ),
        (
            "_00_FDwarf_ALL",
            "small_sword_m00_wp",
            Socket::Right,
            "weapon_r_bone",
        ),
        (
            "_M_ORC_FULL",
            "small_sword_m00_wp",
            Socket::Right,
            "weapon_r_bone",
        ),
        (
            "_00_FDarkElf_all",
            "small_sword_m00_wp",
            Socket::StowedRight(1),
            "sheath_l_bone",
        ),
        (
            "_00_MDarkElf_all",
            "sirr_blade_m00_wp",
            Socket::StowedLeft(52),
            "cape_bone",
        ),
        (
            "_00_FErtheia_all",
            "spike_glove_m00_wp",
            Socket::FistRight(253),
            "weapon_r_bone",
        ),
        (
            "_00_FErtheia_all",
            "spike_glove_m00_wp",
            Socket::FistLeft(253),
            "weapon_l_bone",
        ),
    ] {
        let base = asset(body);
        let bones = rig(&fs::read(root.join(&base.path))?)?;
        let part = Part {
            id: asset(weapon).id.clone(),
            sections: vec![0],
            surfaces: Default::default(),
            head_style: None,
            attachment: Some(socket),
        };
        let (assembled, out) = compose(&root, &project, &base.id, &[part])?;
        let size = rms(&assembled) / rms(&fs::read(root.join(&asset(weapon).path))?);
        let expected = if matches!(socket, Socket::FistRight(_) | Socket::FistLeft(_)) {
            0.7
        } else {
            1.
        };
        eprintln!("{body} {weapon} {target} {size:.6}");
        assert!((size - expected).abs() < 1e-5, "{body}: {size}");
        let joint = bones.iter().position(|b| b.0 == target).unwrap();
        let links = out["joints"].as_array().unwrap();
        assert!(!links.is_empty() && links.iter().all(|j| j[0] == joint));
    }
    fs::remove_dir_all(tmp)
}

#[test]
#[ignore = "Requires Salvation character, cloak and armor imports"]
fn cloth_outfits() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()?;
    let library = Library::open(&root)?;
    let doc: Value = serde_json::from_slice(&library.test_catalog())?;
    let project: Project = registry::current(&root)?;
    let db = registry::open(&root)?;
    let mut refs_by_id = BTreeMap::<(u64, u64), Vec<String>>::new();
    let mut stmt=db.prepare("SELECT item,variant,ref FROM equipment_variants WHERE kind='meshes' AND item IN (21,25,425,13890,47153) ORDER BY item,variant,pos").unwrap();
    for row in stmt
        .query_map([], |r| {
            Ok((
                (
                    u64::from(r.get::<_, u32>(0)?),
                    u64::from(r.get::<_, u32>(1)?),
                ),
                r.get(2)?,
            ))
        })
        .unwrap()
    {
        let (key, path) = row.unwrap();
        refs_by_id.entry(key).or_default().push(path);
    }
    let mesh = |name: &str, attachment| -> io::Result<Part> {
        let asset = project
            .assets
            .iter()
            .find(|a| {
                a.kind == "skeletal"
                    && a.source
                        .split_once("#Engine.SkeletalMesh:")
                        .is_some_and(|(_, s)| s.eq_ignore_ascii_case(name))
            })
            .ok_or_else(|| invalid(format!("Missing mesh {name}")))?;
        let bytes = fs::read(root.join(&asset.path))?;
        let model = gltf::Gltf::from_slice(&bytes).unwrap();
        Ok(Part {
            id: asset.id.clone(),
            sections: (0..model.meshes().next().unwrap().primitives().count()).collect(),
            surfaces: BTreeMap::new(),
            attachment,
            head_style: None,
        })
    };
    let mut count = 0;
    let mut recovered = 0;
    let mut missing = vec![];
    let mut profiles = std::collections::BTreeSet::new();
    for base in doc["models"].as_array().unwrap() {
        let Some(column) = base["profile"]["column"].as_u64() else {
            continue;
        };
        assert!(profiles.insert(column));
        let body = base["profile"]["body"].as_str().unwrap();
        let id = base["id"].as_str().unwrap();
        let refs = |code: u64| &refs_by_id[&(code, column)];
        let verify = |chest: u64, mount: &str, fabric: &str, repair: bool| -> io::Result<()> {
            let mut parts = vec![Part {
                id: id.into(),
                sections: vec![base["profile"]["face"].as_u64().unwrap() as usize],
                surfaces: BTreeMap::new(),
                attachment: None,
                head_style: None,
            }];
            parts.push(mesh(refs(chest)[0].as_str(), None)?);
            if !mount.is_empty() {
                parts.push(mesh(mount, Some(Socket::BodyBack))?);
            }
            parts.push(Part {
                id: format!("cloth:{fabric}"),
                sections: vec![0],
                surfaces: BTreeMap::new(),
                attachment: None,
                head_style: None,
            });
            let (_, skin) = compose(&root, &project, id, &parts)?;
            let sheet = &skin["fabric"][0];
            assert_eq!(sheet["hemSource"].is_string(), repair);
            assert!(sheet["body"].as_array().is_some_and(|b| !b.is_empty()));
            assert_eq!(
                sheet["points"].as_array().unwrap().len(),
                sheet["neighbours"].as_array().unwrap().len()
            );
            Ok(())
        };
        for (chest, start) in [(25, 0), (21, 2), (425, 4)] {
            let pair = refs(13890);
            let cloth = pair[start + 1].as_str();
            if cloth == "None" {
                assert_eq!(body, "FErtheia");
                continue;
            }
            match verify(chest, pair[start].as_str(), cloth, false) {
                Ok(()) => count += 1,
                Err(e) => missing.push(format!("{body} #{chest} {e}")),
            }
        }
        if body.ends_with("Kamael") {
            verify(21, refs(47153)[0].as_str(), refs(47153)[1].as_str(), true)?;
            recovered += 1;
            if body == "MKamael" {
                verify(21, "", "MKamaelSimulation.MKamael_m005_Lsm_ad11", true)?;
                recovered += 1;
            }
        }
    }
    println!(
        "UIX profiles {} outfits {count} recovered {recovered}",
        profiles.len()
    );
    assert!(missing.is_empty(), "{missing:?}");
    assert_eq!((profiles.len(), count, recovered), (17, 48, 3));
    Ok(())
}

#[test]
#[ignore = "requires Salvation Kamael character and skirt data"]
fn kamael_waist_panels() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../content")
        .canonicalize()?;
    let library = Library::open(&root)?;
    let project = registry::current(&root)?;
    let part = |name: &str, count| Part {
        id: project
            .assets
            .iter()
            .find(|a| a.kind == "skeletal" && a.name.eq_ignore_ascii_case(name))
            .unwrap()
            .id
            .clone(),
        sections: (0..count).collect(),
        surfaces: BTreeMap::new(),
        attachment: None,
        head_style: None,
    };
    for (body, number, n, sections) in [("FKamael", 9, 65, 8), ("MKamael", 5, 28, 7)] {
        let base = part(&format!("_00_{body}_all"), sections);
        let wing = part(&format!("{body}_m000_w_ad00"), 1);
        let skirt = part(&format!("{body}_m{number:03}_l_ad00"), 1);
        let id = base.id.clone();
        let (glb, skin) = compose(&root, &project, &id, &[base, wing, skirt])?;
        let mesh = gltf::Gltf::from_slice(&glb).map_err(|e| invalid(e.to_string()))?;
        assert_eq!(
            mesh.meshes()
                .next()
                .unwrap()
                .primitives()
                .nth(1)
                .unwrap()
                .indices()
                .unwrap()
                .count(),
            3 * if sections == 8 { 653 } else { 746 }
        );
        let menu: Value = serde_json::from_slice(&library.mesh_motion(&root, &json!({"id":id}))?)?;
        let mut animated = 0;
        for row in menu["clips"].as_array().unwrap() {
            let data = library
                .mesh_motion(
                    &root,
                    &json!({"id":id,"wing":skin["wing"],"skirt":skin["skirt"],"clip":row["id"]}),
                )
                .map_err(|e| invalid(format!("{}: {e}", row["name"])))?;
            let v: Value = serde_json::from_slice(&data)?;
            let seq: l2_motion::Sequence = serde_json::from_slice(&data)?;
            if v["skirtSequence"].is_string() {
                animated += 1;
            }
            assert_eq!(
                seq.tracks.len(),
                (if sections == 8 { 87 } else { 101 }) + 18 + n
            );
            assert_eq!(seq.tracks.len(), v["inverse"].as_array().unwrap().len());
            assert!(
                seq.tracks
                    .iter()
                    .enumerate()
                    .all(|(i, t)| t.parent < i.max(1)
                        && t.t.windows(2).all(|w| w[0] < w[1])
                        && *t.t.last().unwrap() < seq.frames as f32
                        && t.q
                            .iter()
                            .all(|q| (q.iter().map(|v| v * v).sum::<f32>() - 1.).abs() < 0.01)),
                "{}",
                row["name"]
            );
            if row["name"]
                .as_str()
                .unwrap()
                .to_ascii_lowercase()
                .starts_with("run_hand_")
            {
                assert!(
                    seq.tracks[seq.tracks.len() - n..]
                        .iter()
                        .any(|t| t.q.windows(2).any(|w| w[0] != w[1]))
                );
            }
        }
        println!(
            "{body} panels {animated} / {}",
            menu["clips"].as_array().unwrap().len()
        );
    }
    Ok(())
}
