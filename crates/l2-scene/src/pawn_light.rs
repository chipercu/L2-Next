//! Transient studio lights. Each launch owns its light, independently of the
//! number of particle layers. The studio clock also drives reverse seeks.
use super::*;

#[derive(Deserialize)]
pub(super) struct Cue {
    pub time: f32,
    pub duration: f32,
    pub target: bool,
    #[serde(default)]
    pub slot: usize,
    pub rgba: [f32; 4],
    pub radius: f32,
    pub effect: u8,
}
impl Cue {
    pub fn valid(&self) -> bool {
        (0.0..=600.).contains(&self.time)
            && self.duration > 0.
            && self.duration <= 600.
            && (0.01..=10000.).contains(&self.radius)
            && matches!(self.effect, 12 | 17)
            && self.rgba.iter().all(|v| (0.0..=8.).contains(v))
    }
    fn strength(&self, now: f32) -> f32 {
        let age = now - self.time;
        if age < 0. || age >= self.duration {
            return 0.;
        }
        let fade = (0.2 * self.duration).min(0.16);
        let rise = (0.1 * self.duration).min(0.04);
        self.rgba[3] * (age / rise).min(1.) * ((self.duration - age) / fade).min(1.)
    }
}

#[derive(Default)]
pub(super) struct Rig {
    // Limits GPU light work independently from the particle cap.
    slots: Vec<[Option<Entity>; 2]>,
    local: Vec<Entity>,
}
impl Rig {
    pub fn clear(&mut self, commands: &mut Commands) {
        for entity in self.local.drain(..) {
            commands.entity(entity).try_despawn();
        }
        for entity in self.slots.drain(..).flatten().flatten() {
            commands.entity(entity).try_despawn();
        }
    }
    pub fn update(
        &mut self,
        commands: &mut Commands,
        root: Entity,
        actors: &crowd::skill::Cast,
        cues: &[Cue],
        now: f32,
    ) -> usize {
        self.slots.resize(cues.len(), [None; 2]);
        let mut budget = 8;
        for (cue, handles) in cues.iter().zip(&mut self.slots) {
            let power = cue.strength(now);
            let target = cue.target && crowd::skill::count() > 1;
            let anchor = if power > 0. && budget > 0 {
                actors.anchor(if target { cue.slot.min(2) + 1 } else { 0 }, None, now)
            } else {
                None
            };
            let Some(center) = anchor else {
                for id in handles.iter_mut().filter_map(Option::take) {
                    commands.entity(id).try_despawn();
                }
                continue;
            };
            budget -= 1;
            let range = cue.radius * 0.01;
            let distance = (range * 0.59).min(0.32);
            let [r, g, b, _] = cue.rgba;
            let color = Color::linear_rgb(r, g, b);
            let side = if target { -1. } else { 1. };
            let front = Vec3::new(side * 0.3, 0., 0.954);
            // Color.W is a relative brightness. Match local irradiance across ranges
            // under the editor exposure. UE does not provide physical lumen values.
            let intensity = power * distance * distance * 170000.;
            let cylinder = cue.effect == 17;
            let count = if cylinder { 2 } else { 1 };
            for (i, slot) in handles.iter_mut().take(count).enumerate() {
                let id = *slot.get_or_insert_with(|| commands.spawn(ChildOf(root)).id());
                if cylinder {
                    let pos = center
                        + front * distance
                        + Vec3::Y * distance * if i == 0 { 0.48 } else { -0.48 };
                    commands.entity(id).insert((
                        PointLight {
                            color,
                            intensity: intensity * 0.55,
                            range,
                            shadow_maps_enabled: false,
                            ..default()
                        },
                        Transform::from_translation(pos),
                    ));
                } else {
                    let pos = center + (front + Vec3::Y * 0.5).normalize() * distance;
                    commands.entity(id).insert((
                        SpotLight {
                            color,
                            intensity,
                            range,
                            inner_angle: 0.56,
                            outer_angle: 1.12,
                            shadow_maps_enabled: false,
                            ..default()
                        },
                        Transform::from_translation(pos).looking_at(center, Vec3::Y),
                    ));
                }
            }
        }
        budget
    }
    pub(super) fn emit(&mut self, commands: &mut Commands, root: Entity, sources: &[Flash]) {
        while self.local.len() > sources.len() {
            commands.entity(self.local.pop().unwrap()).try_despawn();
        }
        for (i, f) in sources.iter().enumerate() {
            if self.local.len() == i {
                self.local.push(commands.spawn(ChildOf(root)).id())
            }
            commands.entity(self.local[i]).insert((
                PointLight {
                    intensity: f.intensity,
                    range: f.range,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(f.position),
            ));
        }
    }
}
pub(super) struct Flash {
    launch: (i32, usize, f32),
    position: Vec3,
    range: f32,
    intensity: f32,
}
impl Flash {
    // One LT_FadeOut light per Emitter actor, even with several child layers.
    pub(super) fn gather(
        out: &mut Vec<Self>,
        budget: usize,
        layer: &Launch,
        age: f32,
        position: Vec3,
    ) {
        let Some([radius, duration, power]) = layer.emitter.params.emitter_light else {
            return;
        };
        let launch = (layer.event, layer.joint, layer.time);
        if out.len() >= budget
            || !(0.0..duration).contains(&age)
            || !(0.01..=10000.).contains(&radius)
            || !(0.0..=8.).contains(&power)
            || power == 0.
            || !position.is_finite()
            || out.iter().any(|f| f.launch == launch)
        {
            return;
        }
        let range = radius * 0.01;
        let intensity = power * (1. - age / duration) * (range * 0.59).min(0.32).powi(2) * 170000.;
        out.push(Self {
            launch,
            range,
            intensity,
            position,
        });
    }
}
#[test]
fn local_light_is_shared_and_fades_from_launch() {
    let mut layer:Launch=serde_json::from_str(r#"{"event":2,"count":1,"texture":"","rate":1,"style":3,"params":{"EmitterLight":[20,0.3,1]}}"#).unwrap();
    let mut flashes = vec![];
    for t in [-0.1, 0.3, 0., 0.] {
        Flash::gather(&mut flashes, 2, &layer, t, Vec3::Y)
    }
    assert_eq!(flashes.len(), 1);
    layer.event = 3;
    Flash::gather(&mut flashes, 2, &layer, 0.15, Vec3::X);
    assert_eq!(flashes[1].intensity, flashes[0].intensity * 0.5);
    layer.event = 4;
    Flash::gather(&mut flashes, 2, &layer, 0., Vec3::ZERO);
    assert_eq!(flashes.len(), 2);
}
#[test]
fn lights_are_bounded_and_seekable() {
    let mut cue = Cue {
        time: 1.,
        duration: 0.6,
        target: true,
        slot: 0,
        rgba: [1., 0., 0., 0.7],
        radius: 30.,
        effect: 12,
    };
    assert!(cue.valid());
    assert_eq!(cue.strength(0.9), 0.);
    assert_eq!(cue.strength(1.3), 0.7);
    assert!(cue.strength(1.56) > 0. && cue.strength(1.56) < 0.7);
    assert_eq!(cue.strength(1.61), 0.);
    assert_eq!(cue.strength(1.3), 0.7);
    cue.radius = f32::NAN;
    assert!(!cue.valid());
}
