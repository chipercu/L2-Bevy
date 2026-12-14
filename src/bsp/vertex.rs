pub type Vertex = [f64; 3];
pub fn lerp(a: Vertex, b: Vertex, t: f64) -> Option<Vertex> {
    if !t.is_finite() || !(0.0..=1.0).contains(&t) {
        return None;
    }
    let v = std::array::from_fn(|i| a[i] * (1. - t) + b[i] * t);
    v.iter().all(|x| x.is_finite()).then_some(v)
}
