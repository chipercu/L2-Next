//! Static scene queries in model space. Ray parameters remain in world units.
use bevy::prelude::*;
use serde_json::Value;
use std::io;
#[derive(Clone, Resource)]
pub struct Collider {
    min: Vec3,
    max: Vec3,
    triangles: Vec<[Vec3; 3]>,
    render_mesh: bool,
}
impl Collider {
    pub fn load(scene: &Value) -> io::Result<Option<Self>> {
        let shape = &scene["shape"];
        if shape.is_null() {
            return Ok(None);
        }
        let err = || io::Error::other("Invalid collision shape");
        let v =
            |name: &str| serde_json::from_value::<[f32; 3]>(shape[name].clone()).map(Vec3::from);
        let min = v("min")?;
        let max = v("max")?;
        if !min.is_finite() || !max.is_finite() || !min.cmple(max).all() {
            return Err(err());
        }
        let s = &scene["meshSettings"];
        let mut triangles = vec![];
        let render_mesh = match s["collision"].as_str() {
            Some("original") => {
                for face in serde_json::from_value::<Vec<[[f32; 3]; 3]>>(s["hull"].clone())? {
                    let t = face.map(Vec3::from);
                    if t.iter().any(|p| !p.is_finite()) {
                        return Err(err());
                    }
                    triangles.push(t);
                }
                if triangles.is_empty() {
                    return Err(err());
                }
                false
            }
            Some("bounds") => false,
            Some("triangles") => true,
            _ => return Err(err()),
        };
        Ok(Some(Self {
            min,
            max,
            triangles,
            render_mesh,
        }))
    }
    fn hit(
        &self,
        origin: Vec3,
        dir: Vec3,
        parts: &[Handle<Mesh>],
        meshes: &Assets<Mesh>,
    ) -> Option<f32> {
        let mut near = 0f32;
        let mut far = f32::INFINITY;
        for k in 0..3 {
            if dir[k] == 0. {
                if origin[k] < self.min[k] || origin[k] > self.max[k] {
                    return None;
                }
                continue;
            }
            let a = (self.min[k] - origin[k]) / dir[k];
            let b = (self.max[k] - origin[k]) / dir[k];
            near = near.max(a.min(b));
            far = far.min(a.max(b));
            if near > far {
                return None;
            }
        }
        if !self.render_mesh && self.triangles.is_empty() {
            return Some(near);
        }
        let mut best = f32::INFINITY;
        let mut check = |[a, b, c]: [Vec3; 3]| {
            let e = b - a;
            let f = c - a;
            let p = dir.cross(f);
            let det = e.dot(p);
            if det.abs() <= f32::EPSILON * e.length() * p.length() {
                return;
            }
            let t = origin - a;
            let u = t.dot(p) / det;
            let q = t.cross(e);
            let v = dir.dot(q) / det;
            let distance = f.dot(q) / det;
            if u >= 0. && v >= 0. && u + v <= 1. && distance >= 0. {
                best = best.min(distance)
            }
        };
        for t in &self.triangles {
            check(*t);
        }
        if self.render_mesh {
            for handle in parts {
                let mesh = meshes.get(handle)?;
                let bevy::mesh::VertexAttributeValues::Float32x3(vertices) =
                    mesh.attribute(Mesh::ATTRIBUTE_POSITION)?
                else {
                    return None;
                };
                let mut indices = mesh.indices()?.iter();
                while let Some(a) = indices.next() {
                    check(
                        [
                            *vertices.get(a)?,
                            *vertices.get(indices.next()?)?,
                            *vertices.get(indices.next()?)?,
                        ]
                        .map(Vec3::from),
                    );
                }
            }
        }
        best.is_finite().then_some(best)
    }
}

pub fn pick(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    camera: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    roots: Query<(&l2_scene::renderer::InspectionRoot, &GlobalTransform)>,
    collider: Option<Res<Collider>>,
    meshes: Res<Assets<Mesh>>,
) {
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let Some(collider) = collider else { return };
    let Ok((camera, pose)) = camera.single() else {
        return;
    };
    let Ok((root, transform)) = roots.single() else {
        return;
    };
    let Some(point) = windows.single().ok().and_then(Window::cursor_position) else {
        return;
    };
    let Ok(ray) = camera.viewport_to_world(pose, point) else {
        return;
    };
    let inv = transform.affine().inverse();
    if let Some(distance) = collider.hit(
        inv.transform_point3(ray.origin),
        inv.transform_vector3(*ray.direction),
        &root.0,
        &meshes,
    ) {
        info!("Static mesh hit {:?}", ray.get_point(distance));
    }
}
#[test]
fn face_and_box() {
    let mut c = Collider {
        min: Vec3::ZERO,
        max: Vec3::new(1., 1., 0.),
        render_mesh: false,
        triangles: vec![[Vec3::ZERO, Vec3::X, Vec3::Y]],
    };
    let meshes = Assets::default();
    assert_eq!(
        c.hit(Vec3::new(0.2, 0.2, 2.), -Vec3::Z, &[], &meshes),
        Some(2.)
    );
    let o = Vec3::new(0.9, 0.9, 1.);
    assert_eq!(c.hit(o, -Vec3::Z, &[], &meshes), None);
    c.triangles.clear();
    assert_eq!(c.hit(o, -Vec3::Z, &[], &meshes), Some(1.));
    assert_eq!(c.hit(o, Vec3::Z, &[], &meshes), None);
}

#[test]
#[ignore = "Set L2_ASSETS to a packed scene with an original USX collider"]
fn packed_original() {
    let path =
        std::path::PathBuf::from(std::env::var_os("L2_ASSETS").unwrap()).join("main.l2scene");
    let scene = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let shape = Collider::load(&scene).unwrap().unwrap();
    let [a, b, c] = shape.triangles[0];
    let normal = (b - a).cross(c - a).normalize();
    let point = (a + b + c) / 3.;
    let d = shape
        .hit(point + normal * 0.01, -normal, &[], &Assets::default())
        .unwrap();
    assert!((d - 0.01).abs() < 0.0001);
}
