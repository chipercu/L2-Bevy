//! Triangulate in source and rounded render space with the same interval splits.
use super::*;
type XY = [f64; 2];
fn turn(a: XY, b: XY, c: XY) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}
fn between(a: XY, b: XY, c: XY) -> bool {
    (0..2).all(|k| a[k].min(b[k]) <= c[k] && c[k] <= a[k].max(b[k]))
}
fn simple(vertices: &[P], normal: P) -> bool {
    let mut axis = 0;
    for k in 1..3 {
        if normal[k].abs() > normal[axis].abs() {
            axis = k
        }
    }
    let len = vertices.len();
    let p = |i: usize| {
        let v = vertices[i % len];
        [v[(axis + 1) % 3], v[(axis + 2) % 3]]
    };
    for i in 0..len {
        let (a, b, c) = (p(i), p(i + 1), p(i + 2));
        if a == b || turn(a, b, c) == 0. && (between(a, b, c) || between(b, c, a)) {
            return false;
        }
        for j in i + 2..len {
            if i == 0 && j + 1 == len {
                continue;
            }
            let (c, d) = (p(j), p(j + 1));
            let (u, v, s, t) = (turn(a, b, c), turn(a, b, d), turn(c, d, a), turn(c, d, b));
            if u * v < 0. && s * t < 0.
                || u == 0. && between(a, b, c)
                || v == 0. && between(a, b, d)
                || s == 0. && between(c, d, a)
                || t == 0. && between(c, d, b)
            {
                return false;
            }
        }
    }
    true
}
fn emit(
    a: usize,
    b: usize,
    split: &[[usize; 15]; 15],
    local: &[P],
    out: &mut Vec<[P; 3]>,
) -> R<()> {
    if b == a + 1 {
        return Ok(());
    }
    let k = split[a][b];
    if k == 0 {
        return Err("No positive triangulation".into());
    }
    out.push([local[a], local[b], local[k]]);
    emit(a, k, split, local, out)?;
    emit(k, b, split, local, out)
}
pub(super) fn append(fragment: &V, out: &mut Vec<[P; 3]>) -> R<()> {
    let p = list(&fragment["points"])?
        .iter()
        .map(vec3)
        .collect::<R<Vec<_>>>()?;
    let [x, y, z, _] = plane(&fragment["plane"])?;
    let n = [x, y, z];
    let render_n = [x, z, y];
    let len = p.len();
    if !(3..=15).contains(&len) {
        return Err("Unexpected diagnostic loop size".into());
    }
    let local = p
        .iter()
        .map(|&[x, y, z]| [(x + 81920.) / 100., z / 100., (y - 147456.) / 100.])
        .collect::<Vec<_>>();
    let render = local
        .iter()
        .map(|p| p.map(|x| x as f32 as f64))
        .collect::<Vec<_>>();
    if !simple(&p, n) || !simple(&render, render_n) {
        return Err("Не удалось восстановить стену".into());
    }
    let mut best = [[0_f64; 15]; 15];
    let mut split = [[0; 15]; 15];
    for (i, row) in best.iter_mut().enumerate().take(len - 1) {
        row[i + 1] = f64::INFINITY
    }
    for span in 2..len {
        for a in 0..len - span {
            let b = a + span;
            for k in a + 1..b {
                let score = best[a][k]
                    .min(best[k][b])
                    .min(dot(normal([p[a], p[k], p[b]]), n))
                    .min(1e4 * dot(normal([render[a], render[b], render[k]]), render_n));
                if score > best[a][b] {
                    best[a][b] = score;
                    split[a][b] = k
                }
            }
        }
    }
    emit(0, len - 1, &split, &local, out)
}
#[test]
fn winding_and_collapsed_edges() {
    let mut f = json!({"plane":[0,0,1,0],"points":[[0,0,0],[100,0,0],[100,100,0],[0,100,0]]});
    let mut tris = vec![];
    append(&f, &mut tris).unwrap();
    assert_eq!(tris.len(), 2);
    assert!(tris.iter().all(|&tri| normal(tri)[1] > 0.));
    f["points"][1] = f["points"][0].clone();
    assert!(append(&f, &mut tris).is_err());
}
