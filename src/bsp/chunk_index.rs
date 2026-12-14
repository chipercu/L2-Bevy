use super::spatial::Cell;
use std::collections::BTreeMap;
pub type Index = BTreeMap<Cell, [[f32; 3]; 2]>;
pub fn decode(bytes: &[u8]) -> Result<Index, &'static str> {
    if bytes.len() > 4 * 1024 * 1024 {
        return Err("index size");
    }
    let mut lines = std::str::from_utf8(bytes)
        .map_err(|_| "index encoding")?
        .lines();
    if lines.next() != Some("BSI1") {
        return Err("index magic");
    }
    let mut out = Index::new();
    for line in lines {
        let mut fields = line.split_whitespace();
        let mut next = || fields.next().ok_or("missing field");
        let x = next()?.parse::<i32>().map_err(|_| "cell x")?;
        let z = next()?.parse::<i32>().map_err(|_| "cell z")?;
        let mut bounds = [[0f32; 3]; 2];
        for v in bounds.iter_mut().flatten() {
            *v = next()?.parse().map_err(|_| "bounds")?;
            if !v.is_finite() {
                return Err("nonfinite bounds");
            }
        }
        if fields.next().is_some()
            || (0..3).any(|a| bounds[0][a] > bounds[1][a])
            || out.len() >= 10000
            || out.insert(Cell(x, z), bounds).is_some()
        {
            return Err("invalid index entry");
        }
    }
    Ok(out)
}
pub fn select(index: &Index, camera: [f64; 3], radius: f64, limit: usize) -> Vec<Cell> {
    if !camera.iter().all(|v| v.is_finite()) || !radius.is_finite() || radius < 0. {
        return vec![];
    }
    let mut v: Vec<_> = index
        .iter()
        .filter_map(|(&id, b)| {
            let dist = [0, 2]
                .into_iter()
                .map(|a| {
                    (f64::from(b[0][a]) - camera[a])
                        .max(camera[a] - f64::from(b[1][a]))
                        .max(0.)
                })
                .fold(0f64, |a, b| a.hypot(b));
            (dist <= radius).then_some((dist, id))
        })
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    v.into_iter().take(limit).map(|(_, id)| id).collect()
}
#[cfg(test)]
#[test]
fn strict_index() {
    let i = decode(b"BSI1\n-1 2 -10 0 0 20 1 1\n").unwrap();
    assert_eq!(select(&i, [-10., 0., 0.], 0., 1), vec![Cell(-1, 2)]);
    assert!(decode(b"BSI1\n0 0 NaN 0 0 1 1 1").is_err());
    assert!(decode(b"BSI1\n0 0 2 0 0 1 1 1").is_err());
}

pub fn select_hysteresis(
    index: &Index,
    camera: [f64; 3],
    enter: f64,
    exit: f64,
    limit: usize,
    retained: &std::collections::BTreeSet<Cell>,
) -> Vec<Cell> {
    if !enter.is_finite()
        || !exit.is_finite()
        || enter < 0.
        || exit < enter
        || !camera.iter().all(|v| v.is_finite())
    {
        return vec![];
    }
    let mut candidates = Vec::new();
    for (&id, b) in index {
        let dist = [0, 2]
            .into_iter()
            .map(|a| {
                (f64::from(b[0][a]) - camera[a])
                    .max(camera[a] - f64::from(b[1][a]))
                    .max(0.)
            })
            .fold(0f64, |a, b| a.hypot(b));
        let keep = retained.contains(&id);
        if dist <= if keep { exit } else { enter } {
            candidates.push((
                if keep {
                    (dist - (exit - enter)).max(0.)
                } else {
                    dist
                },
                id,
            ));
        }
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    candidates
        .into_iter()
        .take(limit)
        .map(|(_, id)| id)
        .collect()
}
#[cfg(test)]
#[test]
fn hysteresis_band() {
    let i = decode(b"BSI1\n0 0 0 0 0 1 1 1\n").unwrap();
    let mut retained = std::collections::BTreeSet::new();
    assert!(select_hysteresis(&i, [6., 0., 0.], 4., 6., 1, &retained).is_empty());
    retained.insert(Cell(0, 0));
    assert_eq!(
        select_hysteresis(&i, [6., 0., 0.], 4., 6., 1, &retained),
        vec![Cell(0, 0)]
    );
    assert!(select_hysteresis(&i, [8., 0., 0.], 4., 6., 1, &retained).is_empty());
}
