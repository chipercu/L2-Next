//! Group sprites and small unlit mesh instances. No per-particle material
//! updates. The caller provides positions in the inspection root's local frame.
use super::*;
use bevy::{
    camera::visibility::NoFrustumCulling,
    math::Affine2,
    mesh::{Indices, PrimitiveTopology},
};

#[derive(Default)]
struct Shape {
    points: Vec<Vec3>,
    animation: Option<l2_motion::vertex::VertexAnimation>,
    uv: Vec<Vec2>,
    normals: Vec<Vec3>,
    indices: Vec<u16>,
}
impl Shape {
    fn quad() -> Self {
        Self {
            animation: None,
            points: vec![
                Vec3::new(-0.5, -0.5, 0.),
                Vec3::new(0.5, -0.5, 0.),
                Vec3::new(0.5, 0.5, 0.),
                Vec3::new(-0.5, 0.5, 0.),
            ],
            normals: vec![Vec3::Z; 4],
            uv: vec![Vec2::Y, Vec2::ONE, Vec2::X, Vec2::ZERO],
            indices: vec![0, 1, 2, 0, 2, 3],
        }
    }
    fn append(&mut self, mesh: &Mesh) -> Option<()> {
        if mesh.primitive_topology() != PrimitiveTopology::TriangleList
            || mesh.contains_attribute(Mesh::ATTRIBUTE_COLOR)
        {
            return None;
        }
        let VertexAttributeValues::Float32x3(pos) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)?
        else {
            return None;
        };
        let base = self.points.len();
        if pos.is_empty() || pos.len() + base > 512 {
            return None;
        }
        match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
            Some(VertexAttributeValues::Float32x2(uv)) if uv.len() == pos.len() => {
                self.uv.extend(uv.iter().copied().map(Vec2::from_array))
            }
            None => self.uv.resize(base + pos.len(), Vec2::ZERO),
            _ => return None,
        }
        match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
            Some(VertexAttributeValues::Float32x3(ns)) if ns.len() == pos.len() => self
                .normals
                .extend(ns.iter().copied().map(Vec3::from_array)),
            _ => self.normals.resize(base + pos.len(), Vec3::Z),
        }
        self.points
            .extend(pos.iter().copied().map(Vec3::from_array));
        if let Some(indices) = mesh.indices() {
            if self.indices.len() + indices.len() > 3072 || indices.len() % 3 != 0 {
                return None;
            }
            for index in indices.iter() {
                if index >= pos.len() {
                    return None;
                }
                self.indices.push((index + base) as u16);
            }
        } else {
            if pos.len() % 3 != 0 {
                return None;
            }
            self.indices
                .extend((base as u16)..((base + pos.len()) as u16));
        }
        Some(())
    }
}
pub(super) struct Instance {
    pub corners: Option<[Vec3; 4]>,
    pub age: f32,
    pub transform: Transform,
    pub uv: Affine2,
    pub next_frame: Vec2,
    pub color: Color,
}
pub(super) struct Batch {
    key: (
        Option<AssetId<Image>>,
        Draw,
        Option<usize>,
        Option<(AssetId<GltfMesh>, Option<usize>, bool)>,
    ),
    shape: Shape,
    texture: Option<Handle<Image>>,
    pub instances: Vec<Instance>,
    drawn: Option<(Entity, Handle<Mesh>, Handle<ParticleMaterial>)>,
    visible: bool,
}
impl Batch {
    pub fn find(
        batches: &mut Vec<Self>,
        texture: Option<Handle<Image>>,
        style: Draw,
        track: Option<usize>,
    ) -> usize {
        let key = (texture.as_ref().map(Handle::id), style, track, None);
        if let Some(i) = batches.iter().position(|b| b.key == key) {
            return i;
        }
        batches.push(Self {
            key,
            texture,
            shape: Shape::quad(),
            instances: vec![],
            drawn: None,
            visible: false,
        });
        batches.len() - 1
    }
    pub fn model(
        batches: &mut Vec<Self>,
        id: AssetId<GltfMesh>,
        model: &GltfMesh,
        meshes: &Assets<Mesh>,
        texture: Option<Handle<Image>>,
        style: Draw,
        track: Option<usize>,
        section: Option<usize>,
        two_sided: bool,
    ) -> Option<usize> {
        let key = (
            texture.as_ref().map(|h| h.id()),
            style,
            track,
            Some((id, section, two_sided)),
        );
        if let Some(i) = batches.iter().position(|b| b.key == key) {
            return Some(i);
        }
        let mut shape = Shape::default();
        for (index, part) in model.primitives.iter().enumerate() {
            if section.is_some_and(|s| s != index) {
                continue;
            }
            shape.append(meshes.get(&part.mesh)?)?;
        }
        shape.animation = crate::renderer::vertex::animation(model)
            .filter(|a| a.wedges.len() == shape.points.len());
        if shape.indices.is_empty() {
            return None;
        }
        batches.push(Self {
            key,
            texture,
            shape,
            instances: vec![],
            drawn: None,
            visible: false,
        });
        Some(batches.len() - 1)
    }
    pub fn vertices(&self) -> usize {
        self.shape.points.len()
    }
    pub fn remove(self, commands: &mut Commands) {
        if let Some((id, _, _)) = self.drawn {
            commands.entity(id).try_despawn();
        }
    }
    pub fn flush(
        &mut self,
        tracks: &Tracks,
        root: Entity,
        forward: Vec3,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<ParticleMaterial>,
    ) {
        if self.instances.is_empty() {
            if self.visible
                && let Some((id, _, _)) = &self.drawn
            {
                commands.entity(*id).insert(Visibility::Hidden);
            }
            self.visible = false;
            return;
        }
        let (mesh, center) = geometry(
            &mut self.instances,
            forward,
            self.key.1.style.sorted(),
            &self.shape,
        );
        let pose = Transform::from_translation(center);
        let (texture, uv) = tracks.resolve(self.key.2, &self.texture);
        let (environment, reflection, mask) = tracks.reflection(self.key.2);
        if let Some((id, handle, material)) = &self.drawn {
            if self.key.2.is_some()
                && let Some(old) = materials.get(material)
                && (old.base.base_color_texture != texture
                    || old.base.uv_transform != uv
                    || old.extension.environment != environment
                    || old.extension.reflection != reflection
                    || old.extension.specular_mask != mask)
                && let Some(mut current) = materials.get_mut(material)
            {
                current.base.base_color_texture = texture;
                current.base.uv_transform = uv;
                current.extension.environment = environment;
                current.extension.reflection = reflection;
                current.extension.specular_mask = mask;
            }
            if let Some(mut current) = meshes.get_mut(handle) {
                *current = mesh;
            }
            let mut object = commands.entity(*id);
            object.insert(pose);
            if !self.visible {
                object.insert(Visibility::Inherited);
            }
        } else {
            let handle = meshes.add(mesh);
            let mut mat = self.key.1.material(
                texture,
                Color::WHITE,
                uv,
                self.key.3.is_none_or(|(_, _, two_sided)| two_sided),
            );
            mat.extension.environment = environment;
            mat.extension.reflection = reflection;
            mat.extension.specular_mask = mask;
            let material = materials.add(mat);
            // The bounds of a burst change even while its center stays still.
            let entity = commands
                .spawn((
                    Mesh3d(handle.clone()),
                    MeshMaterial3d(material.clone()),
                    pose,
                    ChildOf(root),
                    NoFrustumCulling,
                ))
                .id();
            self.drawn = Some((entity, handle, material));
        }
        self.visible = true;
        self.instances.clear();
    }
}

