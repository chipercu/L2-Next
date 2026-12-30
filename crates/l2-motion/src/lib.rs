use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
#[derive(Serialize, Deserialize, Clone)]
pub struct Track {
    #[serde(default)]
    pub bone: String,
    pub parent: usize,
    pub t: Vec<f32>,
    pub q: Vec<[f32; 4]>,
    pub p: Vec<[f32; 3]>,
}
#[derive(Serialize, Deserialize, Clone)]
pub struct Sequence {
    pub frames: i32,
    pub rate: f32,
    pub events: Vec<(f64, String, i32)>,
    pub tracks: Vec<Track>,
}
fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid motion")
}
fn check(ok: bool) -> io::Result<()> {
    if ok { Ok(()) } else { Err(bad()) }
}
impl Sequence {
    fn validate(&self) -> io::Result<()> {
        check(
            (1..=4096).contains(&self.frames)
                && self.rate.is_finite()
                && self.rate > 0.
                && (1..=256).contains(&self.tracks.len())
                && self.events.len() <= 8192,
        )?;
        for (i, t) in self.tracks.iter().enumerate() {
            check(
                t.parent < i.max(1)
                    && t.t.len() == t.q.len()
                    && t.q.len() <= 4096
                    && (t.p.len() == 1 || t.p.len() == t.q.len())
                    && t.t.first() == Some(&0.)
                    && t.t.windows(2).all(|p| p[0] < p[1])
                    && t.t.last().unwrap() < &(self.frames as f32)
                    && t.p.iter().flatten().all(|p| p.is_finite())
                    && t.q
                        .iter()
                        .all(|q| (q.iter().map(|x| x * x).sum::<f32>() - 1.).abs() < 0.001),
            )?;
        }
        Ok(())
    }
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let mut b = b"L2M1".to_vec();
        macro_rules! put {
            ($v:expr) => {
                b.write_all(&$v.to_le_bytes())?
            };
        }
        put!(self.frames);
        put!(self.rate);
        put!(self.events.len() as u16);
        for (time, name, id) in &self.events {
            check(time.is_finite() && name.len() <= 65535)?;
            put!(time);
            put!(id);
            put!(name.len() as u16);
            b.extend_from_slice(name.as_bytes());
        }
        put!(self.tracks.len() as u16);
        for t in &self.tracks {
            b.push(t.parent as u8);
            let constant = t.q.iter().all(|q| q == &t.q[0]) && t.p.iter().all(|p| p == &t.p[0]);
            let n = if constant { 1 } else { t.q.len() };
            put!(n as u16);
            let regular = t.t[..n].iter().enumerate().all(|(i, x)| *x == i as f32);
            b.push(regular as u8);
            if !regular {
                for x in &t.t[..n] {
                    put!(x)
                }
            }
            for q in &t.q[..n] {
                for x in q {
                    put!((x * 32767.).round() as i16)
                }
            }
            let count = if t.p.iter().all(|p| p == &t.p[0]) {
                1
            } else {
                n
            };
            b.push((count > 1) as u8);
            for i in 0..3 {
                let lo = t.p.iter().map(|v| v[i]).fold(f32::INFINITY, f32::min);
                let hi = t.p.iter().map(|v| v[i]).fold(f32::NEG_INFINITY, f32::max);
                put!(lo);
                if count > 1 {
                    let step = (hi - lo) / 65535.;
                    check(step.is_finite())?;
                    // A negative step marks a full-precision axis for large displacements.
                    if step > 0.001 {
                        put!((-1f32));
                        for v in &t.p {
                            put!(v[i])
                        }
                        continue;
                    }
                    put!(step);
                    if step > 0. {
                        for v in &t.p {
                            put!(((v[i] - lo) / step).round() as u16)
                        }
                    }
                }
            }
        }
        Ok(b)
    }

    pub fn decode(mut b: &[u8]) -> io::Result<Self> {
        macro_rules! get {
            ($t:ty) => {{
                let mut bytes = [0; size_of::<$t>()];
                b.read_exact(&mut bytes)?;
                <$t>::from_le_bytes(bytes)
            }};
        }
        check(b.starts_with(b"L2M1"))?;
        b = &b[4..];
        let frames = get!(i32);
        let rate = get!(f32);
        let mut events = vec![];
        let n = get!(u16);
        check(n <= 8192)?;
        for _ in 0..n {
            let time = get!(f64);
            let id = get!(i32);
            let len = get!(u16) as usize;
            check(time.is_finite() && len <= b.len())?;
            events.push((
                time,
                std::str::from_utf8(&b[..len])
                    .map_err(|_| bad())?
                    .to_owned(),
                id,
            ));
            b = &b[len..];
        }
        let count = get!(u16);
        check(count <= 256)?;
        let mut tracks = vec![];
        for _ in 0..count {
            let parent = get!(u8) as usize;
            let n = get!(u16) as usize;
            check((1..=4096).contains(&n))?;
            let regular = get!(u8);
            check(regular <= 1)?;
            let mut t = Vec::with_capacity(n);
            for i in 0..n {
                t.push(if regular == 1 { i as f32 } else { get!(f32) })
            }
            let mut q = vec![[0.; 4]; n];
            for x in q.iter_mut().flatten() {
                *x = get!(i16) as f32 / 32767.;
            }
            let moving = get!(u8);
            check(moving <= 1)?;
            let mut p = vec![[0.; 3]; if moving == 1 { n } else { 1 }];
            for i in 0..3 {
                let lo = get!(f32);
                let step = if moving == 1 { get!(f32) } else { 0. };
                check(step == -1. || (step.is_finite() && step >= 0.))?;
                for v in &mut p {
                    v[i] = if step == -1. {
                        get!(f32)
                    } else if step > 0. {
                        lo + step * get!(u16) as f32
                    } else {
                        lo
                    }
                }
            }
            tracks.push(Track {
                bone: String::new(),
                parent,
                t,
                p,
                q,
            });
        }
        check(b.is_empty())?;
        let result = Self {
            frames,
            rate,
            events,
            tracks,
        };
        result.validate()?;
        Ok(result)
    }
}
#[test]
fn roundtrip() {
    let c = Sequence {
        frames: 3,
        rate: 24.,
        events: vec![(0.5, "hit".into(), 1)],
        tracks: vec![Track {
            bone: String::new(),
            parent: 0,
            t: vec![0., 1.5],
            q: vec![[0., 0., 0., 1.]; 2],
            p: vec![[1.; 3], [2.; 3]],
        }],
    };
    let b = c.encode().unwrap();
    for n in 0..b.len() {
        assert!(Sequence::decode(&b[..n]).is_err())
    }
    let d = Sequence::decode(&b).unwrap();
    assert_eq!(c.tracks[0].p, d.tracks[0].p);
    assert_eq!(c.events, d.events);
}

pub mod cloth;

pub mod profile;

pub mod vertex;
