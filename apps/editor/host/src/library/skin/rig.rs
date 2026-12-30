type Result<T> = std::result::Result<T, &'static str>;
type Q = [f64; 4];
type P = [f64; 3];
pub fn translate([x, y, z]: P, s: f64, sole: f64) -> P {
    [-x, z - sole, -y].map(|v| v * s)
}
fn unit<const N: usize>(a: [f64; N]) -> Result<[f64; N]> {
    let norm = l2_import::package::skeletal::norm(&a);
    if !norm.is_finite() || norm == 0. {
        return Err("invalid direction");
    }
    Ok(a.map(|x| x / norm))
}
pub fn normal([x, y, z]: P) -> Result<P> {
    unit([-x, z, -y])
}
pub fn orient([x, y, z, w]: Q, i: usize) -> Result<Q> {
    unit(if i == 0 {
        [x, -z, y, w]
    } else {
        [-x, z, -y, w]
    })
}
fn mul([x, y, z, w]: Q, [a, b, c, d]: Q) -> Q {
    [
        w * a + x * d + y * c - z * b,
        w * b + y * d + z * a - x * c,
        w * c + z * d + x * b - y * a,
        w * d - x * a - y * b - z * c,
    ]
}
fn inv([x, y, z, w]: Q) -> Q {
    [-x, -y, -z, w]
}
fn rotate(q: Q, [x, y, z]: P) -> P {
    mul(mul(q, [x, y, z, 0.]), inv(q))[..3].try_into().unwrap()
}
#[derive(Clone, Copy)]
pub struct Pose {
    pub p: P,
    pub q: Q,
}
impl Pose {
    pub fn child(self, c: Self) -> Result<Self> {
        let offset = rotate(self.q, c.p);
        Ok(Self {
            p: std::array::from_fn(|i| self.p[i] + offset[i]),
            q: unit(mul(self.q, c.q))?,
        })
    }
    pub fn inverse(self) -> [f64; 16] {
        let mut m = [0.; 16];
        let q = inv(self.q);
        for i in 0..3 {
            let mut v = [0.; 3];
            v[i] = 1.;
            m[i * 4..i * 4 + 3].copy_from_slice(&rotate(q, v))
        }
        m[12..15].copy_from_slice(&rotate(q, self.p.map(|x| -x)));
        m[15] = 1.;
        m
    }
}
