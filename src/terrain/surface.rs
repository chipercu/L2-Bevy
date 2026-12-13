//! Shared area-weighted normals and world-space UVs for reference surfaces.
use super::reference::ReferenceMesh;
use std::collections::HashMap;
fn key(p: [f32; 3]) -> [u32; 3] {
    p.map(|v| if v == 0. { 0 } else { v.to_bits() })
}
pub fn unify(meshes: &mut [ReferenceMesh]) {
    let mut sums: HashMap<[u32; 3], [f64; 3]> = HashMap::new();
    for m in meshes.iter() {
        for t in m.indices.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| m.positions[i as usize].map(f64::from));
            let u = std::array::from_fn::<_, 3, _>(|i| b[i] - a[i]);
            let v = std::array::from_fn::<_, 3, _>(|i| c[i] - a[i]);
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            for &i in t {
                let s = sums.entry(key(m.positions[i as usize])).or_default();
                for k in 0..3 {
                    s[k] += n[k];
                }
            }
        }
    }
    for m in meshes {
        for (i, &p) in m.positions.iter().enumerate() {
            let n = sums.get(&key(p)).copied().unwrap_or([0., 1., 0.]);
            let len = n.iter().map(|x| x * x).sum::<f64>().sqrt();
            m.normals[i] = if len > 0. {
                n.map(|x| (x / len) as f32)
            } else {
                [0., 1., 0.]
            };
            m.uv[i] = [p[0] / 327.68, -p[2] / 327.68];
        }
    }
}
