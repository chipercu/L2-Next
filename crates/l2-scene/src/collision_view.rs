use super::*;
use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology};
static HULL: Mutex<Vec<[f32; 3]>> = Mutex::new(Vec::new());
static MODE: AtomicU8 = AtomicU8::new(0);
static REV: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub fn hide_geometry(hidden: bool) {
    MODE.store(if hidden { 5 } else { 0 }, Ordering::Relaxed);
    REV.fetch_add(1, Ordering::Release);
}
pub fn show_collision(mode: u8, vertices: &[f32]) {
    let mut hull = HULL.lock().unwrap();
    hull.clear();
    if mode == 3 && vertices.len() <= 900000 && vertices.len() % 9 == 0 {
        for tri in vertices.chunks_exact(9) {
            let p = |i: usize| [tri[i], tri[i + 1], tri[i + 2]];
            hull.extend([p(0), p(3), p(3), p(6), p(6), p(0)]);
        }
    }
    MODE.store(mode.min(3), Ordering::Relaxed);
    REV.fetch_add(1, Ordering::Release);
}
#[derive(Component)]
pub(super) struct Overlay;

fn edges(parts: &[Handle<Mesh>], meshes: &Assets<Mesh>, mode: u8) -> Option<Mesh> {
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = -lo;
    let mut lines = Vec::<[f32; 3]>::new();
    if mode >= 3 {
        lines = HULL.lock().unwrap().clone();
    }
    for h in parts.iter().filter(|_| mode < 3) {
        let m = meshes.get(h)?;
        let VertexAttributeValues::Float32x3(points) = m.attribute(Mesh::ATTRIBUTE_POSITION)?
        else {
            return None;
        };
        if mode == 1 {
            for p in points {
                lo = lo.min(Vec3::from(*p));
                hi = hi.max(Vec3::from(*p));
            }
        } else {
            let mut indices = m.indices()?.iter();
            while let Some(i) = indices.next() {
                let a = *points.get(i)?;
                let b = *points.get(indices.next()?)?;
                let c = *points.get(indices.next()?)?;
                lines.extend([a, b, b, c, c, a]);
            }
        }
    }
    if mode == 1 && lo.is_finite() {
        let corner =
            |n: usize| std::array::from_fn(|i| if n & (1usize << i) == 0 { lo[i] } else { hi[i] });
        for n in 0..8 {
            for bit in [1, 2, 4] {
                if n & bit == 0 {
                    lines.extend([corner(n), corner(n | bit)])
                }
            }
        }
    }
    if lines.is_empty() {
        return None;
    }
    Some(
        Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, lines),
    )
}
pub(super) fn sync(
    mut commands: Commands,
    roots: Query<(Entity, &InspectionRoot)>,
    old: Query<Entity, With<Overlay>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    parts: Query<(Entity, &ChildOf), With<Part>>,
    mut last: Local<Option<(Entity, usize)>>,
) {
    let Ok((id, root)) = roots.single() else {
        *last = None;
        return;
    };
    if last.map(|(entity, _)| entity) != Some(id) {
        grid(&mut commands, id, root, &mut meshes, &mut materials);
    }
    let revision = REV.load(Ordering::Acquire);
    let mode = MODE.load(Ordering::Relaxed);
    if *last == Some((id, revision)) {
        return;
    }
    for (e, parent) in &parts {
        if parent.parent() == id {
            commands.entity(e).insert(if mode == 5 {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            });
        }
    }
    for e in &old {
        commands.entity(e).despawn();
    }
    *last = Some((id, revision));
    if mode == 0 || mode >= 4 {
        return;
    }
    if let Some(mesh) = edges(&root.0, &meshes, mode) {
        let mat = StandardMaterial {
            base_color: Color::srgb(0.1, 1., 0.48),
            unlit: true,
            // WebGPU requires zero depth bias for line primitives.
            ..default()
        };
        commands.spawn((
            Overlay,
            ChildOf(id),
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(materials.add(mat)),
        ));
    }
}

#[test]
fn box_and_indexed_edges() {
    let mut meshes = Assets::<Mesh>::default();
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[0f32; 3], [1., 2., 3.], [-1., 0., 2.]],
    )
    .with_inserted_indices(bevy::mesh::Indices::U16(vec![2, 0, 1]));
    let handles = [meshes.add(mesh)];
    assert_eq!(edges(&handles, &meshes, 1).unwrap().count_vertices(), 24);
    assert_eq!(edges(&handles, &meshes, 2).unwrap().count_vertices(), 6);
    assert!(edges(&[], &meshes, 1).is_none());
}

fn cylinder(radius: f32, half: f32) -> Vec<[f32; 3]> {
    let mut lines = Vec::new();
    for i in 0..48 {
        let point = |n: usize, y: f32| {
            let (s, c) = (std::f32::consts::TAU * n as f32 / 48.).sin_cos();
            [radius * c, y, radius * s]
        };
        for y in [0., half * 2.] {
            lines.extend([point(i, y), point((i + 1) % 48, y)])
        }
        if i % 6 == 0 {
            lines.extend([point(i, 0.), point(i, half * 2.)])
        }
    }
    lines
}
#[test]
fn character_cylinder() {
    let lines = cylinder(0.11, 0.28);
    assert_eq!(lines.len(), 208);
    assert!(
        lines
            .iter()
            .all(|[x, y, z]| (x.hypot(*z) - 0.11).abs() < 1e-6 && (*y == 0. || *y == 0.56))
    );
}
fn grid(
    commands: &mut Commands,
    id: Entity,
    root: &InspectionRoot,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = -lo;
    if let Some(frame) = root.1 {
        lo = Vec3::ZERO;
        hi = Vec3::Y * frame.height;
        if frame.radius > 0. {
            let wire = Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::RENDER_WORLD)
                .with_inserted_attribute(
                    Mesh::ATTRIBUTE_POSITION,
                    cylinder(frame.radius, frame.half),
                );
            commands.spawn((
                ChildOf(id),
                Mesh3d(meshes.add(wire)),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: Color::srgb(0.23, 0.94, 0.65),
                    unlit: true,
                    ..default()
                })),
            ));
        }
    } else {
        for h in &root.0 {
            if let Some(VertexAttributeValues::Float32x3(points)) = meshes
                .get(h)
                .and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION))
            {
                for p in points {
                    lo = lo.min(Vec3::from(*p));
                    hi = hi.max(Vec3::from(*p));
                }
            }
        }
    }
    let step = if root.1.is_some() {
        0.05
    } else {
        (hi - lo).max_element() / 8.
    };
    if !step.is_finite() || step <= 0. {
        return;
    }
    let center = (hi + lo) * 0.5;
    let mesh = floor_mesh(center.with_y(lo.y), step, 24);
    commands.spawn((
        ChildOf(id),
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(floor_material())),
    ));
}

pub(super) fn floor_mesh(center: Vec3, step: f32, extent: i32) -> Mesh {
    let mut lines = Vec::new();
    for i in -extent..=extent {
        let x = i as f32 * step;
        for (a, b) in [
            (x, -extent as f32 * step),
            (x, extent as f32 * step),
            (-extent as f32 * step, x),
            (extent as f32 * step, x),
        ] {
            lines.push([center.x + a, center.y - step * 0.01, center.z + b]);
        }
    }
    Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, lines)
}
pub(super) fn floor_material() -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgb(0.16, 0.21, 0.28),
        unlit: true,
        ..default()
    }
}
