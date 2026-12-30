//! Vertex animation for the model inspector. Never mutate the shared asset.
use super::*;
use l2_motion::vertex::VertexAnimation;

#[derive(serde::Deserialize)]
struct Extras {
    #[serde(rename = "vertexAnimation")]
    animation: VertexAnimation,
}

#[derive(Component)]
pub(super) struct Playback {
    animation: VertexAnimation,
    meshes: Vec<Handle<Mesh>>,
    start: f32,
    last: Option<usize>,
}
pub(super) fn animation(model: &GltfMesh) -> Option<VertexAnimation> {
    let data = &model.extras.as_ref()?.value;
    if !data.contains("\"vertexAnimation\"") {
        return None;
    }
    let Extras { animation } = serde_json::from_str(data).ok()?;
    animation.valid().then_some(animation)
}
impl Playback {
    pub(super) fn load(model: &GltfMesh, start: f32) -> Option<Self> {
        Some(Self {
            animation: animation(model)?,
            meshes: vec![],
            start,
            last: None,
        })
    }
    pub(super) fn transform(&self) -> Option<Transform> {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for i in 0..self.animation.positions.len() {
            let p = Vec3::from_array(self.animation.position(i));
            min = min.min(p);
            max = max.max(p);
        }
        fit(min, max)
    }
    pub(super) fn attach(&mut self, handle: &mut Handle<Mesh>, meshes: &mut Assets<Mesh>) {
        let Some(mesh) = meshes.get(&*handle) else {
            return;
        };
        if mesh.count_vertices() != self.animation.wedges.len() {
            return;
        }
        *handle = meshes.add(mesh.clone());
        self.meshes.push(handle.clone());
    }
    fn apply(&mut self, meshes: &mut Assets<Mesh>, seconds: f32) {
        let a = &self.animation;
        let frame = a.frame(seconds - self.start);
        if self.last == Some(frame) {
            return;
        }
        self.last = Some(frame);
        let first = frame * a.points;
        for handle in &self.meshes {
            let Some(mut mesh) = meshes.get_mut(handle) else {
                continue;
            };
            if let Some(VertexAttributeValues::Float32x3(p)) =
                mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
            {
                for (v, &i) in p.iter_mut().zip(&a.wedges) {
                    *v = a.position(first + i)
                }
            }
            if let Some(VertexAttributeValues::Float32x3(n)) =
                mesh.attribute_mut(Mesh::ATTRIBUTE_NORMAL)
            {
                for (v, &i) in n.iter_mut().zip(&a.wedges) {
                    *v = a.normal(first + i)
                }
            }
        }
    }
}
pub(super) fn animate(
    time: Res<Time<Real>>,
    mut players: Query<&mut Playback>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    for mut player in &mut players {
        player.apply(&mut meshes, time.elapsed_secs())
    }
}

#[test]
fn animation_moves_seams_together_and_preserves_original() {
    use bevy::mesh::PrimitiveTopology;
    let mut meshes = Assets::<Mesh>::default();
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, Default::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0f32; 3]; 3]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0f32; 3]; 3]);
    let base = meshes.add(mesh);
    let mut copy = base.clone();
    let mut p = Playback {
        animation: VertexAnimation {
            points: 2,
            wedges: vec![0, 1, 0],
            positions: vec![0, 0, 100, 200],
            normals: vec![0; 4],
            clips: vec![l2_motion::vertex::VertexClip {
                name: "test".into(),
                start: 0,
                frames: 2,
                rate: 1.,
                events: vec![],
            }],
        },
        meshes: vec![],
        start: 0.,
        last: None,
    };
    p.attach(&mut copy, &mut meshes);
    p.apply(&mut meshes, 1.);
    let positions = |h: &Handle<Mesh>| {
        let VertexAttributeValues::Float32x3(v) = meshes
            .get(h)
            .unwrap()
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
        else {
            panic!()
        };
        v.clone()
    };
    assert_eq!(positions(&copy), [[1., 0., 0.], [2., 0., 0.], [1., 0., 0.]]);
    assert_eq!(positions(&base), [[0.; 3]; 3]);
}
