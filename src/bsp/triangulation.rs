/// Fan triangulation for previously validated ordered convex polygons.
pub fn convex_fan(n: usize) -> Option<Vec<[u32; 3]>> {
    if n < 3 || n > u32::MAX as usize {
        return None;
    }
    Some((1..n as u32 - 1).map(|i| [0, i, i + 1]).collect())
}

use super::polygon::Polygon;
/// Add an interior vertex to preserve every boundary segment without degenerate
/// triangles along collinear boundary vertices.
pub fn boundary_fan(p: &Polygon, epsilon: f64) -> Option<(Vec<[f64; 3]>, Vec<[u32; 3]>)> {
    if !p.validate_boundary(epsilon, true) || p.vertices.len() >= u32::MAX as usize {
        return None;
    }
    let mut vertices = p.vertices.clone();
    let n = vertices.len();
    let center: [f64; 3] = std::array::from_fn(|k| vertices.iter().map(|v| v[k] / n as f64).sum());
    if !center.iter().all(|x| x.is_finite()) {
        return None;
    }
    vertices.push(center);
    let triangles = (0..n)
        .map(|i| [n as u32, i as u32, ((i + 1) % n) as u32])
        .collect();
    Some((vertices, triangles))
}
