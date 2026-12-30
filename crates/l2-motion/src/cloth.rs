//! Fixed-step, position-based cloth in caller coordinates. No frame allocations.
type V = [f32; 3];
fn delta(a: V, b: V) -> V {
    std::array::from_fn(|k| a[k] - b[k])
}
fn add(a: V, b: V, s: f32) -> V {
    std::array::from_fn(|k| a[k] + b[k] * s)
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn valid(p: V) -> bool {
    p.iter().all(|x| x.is_finite() && x.abs() < 1e6)
}
mod contact;
pub mod cues;
mod directed;
#[derive(Clone, Copy)]
pub struct Capsule {
    pub a: V,
    pub b: V,
    pub radius: f32,
}
impl Capsule {
    fn project(&self, p: V, caps: [bool; 2]) -> V {
        let axis = delta(self.b, self.a);
        let along = dot(delta(p, self.a), axis) / dot(axis, axis).max(1e-12);
        if (along < 0. && !caps[0]) || (along > 1. && !caps[1]) {
            return p;
        }
        let t = along.clamp(0., 1.);
        let center = add(self.a, axis, t);
        let d = delta(p, center);
        let l = dot(d, d).sqrt();
        if l >= self.radius {
            return p;
        }
        if l > 1e-7 {
            return add(center, d, self.radius / l);
        }
        let mut normal = [-axis[1], axis[0], 0.];
        if dot(normal, normal) < 1e-12 {
            normal = [1., 0., 0.]
        }
        add(center, normal, self.radius / dot(normal, normal).sqrt())
    }
}
pub struct Cloth {
    points: Vec<V>,
    previous: Vec<V>,
    pinned: Vec<bool>,
    sensitivity: Vec<V>,
    caps: Vec<[bool; 2]>,
    links: Vec<(usize, usize, f32)>,
    // Minimum spans across pairs of adjacent springs, only for UIX sheets.
    bends: Vec<(usize, usize, f32)>,
    travel: Vec<f32>,
    depth: f32,
    surface: contact::Surface,
    directed: Option<directed::Directed>,
}
impl Cloth {
    /// The current animation pose can be ahead of the two simulation
    /// samples used for display. Resolve contacts without feeding render
    /// frame timing back into Verlet history or the fixed-step constraints.
    pub fn constrain_display(&self, output: &mut [V], body: &[Capsule], across: V) {
        if output.len() != self.points.len() {
            return;
        }
        // A correction for a vertex may pull an adjacent face back inside.
        // Bound the extra work and stop as soon as all samples are clear.
        for pass in 0..32 {
            // On tight turns the row constraint can push a face back into
            // the body. Give unresolved contacts the last word.
            let width = if pass < 16 {
                self.surface.keep_width(output, &self.pinned, across)
            } else {
                0.
            };
            let mut correction =
                width.max(
                    self.surface
                        .uix_contacts(output, body, &self.pinned, &self.caps),
                );
            for (i, p) in output.iter_mut().enumerate() {
                if !self.pinned[i] {
                    let next = contact::Surface::uix_point(*p, body, &self.caps);
                    let d = delta(next, *p);
                    correction = correction.max(dot(d, d));
                    *p = next;
                }
            }
            if correction <= 1e-8
                || (pass >= 5 && correction <= 2.5e-7)
                || (pass >= 15 && correction <= 1e-6)
            {
                break;
            }
        }
    }
    /// Register the simulation triangles in bind pose, before any motion.
    pub fn set_surface(&mut self, faces: &[[usize; 3]]) -> bool {
        let Some(s) = contact::Surface::build(&self.points, faces) else {
            return false;
        };
        self.surface = s;
        true
    }
    pub fn reset(&mut self, points: &[V]) -> bool {
        if points.len() != self.points.len() || !points.iter().copied().all(valid) {
            return false;
        }
        self.points.copy_from_slice(points);
        self.previous.copy_from_slice(points);
        true
    }
    pub const DT: f32 = 1. / 120.;
    pub fn new(
        points: Vec<V>,
        anchors: &[usize],
        edges: impl IntoIterator<Item = (usize, usize, f32)>,
    ) -> Option<Self> {
        let n = points.len();
        if n < 2 || anchors.is_empty() || !points.iter().copied().all(valid) {
            return None;
        }
        let mut pinned = vec![false; n];
        for &i in anchors {
            *pinned.get_mut(i)? = true
        }
        let mut links = std::collections::BTreeMap::new();
        for (i, j, d) in edges {
            if i >= n || j >= n || !d.is_finite() || d <= 0. || d >= 1e6 || i == j {
                return None;
            }
            if let Some(old) = links.insert((i.min(j), i.max(j)), d)
                && (old - d).abs() > 0.0001
            {
                return None;
            }
        }
        if links.is_empty() {
            return None;
        }
        Some(Self {
            previous: points.clone(),
            points,
            pinned,
            sensitivity: vec![],
            caps: vec![],
            bends: vec![],
            travel: vec![],
            depth: 0.,
            surface: Default::default(),
            directed: None,
            links: links.into_iter().map(|((i, j), d)| (i, j, d)).collect(),
        })
    }
    /// Move the Verlet history together with the cloth, without injecting
    /// the displacement of the reference frame into the next velocity.
    pub fn carry(&mut self, transform: impl Fn(V) -> V) {
        for p in self.points.iter_mut().chain(&mut self.previous) {
            *p = transform(*p);
        }
    }

    pub fn points(&self) -> &[V] {
        &self.points
    }

    /// One 120 Hz step. Targets are indexed like points. Only anchors follow them.
    pub fn step(&mut self, targets: &[V], gravity: V, body: &[Capsule]) -> bool {
        self.advance(targets, gravity, body, 0., 1., None)
    }

    /// Soft attraction preserves a styled strand while the free joints lag behind the head.
    pub fn step_strands(&mut self, targets: &[V], body: &[Capsule]) -> bool {
        self.advance(targets, [0., -1.2, 0.], body, 0.018, 1., None)
    }

    fn advance(
        &mut self,
        targets: &[V],
        gravity: V,
        body: &[Capsule],
        attraction: f32,
        stiffness: f32,
        floor: Option<f32>,
    ) -> bool {
        if targets.len() != self.points.len()
            || !(0.0..=1.).contains(&stiffness)
            || floor.is_some_and(|v| !v.is_finite())
            || !valid(gravity)
            || !targets.iter().copied().all(valid)
            || body
                .iter()
                .any(|c| !valid(c.a) || !valid(c.b) || !(0.0..1e6).contains(&c.radius))
        {
            return false;
        }
        for (i, p) in self.points.iter_mut().enumerate() {
            let v = delta(*p, self.previous[i]);
            // A sudden contact or fast swing can move a node by a large
            // fraction of the entire cape in a single tick. Limit only that
            // residual Verlet velocity, in lengths of this sheet per tick.
            let retention = if self.depth > 0. {
                let excess = (dot(v, v).sqrt() / self.depth - 0.012).max(0.);
                0.94 / (1. + 3. * excess)
            } else {
                0.94
            };
            let gravity = if let Some(gain) = self.sensitivity.get(i) {
                std::array::from_fn(|k| gravity[k] * gain[k])
            } else {
                gravity
            };
            self.previous[i] = *p;
            *p = if self.pinned[i] {
                targets[i]
            } else {
                add(
                    add(add(*p, v, retention), gravity, Self::DT * Self::DT),
                    delta(targets[i], *p),
                    attraction,
                )
            };
        }
        for iteration in 0..8 {
            // A pair of adjacent triangles can fold flat while all its
            // edge lengths still match. Resist compression across the fold
            // before projecting the original springs and contacts.
            for &(i, j, span) in &self.bends {
                let d = delta(self.points[j], self.points[i]);
                let d2 = dot(d, d);
                if d2 >= span * span || d2 < 1e-14 {
                    continue;
                }
                let weight = if self.pinned[i] || self.pinned[j] {
                    1.
                } else {
                    0.5
                };
                let correction = 0.14 * stiffness * weight * (1. - span / d2.sqrt());
                if !self.pinned[i] {
                    self.points[i] = add(self.points[i], d, correction);
                }
                if !self.pinned[j] {
                    self.points[j] = add(self.points[j], d, -correction);
                }
            }
            if let Some(directed) = &self.directed {
                directed.project(
                    &mut self.points,
                    &self.pinned,
                    stiffness,
                    iteration % 2 == 1,
                );
                self.surface.untwist(
                    &mut self.points,
                    targets,
                    |i| if self.pinned[i] { 0. } else { 1. },
                    stiffness,
                );
                if matches!(iteration, 0 | 4 | 7) {
                    self.surface
                        .uix_contacts(&mut self.points, body, &self.pinned, &self.caps);
                }
            } else {
                for &(i, j, rest) in &self.links {
                    let d = delta(self.points[j], self.points[i]);
                    let len = dot(d, d).sqrt();
                    if len < 1e-7 {
                        continue;
                    }
                    let w = if self.pinned[i] || self.pinned[j] {
                        1.
                    } else {
                        0.5
                    };
                    let s = stiffness * w * (len - rest) / len;
                    if !self.pinned[i] {
                        self.points[i] = add(self.points[i], d, s)
                    }
                    if !self.pinned[j] {
                        self.points[j] = add(self.points[j], d, -s)
                    }
                }
            }
            for (i, p) in self.points.iter_mut().enumerate() {
                if !self.pinned[i] {
                    if let Some(&limit) = self.travel.get(i) {
                        let d = delta(*p, targets[i]);
                        let len2 = dot(d, d);
                        if len2 > limit * limit {
                            *p = add(targets[i], d, limit / len2.sqrt());
                        }
                    }
                    *p = contact::Surface::uix_point(*p, body, &self.caps);
                    if let Some(y) = floor {
                        p[1] = p[1].max(y)
                    }
                }
            }
        }
        true
    }
}
#[test]
fn contact_and_anchors() {
    let p = vec![[0., 0., 0.], [1., 0., 0.]];
    let mut c = Cloth::new(p.clone(), &[0], [(0, 1, 1.), (1, 0, 1.)]).unwrap();
    assert_eq!(c.links.len(), 1);
    let body = Capsule {
        a: [1., 0., -1.],
        b: [1., 0., 1.],
        radius: 0.2,
    };
    assert!(!c.step(&[], [0.; 3], &[]));
    assert!(c.step(&p, [0.; 3], &[body]));
    assert_eq!(c.points()[0], p[0]);
    let d = delta(c.points()[1], p[1]);
    assert!(dot(d, d) >= 0.03999);
    assert!(Cloth::new(p, &[2], [(0, 1, 1.)]).is_none());
}

#[test]
fn impulse_decays_and_reset_discards_velocity() {
    let rest = vec![[0., 0., 0.], [1., 0., 0.]];
    let mut cloth = Cloth::new(rest.clone(), &[0], [(0, 1, 1.)]).unwrap();
    cloth.previous[1][1] = -0.02;
    for _ in 0..120 {
        assert!(cloth.step(&rest, [0.; 3], &[]));
    }
    let velocity = delta(cloth.points[1], cloth.previous[1]);
    assert!(dot(velocity, velocity).sqrt() < 0.0001);
    assert!(cloth.reset(&rest));
    assert!(cloth.step(&rest, [0.; 3], &[]));
    assert_eq!(cloth.points(), rest);
}

#[test]
fn moving_strand_recovers_after_contact() {
    let mut targets = [[0., 0., 0.], [0., -0.1, 0.], [0., -0.2, 0.]];
    let mut sim = Cloth::new(targets.to_vec(), &[0, 1], [(0, 1, 0.1), (1, 2, 0.1)]).unwrap();
    for p in &mut targets {
        p[0] += 0.02
    }
    let c = Capsule {
        a: [0., -0.2, 0.],
        b: [0., -0.21, 0.],
        radius: 0.012,
    };
    assert!(sim.step_strands(&targets, &[c]));
    assert_eq!(sim.points()[1], targets[1]);
    let free = sim.points()[2];
    assert!(
        free[0] < 0.02
            && dot(delta(free, [0., -0.2, 0.]), delta(free, [0., -0.2, 0.])) >= 0.01199f32.powi(2)
    );
    for _ in 0..240 {
        assert!(sim.step_strands(&targets, &[]));
    }
    assert!((sim.points()[2][0] - 0.02).abs() < 0.0001);
}

/// Render between completed physics ticks. Each substep samples the input pose
/// at the tick's real position within this frame, including the previous fraction.
#[derive(Default)]
pub struct ClothClock {
    fraction: f64,
}
impl ClothClock {
    pub fn advance(&mut self, dt: f32) -> impl Iterator<Item = f32> + use<> {
        let span = f64::from(dt.clamp(0., 0.1)) * 120.;
        let start = self.fraction;
        let ticks = (start + span).floor() as usize;
        self.fraction = start + span - ticks as f64;
        (1..=ticks).map(move |i| ((i as f64 - start) / span) as f32)
    }
    pub fn fraction(&self) -> f32 {
        self.fraction as f32
    }
}
impl Cloth {
    pub fn interpolate(&self, alpha: f32, output: &mut [V]) {
        for ((v, &prev), &now) in output.iter_mut().zip(&self.previous).zip(&self.points) {
            *v = add(prev, delta(now, prev), alpha);
        }
    }
}

/// Area-weighted normals shared by all UV wedges of a physical point.
/// A zero result for a temporarily collapsed fan is handled by the caller.
pub fn surface_normals(points: &[V], faces: &[[usize; 3]], output: &mut [V]) -> bool {
    if output.len() != points.len() {
        return false;
    }
    output.fill([0.; 3]);
    for &[a, b, c] in faces {
        if a >= points.len() || b >= points.len() || c >= points.len() {
            return false;
        }
        let [x, y, z] = delta(points[b], points[a]);
        let [u, v, w] = delta(points[c], points[a]);
        let n = [y * w - z * v, z * u - x * w, x * v - y * u];
        for i in [a, b, c] {
            output[i] = add(output[i], n, 1.)
        }
    }
    for n in output {
        let len = dot(*n, *n).sqrt();
        if !len.is_finite() {
            return false;
        }
        if len > 1e-12 {
            *n = n.map(|v| v / len)
        } else {
            *n = [0.; 3]
        }
    }
    true
}
#[test]
fn normals_follow_folds() {
    let mut p = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [1., 1., 0.]];
    let faces = [[0, 1, 2], [2, 1, 3]];
    let mut n = [[0.; 3]; 4];
    assert!(surface_normals(&p, &faces, &mut n));
    assert_eq!(n, [[0., 0., 1.]; 4]);
    p[3][2] = 1.;
    assert!(surface_normals(&p, &faces, &mut n));
    assert_eq!(n[0], [0., 0., 1.]);
    assert_eq!(n[1], n[2]);
    assert!(n[3][2] < n[1][2] && n[1][2] < 1.);
    assert!(n.iter().all(|&v| (dot(v, v) - 1.).abs() < 1e-5));
    assert!(!surface_normals(&p, &[[0, 1, 4]], &mut n));
}
#[test]
fn fixed_ticks_match_at_different_render_rates() {
    for hz in [30, 60, 75, 90, 120, 144, 240] {
        let mut clock = ClothClock::default();
        let mut ticks = 0;
        let mut sim = Cloth::new(vec![[0.; 3], [0., -1., 0.]], &[0, 1], [(0, 1, 1.)]).unwrap();
        for frame in 0..hz {
            for alpha in clock.advance(1. / hz as f32) {
                ticks += 1;
                let t = (frame as f32 + alpha) / hz as f32;
                assert!((t - ticks as f32 / 120.).abs() < 1e-5);
                assert!(sim.step(&[[t, 0., 0.], [t, -1., 0.]], [0.; 3], &[]));
            }
            let mut pose = [[0.; 3]; 2];
            sim.interpolate(clock.fraction(), &mut pose);
            assert!(
                (pose[0][0] - ((frame + 1) as f32 / hz as f32 - 1. / 120.).max(0.)).abs() < 1e-5
            );
        }
        assert!((119..=120).contains(&ticks));
    }
}