fn geometry(instances: &mut [Instance], forward: Vec3, alpha: bool, shape: &Shape) -> (Mesh, Vec3) {
    // Transparent items use the group center between batches and back-to-front
    // order inside a batch. Addition does not depend on the submission order.
    if alpha {
        instances.sort_by(|a, b| {
            b.transform
                .translation
                .dot(forward)
                .total_cmp(&a.transform.translation.dot(forward))
        });
    }
    let center = instances
        .iter()
        .map(|q| q.transform.translation)
        .sum::<Vec3>()
        / instances.len() as f32;
    let count = shape.points.len() * instances.len();
    debug_assert!(count <= u16::MAX as usize);
    let mut positions = Vec::with_capacity(count);
    let mut normals = Vec::with_capacity(count);
    let mut uvs = Vec::with_capacity(count);
    let mut frames = instances
        .iter()
        .any(|q| q.next_frame.y > 0.)
        .then(|| Vec::with_capacity(count));
    let mut colors = Vec::with_capacity(count);
    let mut triangles = Vec::with_capacity(shape.indices.len() * instances.len());
    for q in instances.iter() {
        let base = positions.len() as u16;
        let mut transform = q.transform;
        transform.translation -= center;
        let matrix = transform.compute_affine();
        let c = q.color.to_linear();
        let animated = shape
            .animation
            .as_ref()
            .map(|a| (a, a.frame(q.age) * a.points));
        let normal_matrix = transform.rotation;
        let inv = transform.scale.recip();
        for (i, (point, uv)) in shape.points.iter().zip(&shape.uv).enumerate() {
            let local = animated.map_or(*point, |(a, base)| {
                Vec3::from_array(a.position(base + a.wedges[i]))
            });
            positions.push(
                q.corners
                    .map_or_else(|| matrix.transform_point3(local), |c| c[i] - center)
                    .to_array(),
            );
            let normal = if q.corners.is_some() {
                -forward
            } else {
                (normal_matrix * (shape.normals[i] * inv))
                    .try_normalize()
                    .unwrap_or(Vec3::Z)
            };
            normals.push(normal.to_array());
            uvs.push(q.uv.transform_point2(*uv).to_array());
            if let Some(frames) = &mut frames {
                frames.push(q.next_frame.to_array());
            }
            colors.push([c.red, c.green, c.blue, c.alpha]);
        }
        triangles.extend(shape.indices.iter().map(|i| *i + base));
    }
    // The second UV stream is needed only during a crossfade.

    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    if let Some(frames) = frames {
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, frames);
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U16(triangles));
    (mesh, center)
}

