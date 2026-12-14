//! Conservative seam subdivision; never move or delete existing vertices.
use super::{best_residual, Polygon};

pub(super) fn conform_straight_chains(ps: &[Polygon], epsilon: f64, budget: usize) -> Vec<Polygon> {
    let original = ps.to_vec();
    if budget == 0 || !epsilon.is_finite() || epsilon <= 0. {
        return original;
    }
    // Use existing points only. Accept a candidate only after full boundary
    // validation and strict improvement of the residual topology score.
    // Reserve bounded work for a second pass. Subdivision can expose
    // additional chain endpoints after the first candidate is validated.
    let first = match super::super::repair::subdivide_edges(ps, budget / 2) {
        Ok(candidate) => best_residual(original, candidate, epsilon),
        Err(_) => return original,
    };
    if super::super::csg::validate_closed_edges(&first, epsilon) {
        return first;
    }
    match super::super::repair::subdivide_edges(&first, budget - budget / 2) {
        Ok(candidate) => best_residual(first, candidate, epsilon),
        Err(_) => first,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::super::polygon::Surface;
    fn poly(vertices: Vec<[f64;3]>) -> Polygon {
        Polygon { vertices, surface: Surface { brush_ref: 1, polygon_index: 0,
            material_ref: -1, flags: 0, base: [0.;3], normal: [0.,0.,1.],
            texture_u: [1.,0.,0.], texture_v: [0.,1.,0.] } }
    }
    #[test]
    fn exact_chain_preserves_attributes_and_existing_vertices() {
        let a=[0.,0.,0.]; let b=[2.,0.,0.]; let m=[1.,0.,0.];
        let input=vec![poly(vec![a,b,[0.,2.,0.]]),
                       poly(vec![b,m,a,[0.,-2.,0.]])];
        let out=conform_straight_chains(&input,1e-8,10000);
        assert_eq!(out[0].vertices,vec![a,m,b,[0.,2.,0.]]);
        assert_eq!(out[0].surface,input[0].surface);
        assert_eq!(out[1],input[1]);
        assert_eq!(conform_straight_chains(&out,1e-8,10000),out);
        assert_eq!(conform_straight_chains(&input,1e-8,0),input);
    }
}
