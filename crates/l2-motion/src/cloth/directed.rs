//! Experimental interpretation of UIX neighbour masks and response codes.
//! Indexing and lengths come from the asset. Batch ordering and relaxation
//! are editor choices, not a reconstruction of the native solver.
use super::{V, add, delta, dot};
struct Arc {
    from: usize,
    to: usize,
    rest: f32,
}
pub(super) struct Directed {
    lanes: [Vec<Arc>; 6],
}
impl Directed {
    pub(super) fn build(
        edges: &[(usize, usize, f32)],
        responses: &[u8],
        masks: &[u8],
        pins: &[bool],
    ) -> Option<Self> {
        let n = pins.len();
        if masks.len() != n || edges.len() != n * 8 || responses.len() != edges.len() {
            return None;
        }
        let mut lanes: [Vec<Arc>; 6] = Default::default();
        let mut seen = vec![false; n];
        for ((row, codes), &mask) in edges
            .chunks_exact(8)
            .zip(responses.chunks_exact(8))
            .zip(masks)
        {
            let i = row[0].0;
            if i >= n || seen[i] {
                return None;
            }
            seen[i] = true;
            if pins[i] {
                continue;
            }
            // A boundary neighbour may be repeated in several slots. Only
            // one slot is active, but the response can be in another copy.
            let mut selected = 0;
            for (slot, &(source, j, d)) in row.iter().enumerate() {
                if source != i || j >= n || j == i || !d.is_finite() || d <= 0. {
                    return None;
                }
                if mask & (1 << slot) == 0 {
                    continue;
                }
                if row[..slot]
                    .iter()
                    .enumerate()
                    .any(|(k, e)| mask & (1 << k) != 0 && e.1 == j)
                {
                    return None;
                }
                let mut codes_for_pair =
                    row.iter().zip(codes).filter(|(e, r)| e.1 == j && **r != 0);
                let (_, &code) = codes_for_pair.next()?;
                if codes_for_pair.next().is_some() {
                    return None;
                }
                lanes.get_mut((code - 1) as usize)?.push(Arc {
                    from: i,
                    to: j,
                    rest: d,
                });
                selected += 1;
            }
            if selected == 0 || selected != codes.iter().filter(|&&v| v != 0).count() {
                return None;
            }
        }
        Some(Self { lanes })
    }
    pub(super) fn len(&self) -> usize {
        self.lanes.iter().map(Vec::len).sum()
    }
    pub(super) fn project(&self, x: &mut [V], pins: &[bool], stiffness: f32, reverse: bool) {
        // Two successive one-sided corrections leave (1 - k) of the
        // original error on an isolated free pair. A pin never moves.
        let split = 1. - (1. - stiffness).sqrt();
        // Keep upward and downward passes distinct. IDs are categories,
        // not multipliers. Propagate from the fixed seam first.
        // Alternate sweeps to avoid a persistent bias toward one hem edge.
        let order = if reverse {
            [5, 6, 1, 3, 4, 2]
        } else {
            [2, 4, 3, 1, 6, 5]
        };
        for role in order {
            let lane = &self.lanes[role - 1];
            for pos in 0..lane.len() {
                let Arc { from, to, rest } = lane[if reverse { lane.len() - 1 - pos } else { pos }];
                let d = delta(x[to], x[from]);
                let length = dot(d, d).sqrt();
                if length <= 1e-7 {
                    continue;
                }
                let k = if pins[to] { stiffness } else { split };
                x[from] = add(x[from], d, k * (1. - rest / length));
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn masked_duplicates_are_joined_by_neighbour_not_slot() {
        let mut edges = vec![(1, 0, 1.); 8];
        edges.extend([(0, 1, 1.); 8]);
        let pins = [true, false];
        let mut codes = [0; 16];
        codes[6] = 2;
        let s = Directed::build(&edges, &codes, &[1, 1], &pins).unwrap();
        assert_eq!(s.len(), 1);
        let mut x = [[0.; 3], [2., 0., 0.]];
        s.project(&mut x, &pins, 0.6, false);
        assert_eq!(x[0], [0.; 3]);
        assert!((x[1][0] - 1.4).abs() < 1e-6);
        assert!(Directed::build(&edges, &codes, &[0, 1], &pins).is_none());
        assert!(Directed::build(&edges, &codes, &[3, 1], &pins).is_none());
        codes[6] = 7;
        assert!(Directed::build(&edges, &codes, &[1, 1], &pins).is_none());
    }
    #[test]
    fn opposite_responses_are_separate_passes() {
        let mut edges = vec![(0, 1, 1.); 8];
        edges.extend([(1, 0, 1.); 8]);
        let mut codes = [0; 16];
        codes[0] = 3;
        codes[8] = 4;
        let pins = [false, false];
        let s = Directed::build(&edges, &codes, &[1, 1], &pins).unwrap();
        assert_eq!(s.lanes[2][0].from, 0);
        assert_eq!(s.lanes[3][0].from, 1);
        let mut x = [[0.; 3], [2., 0., 0.]];
        s.project(&mut x, &pins, 0.75, false);
        assert_eq!(x[1][0], 1.5);
        assert!((x[0][0] - 0.25).abs() < 1e-6);
    }
}