#[cfg(test)]
mod tests {
    use super::super::particle_material::Style;
    use super::*;
    #[test]
    fn reflected_batch_uses_inverse_scale_and_rotation_for_normals() {
        let mut quad = Shape::quad();
        quad.normals.fill((Vec3::X + Vec3::Y).normalize());
        let mut instance = [Instance {
            age: 0.,
            corners: None,
            next_frame: Vec2::ZERO,
            uv: Affine2::IDENTITY,
            color: Color::WHITE,
            transform: Transform::from_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2))
                .with_scale(Vec3::new(2., 1., 1.)),
        }];
        let (mesh, _) = geometry(&mut instance, Vec3::NEG_Z, false, &quad);
        let Some(VertexAttributeValues::Float32x3(ns)) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            panic!()
        };
        let normal = Vec3::new(-1., 0.5, 0.).normalize();
        assert!(
            ns.iter()
                .all(|n| Vec3::from_array(*n).abs_diff_eq(normal, 1e-5))
        );
    }
    #[test]
    fn instances_preserve_pivot_atlas_tint_and_depth() {
        let mut instances = [-1., -3.].map(|z| Instance {
            corners: None,
            age: 0.,
            transform: Transform::from_xyz(2., 1., z).with_scale(Vec3::new(2., 4., 1.)),
            next_frame: Vec2::ZERO,
            uv: Affine2::from_scale(Vec2::splat(0.5)),
            color: Color::srgba(1., 0., 0., 0.25),
        });
        let (mesh, center) = geometry(&mut instances, Vec3::NEG_Z, true, &Shape::quad());
        assert_eq!(center, Vec3::new(2., 1., -2.));
        assert_eq!(mesh.count_vertices(), 8);
        assert_eq!(mesh.indices().unwrap().len(), 12);
        let VertexAttributeValues::Float32x3(p) = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap()
        else {
            panic!()
        };
        assert_eq!(p[0], [-1., -2., -1.]);
        let VertexAttributeValues::Float32x2(uv) = mesh.attribute(Mesh::ATTRIBUTE_UV_0).unwrap()
        else {
            panic!()
        };
        assert_eq!(uv[0], [0., 0.5]);
        let VertexAttributeValues::Float32x4(c) = mesh.attribute(Mesh::ATTRIBUTE_COLOR).unwrap()
        else {
            panic!()
        };
        assert_eq!(c[7][3], 0.25);
    }
    #[test]
    fn vertex_clip_is_sampled_per_particle_in_metres() {
        use l2_motion::vertex::{VertexAnimation, VertexClip};
        let mut shape = Shape::quad();
        shape.animation = Some(VertexAnimation {
            points: 1,
            wedges: vec![0; 4],
            positions: vec![0, 100 << 22],
            normals: vec![0; 2],
            clips: vec![VertexClip {
                name: "grow".into(),
                start: 0,
                frames: 2,
                rate: 2.,
                events: vec![],
            }],
        });
        let mut instances = [0., 0.5].map(|age| Instance {
            corners: None,
            age,
            transform: Transform::IDENTITY,
            next_frame: Vec2::ZERO,
            uv: Affine2::IDENTITY,
            color: Color::WHITE,
        });
        let (mesh, _) = geometry(&mut instances, Vec3::NEG_Z, false, &shape);
        let Some(VertexAttributeValues::Float32x3(points)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!()
        };
        assert_eq!(points[0], [0.; 3]);
        assert_eq!(points[4], [0., 1., 0.]);
    }
    #[test]
    fn indexed_sections_are_rebased_and_large_models_fall_back() {
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, default());
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
        );
        mesh.insert_indices(Indices::U32(vec![2, 1, 0]));
        let mut shape = Shape::default();
        shape.append(&mesh).unwrap();
        shape.append(&mesh).unwrap();
        assert_eq!(shape.indices, [2, 1, 0, 5, 4, 3]);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0., 0., 0.]; 513]);
        assert!(shape.append(&mesh).is_none());
    }
    #[test]
    fn lighting_and_threshold_split_batches() {
        let mut batches = vec![];
        let flat = test_draw(Style::Alpha);
        let lit = Draw { lit: true, ..flat };
        for draw in [
            flat,
            lit,
            Draw {
                threshold: 4,
                ..lit
            },
            flat,
        ] {
            Batch::find(&mut batches, None, draw, None);
        }
        assert_eq!(batches.len(), 3);
    }
    fn test_draw(style: Style) -> Draw {
        Draw {
            style,
            lit: false,
            threshold: 0,
            grid: [0, 0],
            soft_mm: 0,
        }
    }
    #[test]
    fn untextured_sparks_share_their_own_batch() {
        let mut batches = vec![];
        let id = Batch::find(&mut batches, None, test_draw(Style::Translucent), None);
        assert_eq!(
            id,
            Batch::find(&mut batches, None, test_draw(Style::Translucent), None)
        );
        assert_ne!(
            id,
            Batch::find(
                &mut batches,
                Some(Handle::default()),
                test_draw(Style::Translucent),
                None
            )
        );
    }
    #[test]
    fn one_draw_per_texture_and_blend() {
        let mut groups = vec![];
        for _ in 0..512 {
            assert_eq!(
                Batch::find(
                    &mut groups,
                    Some(Handle::default()),
                    test_draw(Style::Translucent),
                    None
                ),
                0
            )
        }
        assert_eq!(
            Batch::find(
                &mut groups,
                Some(Handle::default()),
                test_draw(Style::Alpha),
                None
            ),
            1
        );
        assert_eq!(
            Batch::find(
                &mut groups,
                Some(Handle::default()),
                test_draw(Style::Darken),
                None
            ),
            2
        );
        assert_eq!(
            Batch::find(
                &mut groups,
                Some(Handle::default()),
                test_draw(Style::Brighten),
                None
            ),
            3
        );
        assert_eq!(groups.len(), 4);
    }
}
