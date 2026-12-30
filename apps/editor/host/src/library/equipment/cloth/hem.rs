//! Some Salvation sheets end with width 1 but have a seven-point hem.
//! Recover only the damaged band on the in-memory preview copy.
use super::{Cloth, Grid, Level};

pub(crate) fn template(name: &str, mesh: &Cloth) -> Option<&'static str> {
    if mesh
        .grids
        .values()
        .any(|g| g.node_to_point.contains_key(&0))
    {
        return None;
    }
    match name {
        "FKamaelSimulation.FKamael_Hsm_ad11" => Some("FKamaelSimulation.FKamael_m008_Lsm_ad11"),
        "MKamaelSimulation.MKamael_Hsm_ad11" | "MKamaelSimulation.MKamael_m005_Lsm_ad11" => {
            Some("MKamaelSimulation.MKamael_m008_Lsm_ad11")
        }
        _ => None,
    }
}

fn band(level: &Level, order: &[usize]) -> Option<Vec<[usize; 3]>> {
    let mut inverse = [usize::MAX; 56];
    for (i, &j) in order.iter().enumerate() {
        let slot = inverse.get_mut(j)?;
        if *slot != usize::MAX {
            return None;
        }
        *slot = i;
    }
    let mut triangles = vec![];
    for &(mut tri, _) in &level.faces {
        for i in &mut tri {
            *i = *inverse.get(level.wedges.get(*i)?.0)?;
        }
        tri.sort_unstable();
        if tri[2] >= 42 {
            triangles.push(tri);
        }
    }
    triangles.sort_unstable();
    (triangles.len() == 24).then_some(triangles)
}

fn length(p: &[[f32; 3]], a: usize, b: usize) -> Option<f32> {
    let a = p.get(a)?;
    let b = p.get(b)?;
    let d = (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt();
    (d.is_finite() && d > 0.).then_some(d)
}

pub(crate) fn bind(mesh: &mut Cloth, reference: &Cloth) -> Option<()> {
    let level = mesh.levels.first()?;
    let other = reference.levels.first()?;
    let mut candidates = mesh.grids.values_mut().filter(|g| g.springs.len() == 56);
    let g = candidates.next()?;
    let mut sources = reference
        .grids
        .values()
        .filter(|g| g.node_to_point.contains_key(&0));
    let src: &Grid = sources.next()?;
    let order = src.node_to_point.get(&0)?;
    if candidates.next().is_some()
        || sources.next().is_some()
        || !g.node_to_point.is_empty()
        || g.widths != [7, 7, 7, 7, 7, 7, 7, 1]
        || src.widths != [7; 8]
        || order.len() != 56
        || level.positions.len() != 56
        || other.positions.len() != 56
        || src.springs.len() != 56
        || g.neighbours.len() != 56
        || src.neighbours.len() != 56
        || g.neighbours[..42] != src.neighbours[..42]
        || g.anchors != (0..14).collect::<Vec<_>>()
        || band(level, order)? != band(other, order)?
    {
        return None;
    }
    // Check the candidate permutation against all 392 intact length records.
    // The final six tail entries are outside sum(WidthNodesCounts).
    for (i, row) in g.springs[..49].iter().enumerate() {
        for s in row {
            let j = s.neighbour.unwrap_or(0);
            let d = length(&level.positions, order[i], *order.get(j)?)?;
            let authored = s.distance?;
            if j >= 50 || !authored.is_finite() || (authored - d).abs() > 1e-4 {
                return None;
            }
        }
    }
    let mut springs = g.springs.clone();
    // The penultimate row also points to the collapsed tip. Retain the
    // target's pins, collision shapes, sensitivity, commands and positions.
    springs[42..].copy_from_slice(&src.springs[42..]);
    for (i, row) in springs.iter_mut().enumerate().skip(42) {
        for s in row {
            let j = s.neighbour.unwrap_or(0);
            if j < 35 {
                return None;
            }
            s.distance = Some(length(&level.positions, order[i], *order.get(j)?)?);
        }
    }
    let mut edges = vec![];
    let mut responses = vec![];
    for (i, row) in springs.iter().enumerate() {
        for s in row {
            edges.push((order[i], *order.get(s.neighbour.unwrap_or(0))?, s.distance?));
            responses.push(u8::try_from(s.responsiveness.unwrap_or(0)).ok()?);
        }
    }
    let pins = g.anchors.iter().map(|&i| order[i]).collect::<Vec<_>>();
    let mut sim =
        l2_motion::cloth::Cloth::new(level.positions.clone(), &pins, edges.iter().copied())?;
    sim.set_directed(&edges, &responses, &src.neighbours)?;
    g.springs = springs;
    g.widths.clone_from(&src.widths);
    g.neighbours.clone_from(&src.neighbours);
    g.node_to_point.insert(0, order.clone());
    Some(())
}

#[test]
#[ignore = "Requires the original Salvation UIX files"]
fn cloth_hem_rejects_mismatches() {
    let mut all = super::collect(std::path::Path::new("../../../../Eternity Salvation")).unwrap();
    let name = "FKamaelSimulation.FKamael_Hsm_ad11";
    let mut garment = all.remove(name).unwrap();
    let key = template(name, &garment).unwrap();
    assert!(template("unrelated", &garment).is_none());
    assert!(
        bind(
            &mut garment,
            &all["MKamaelSimulation.MKamael_m008_Lsm_ad11"]
        )
        .is_none()
    );
    let saved = garment.levels[0].positions[2];
    garment.levels[0].positions[2][1] += 0.3;
    let before = serde_json::to_vec(&garment).unwrap();
    assert!(bind(&mut garment, &all[key]).is_none());
    assert_eq!(before, serde_json::to_vec(&garment).unwrap());
    garment.levels[0].positions[2] = saved;
    bind(&mut garment, &all[key]).unwrap();
    assert!(template(name, &garment).is_none());
}
