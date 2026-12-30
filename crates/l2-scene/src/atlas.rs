//! Preview-only per-triangle atlas. Preserve both source UV sets, including seams.
use bevy::{mesh::VertexAttributeValues as Attr, prelude::*};
use l2_material::surface::SamplePoint;
pub(crate) const SOURCE_VERTEX: bevy::mesh::MeshVertexAttribute =
    bevy::mesh::MeshVertexAttribute::new(
        "AtlasSourceVertex",
        481259820,
        bevy::render::render_resource::VertexFormat::Uint32,
    );
#[derive(Clone, Copy)]
struct Corner {
    color: Vec4,
    uv: [Vec2; 2],
    position: Vec3,
    normal: Vec3,
}
pub struct Atlas {
    pub mesh: Handle<Mesh>,
    pub side: usize,
    grid: usize,
    triangles: Vec<[Corner; 3]>,
}
impl Atlas {
    pub fn new(
        src: &Handle<Mesh>,
        pose: Transform,
        meshes: &mut Assets<Mesh>,
        vertex: bool,
    ) -> Option<Self> {
        let mut mesh = meshes.get(src)?.clone();
        if mesh.primitive_topology() != bevy::mesh::PrimitiveTopology::TriangleList {
            return None;
        }
        let count = mesh.indices().map_or(mesh.count_vertices(), |i| i.len()) / 3;
        if count == 0 || count > 16384 {
            return None;
        }
        if let Some(indices) = mesh.indices() {
            let source: Vec<u32> = indices.iter().map(|i| i as u32).collect();
            mesh.duplicate_vertices();
            mesh.insert_attribute(SOURCE_VERTEX, source);
        }
        let grid = (count as f32).sqrt().ceil() as usize;
        let side = (grid * 48).clamp(128, 1024);
        let Attr::Float32x3(pos) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)? else {
            return None;
        };
        let Attr::Float32x3(norm) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL)? else {
            return None;
        };
        let Attr::Float32x2(uv) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)? else {
            return None;
        };
        let uv1 = match mesh.attribute(Mesh::ATTRIBUTE_UV_1) {
            Some(Attr::Float32x2(v)) => v,
            _ => uv,
        };
        let colors = match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
            Some(Attr::Float32x4(v)) => Some(v),
            _ => None,
        };
        let mut triangles = Vec::with_capacity(count);
        let mut coords = Vec::with_capacity(3 * count);
        for i in 0..count {
            let base = Vec2::new((i % grid) as f32, (i / grid) as f32);
            triangles.push(std::array::from_fn(|j| {
                let k = 3 * i + j;
                let q = [Vec2::ZERO, Vec2::X, Vec2::Y][j];
                coords.push(((base + Vec2::splat(0.15) + q * 0.7) / grid as f32).to_array());
                Corner {
                    color: colors.map_or(Vec4::ONE, |v| Vec4::from(v[k])),
                    uv: [uv[k].into(), uv1[k].into()],
                    position: pose.transform_point(pos[k].into()),
                    normal: pose.rotation * Vec3::from(norm[k]),
                }
            }));
        }
        if !mesh.contains_attribute(Mesh::ATTRIBUTE_TANGENT) {
            let _ = mesh.generate_tangents();
        }
        if vertex {
            mesh.remove_attribute(Mesh::ATTRIBUTE_COLOR);
        }
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, coords);
        Some(Self {
            mesh: meshes.add(mesh),
            side,
            grid,
            triangles,
        })
    }

    pub fn sample(&self, x: usize, y: usize, eye: Vec3, view: Quat) -> Option<SamplePoint> {
        let p = (Vec2::new(x as f32, y as f32) + Vec2::splat(0.5)) * self.grid as f32
            / self.side as f32;
        let [a, b, c] = *self
            .triangles
            .get(p.y as usize * self.grid + p.x as usize)?;
        let q = (p.fract() - Vec2::splat(0.15)) / 0.7;
        let (s, t) = (q.x, q.y);
        let r = 1. - s - t;
        let n = (a.normal * r + b.normal * s + c.normal * t).normalize_or_zero();
        let incident = (a.position * r + b.position * s + c.position * t - eye).normalize_or_zero();
        let direction = incident - 2. * incident.dot(n) * n;
        Some(SamplePoint {
            color: (a.color * r + b.color * s + c.color * t)
                .to_array()
                .map(|v| (v.clamp(0., 1.) * 255.).round() as u8),
            direction: direction.to_array(),
            camera_direction: (view * direction).to_array(),
            uv: std::array::from_fn(|i| (a.uv[i] * r + b.uv[i] * s + c.uv[i] * t).to_array()),
        })
    }
}
