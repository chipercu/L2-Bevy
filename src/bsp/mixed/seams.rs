//! Conservative seam subdivision; never move or delete existing vertices.
use super::{best_residual, Polygon};

pub(super) fn conform_straight_chains(ps: &[Polygon], epsilon: f64, budget: usize) -> Vec<Polygon> {
    let original = ps.to_vec();
    if budget == 0 || !epsilon.is_finite() || epsilon <= 0. {
        return original;
    }
    // Use existing points only. Accept a candidate only after full boundary
    // validation and strict improvement of the residual topology score.
    match super::super::repair::subdivide_edges(ps, budget) {
        Ok(candidate) => best_residual(original, candidate, epsilon),
        Err(_) => original,
    }
}