// Defaults serialized by the client's Engine.SimulationNotify class.
// Force and terrain height use package units, not GLB coordinates.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Cue {
    pub frame: f32,
    pub force: V,
    pub use_force: bool,
    pub stiffness: f32,
    pub reset: f32,
    pub terrain: bool,
    pub height: f32,
}
impl Default for Cue {
    fn default() -> Self {
        Self {
            frame: -1.,
            force: [0.; 3],
            use_force: true,
            stiffness: 0.5,
            reset: -1.,
            terrain: false,
            height: 0.3,
        }
    }
}
impl Cue {
    pub fn valid(&self) -> bool {
        valid(self.force)
            && self.frame.is_finite()
            && self.height.is_finite()
            && (0.0..=1.).contains(&self.stiffness)
            && (-1.0..=1.).contains(&self.reset)
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Profile {
    pub scale: f32,
    pub cues: std::collections::BTreeMap<String, Vec<Cue>>,
    pub sensitivity: Vec<V>,
    pub caps: Vec<[bool; 2]>,
    pub responses: Vec<u8>,
}
impl Profile {
    pub fn cue(&self, name: &str, frame: f32) -> Option<Cue> {
        let list = self.cues.get(name)?;
        let mut best = None;
        for &c in list {
            if c.frame <= frame && best.is_none_or(|old: Cue| old.frame < c.frame) {
                best = Some(c)
            }
        }
        best
    }
    pub fn drive(&self, name: &str, frame: f32) -> Drive {
        let Some(c) = self.cue(name, frame) else {
            return Drive::default();
        };
        let [x, y, z] = c.force;
        Drive {
            force: if c.use_force {
                [-x, z, -y].map(|a| a * self.scale * 10.)
            } else {
                [0.; 3]
            },
            stiffness: c.stiffness,
            floor: c.terrain.then_some(c.height * self.scale),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Drive {
    pub force: V,
    pub stiffness: f32,
    pub floor: Option<f32>,
}
impl Default for Drive {
    fn default() -> Self {
        Self {
            force: [0., -2.45, 0.],
            stiffness: 1.,
            floor: None,
        }
    }
}
impl Cloth {
    // UIX stores directed neighbour roles. Resolve repeated boundary slots once.
    // Use the roles as constraint batches; numeric IDs are not stiffness factors.
    pub fn configure(
        &mut self,
        p: &Profile,
        edges: &[(usize, usize, f32)],
        contacts: usize,
    ) -> bool {
        if edges.len() != p.responses.len()
            || contacts != p.caps.len()
            || p.sensitivity.len() != self.points.len()
            || !p.sensitivity.iter().copied().all(valid)
            || !(0.0..=1.).contains(&p.scale)
            || p.scale == 0.
            || p.cues.values().flatten().any(|v| !v.valid())
        {
            return false;
        }
        let mut roles = std::collections::BTreeMap::new();
        for (&(i, j, _), &r) in edges.iter().zip(&p.responses) {
            let family = match r {
                0 => continue,
                2 => 0,
                3 | 4 => 1,
                1 => 2,
                5 | 6 => 3,
                _ => return false,
            };
            let k = (i.min(j), i.max(j));
            roles
                .entry(k)
                .and_modify(|old: &mut u8| *old = (*old).min(family))
                .or_insert(family);
        }
        self.links
            .sort_by_cached_key(|&(i, j, _)| roles.get(&(i, j)).copied().unwrap_or(4));
        // Find opposite neighbours in the bind pose. Do not assume a
        // rectangular grid or use wedge order across UV seams.
        let mut adjacent = vec![Vec::new(); self.points.len()];
        for &(i, j, _) in &self.links {
            if roles.get(&(i, j)).is_some_and(|&r| r <= 2) {
                adjacent[i].push(j);
                adjacent[j].push(i);
            }
        }
        (self.travel, self.depth) = Self::limits(&self.points, &self.pinned);
        self.bends.clear();
        for (center, row) in adjacent.iter().enumerate() {
            for (k, &a) in row.iter().enumerate() {
                let u = delta(self.points[a], self.points[center]);
                for &b in &row[..k] {
                    let v = delta(self.points[b], self.points[center]);
                    if (self.pinned[a] && self.pinned[b])
                        || dot(u, v) >= -0.8 * (dot(u, u) * dot(v, v)).sqrt()
                    {
                        continue;
                    }
                    let d = delta(u, v);
                    self.bends.push((a, b, 0.99 * dot(d, d).sqrt()));
                }
            }
        }
        self.sensitivity.clone_from(&p.sensitivity);
        self.caps.clone_from(&p.caps);
        true
    }
    fn limits(rest: &[V], pinned: &[bool]) -> (Vec<f32>, f32) {
        // The rigid shoulder moves with the skeleton. Bound the excursion
        // near that seam, allowing much more travel towards the hem.
        let mut travel: Vec<f32> = rest
            .iter()
            .map(|&p| {
                rest.iter()
                    .zip(pinned)
                    .filter(|(_, pinned)| **pinned)
                    .map(|(&q, _)| {
                        let d = delta(p, q);
                        dot(d, d).sqrt()
                    })
                    .fold(f32::INFINITY, f32::min)
            })
            .collect();
        let depth = travel.iter().copied().fold(0.0_f32, f32::max).max(1e-6);

        for d in &mut travel {
            *d *= 0.45 + 0.85 * (*d / depth).sqrt();
        }

        (travel, depth)
    }
    pub fn pinned(&self, i: usize) -> bool {
        self.pinned[i]
    }
    /// Bind all eight UIX neighbour slots per node.
    pub fn set_directed(
        &mut self,
        edges: &[(usize, usize, f32)],
        responses: &[u8],
        masks: &[u8],
    ) -> Option<usize> {
        let s = directed::Directed::build(edges, responses, masks, &self.pinned)?;
        let count = s.len();
        self.directed = Some(s);
        Some(count)
    }
    pub fn step_driven(&mut self, targets: &[V], drive: Drive, body: &[Capsule]) -> bool {
        self.advance(targets, drive.force, body, 0., drive.stiffness, drive.floor)
    }
}

#[test]
fn cue_defaults_frame_selection_gain_and_floor() {
    let mut p = Profile {
        scale: 0.01,
        cues: Default::default(),
        caps: vec![],
        sensitivity: vec![[1.; 3], [0.; 3]],
        responses: vec![2],
    };
    let mut c = Cue {
        force: [1., -2., -3.],
        ..Default::default()
    };
    p.cues.insert(
        "clip".into(),
        vec![
            c,
            Cue {
                frame: 10.,
                use_force: false,
                ..c
            },
        ],
    );
    assert_eq!(p.cue("clip", 9.), Some(c));
    let scaled = p.drive("clip", 0.);
    for (v, expected) in scaled.force.into_iter().zip([-0.1, -0.30, 0.2]) {
        assert!((v - expected).abs() < 1e-6);
    }
    assert_eq!(p.drive("missing", 0.).force, Drive::default().force);
    assert_eq!(p.drive("clip", 10.).force, [0.; 3]);
    let target = [[0.; 3], [0., -1., 0.]];
    let e = [(0, 1, 1.)];
    let mut s = Cloth::new(target.to_vec(), &[0], e).unwrap();
    assert!(s.configure(&p, &e, 0));
    assert!(s.step_driven(&target, p.drive("clip", 0.), &[]));
    assert_eq!(s.points(), target);
    c.stiffness = f32::NAN;
    assert!(!c.valid());
    let body = Capsule {
        a: [0.; 3],
        b: [0., 1., 0.],
        radius: 0.2,
    };
    let v = [0., 1.1, 0.];
    assert_eq!(body.project(v, [false, false]), v);
    assert_ne!(body.project(v, [false, true]), v);
    assert!(s.step_driven(
        &target,
        Drive {
            floor: Some(-0.8),
            ..Drive::default()
        },
        &[]
    ));
    assert_eq!(s.points()[1][1], -0.8);
}

#[test]
fn fold_resistance_preserves_pins_and_transport_does_not_add_velocity() {
    let rest = [[0., 0., 0.], [0., -1., 0.], [0., -2., 0.]];
    let links = [(0, 1, 1.), (1, 2, 1.)];
    let mut s = Cloth::new(rest.to_vec(), &[0, 1], links).unwrap();
    let profile = Profile {
        scale: 0.01,
        cues: Default::default(),
        caps: vec![],
        sensitivity: vec![[1.; 3]; 3],
        responses: vec![2, 4],
    };
    assert!(s.configure(&profile, &links, 0));
    assert_eq!(s.bends.len(), 1);
    assert!(s.reset(&[rest[0], rest[1], [1., -1., 0.]]));
    for _ in 0..8 {
        assert!(s.step(&rest, [0.; 3], &[]));
    }
    assert_eq!(&s.points()[..2], &rest[..2]);
    assert!(s.points()[2][1] < -1.65);
    assert!(s.reset(&rest));
    let turn = |[x, y, z]: V| [z + 2., y, -x];
    s.carry(turn);
    let moved = rest.map(turn);
    assert!(s.step(&moved, [0.; 3], &[]));
    assert_eq!(s.points(), moved);
}

#[test]
fn cloth_cannot_flip_over_the_shoulder_but_the_hem_can_swing() {
    let target = [[0., 0., 0.], [0., -1., 0.], [0., -2., 0.], [0., -3., 0.]];
    let links = [(0, 1, 1.), (1, 2, 1.), (2, 3, 1.)];
    let mut s = Cloth::new(target.to_vec(), &[0], links).unwrap();
    let profile = Profile {
        scale: 0.01,
        cues: Default::default(),
        caps: vec![],
        sensitivity: vec![[1.; 3]; 4],
        responses: vec![2, 3, 3],
    };
    assert!(s.configure(&profile, &links, 0));
    assert!(s.travel[1] < 1. && s.travel[3] > 3.);
    assert!(s.reset(&target.map(|[x, y, z]| [x, -y, z])));
    assert!(s.step(&target, [0.; 3], &[]));
    assert!(s.points()[1][1] < 0.);
    assert_eq!(s.points()[0], target[0]);
}

#[test]
fn fast_cloth_impulses_decay_without_damping_idle_or_hair_further() {
    let response = |distance: f32, configured: bool, size: f32| {
        let rest = [[0., 0., 0.], [0., -size, 0.]];
        let links = [(0, 1, size)];
        let mut s = Cloth::new(rest.to_vec(), &[0], links).unwrap();
        if configured {
            let p = Profile {
                scale: 0.01,
                cues: Default::default(),
                caps: vec![],
                sensitivity: vec![[1.; 3]; 2],
                responses: vec![2],
            };
            assert!(s.configure(&p, &links, 0));
        }
        s.previous[1][0] = -distance * size;
        assert!(s.step_driven(
            &rest,
            Drive {
                force: [0.; 3],
                stiffness: 0.,
                floor: None
            },
            &[]
        ));
        s.points()[1][0] / (distance * size)
    };
    assert!((response(0.01, true, 1.) - 0.94).abs() < 1e-5);
    assert!((response(0.1, false, 1.) - 0.94).abs() < 1e-5);
    let carry = response(0.1, true, 1.);
    assert!(carry > 0.7 && carry < 0.76);
    assert!((carry - response(0.1, true, 0.25)).abs() < 1e-5);
}

#[test]
fn display_contacts_follow_pose_without_touching_tick_history() {
    let rest = [[-1., -1., 0.05], [1., -1., 0.05], [0., 2., 0.05]];
    let links = [(0, 1, 2.), (1, 2, 10f32.sqrt()), (0, 2, 10f32.sqrt())];
    let mut sim = Cloth::new(rest.to_vec(), &[0], links).unwrap();
    let p = Profile {
        scale: 0.01,
        cues: Default::default(),
        caps: vec![[true; 2]],
        sensitivity: vec![[1.; 3]; 3],
        responses: vec![2; 3],
    };
    assert!(sim.configure(&p, &links, 1));
    assert!(sim.set_surface(&[[0, 1, 2]]));
    let body = [Capsule {
        a: [0.; 3],
        b: [0.; 3],
        radius: 0.2,
    }];
    let mut out = rest;
    sim.constrain_display(&mut out, &body, [1., 0., 0.]);
    assert_eq!(out[0], rest[0]);
    assert!((out[0][2] + out[1][2] + out[2][2]) / 3. >= 0.2);
    assert_eq!(sim.points(), rest);
    assert_eq!(sim.previous, rest);
}

#[test]
fn uix_keeps_force_ratios_and_caps() {
    let cue = Cue {
        force: [10., -50., -30.],
        stiffness: 0.9,
        ..Default::default()
    };
    let p = Profile {
        scale: 0.01,
        cues: [("run".into(), vec![cue])].into(),
        caps: vec![],
        responses: vec![],
        sensitivity: vec![],
    };
    let a = p.drive("run", 0.);
    for (v, w) in a.force.into_iter().zip([-1., -3., 5.]) {
        assert!((v - w).abs() < 1e-6);
    }
    let body = Capsule {
        a: [0.; 3],
        b: [0., 1., 0.],
        radius: 0.2,
    };
    for (point, open) in [
        ([0., -0.1, 0.], [false, true]),
        ([0., 1.1, 0.], [true, false]),
    ] {
        assert_eq!(body.project(point, open), point);
        assert_ne!(body.project(point, [true, true]), point);
    }
    let sphere = Capsule { b: body.a, ..body };
    assert_eq!(sphere.project([0., 0.1, 0.], [true, true]), [0., 0.2, 0.]);
}
