//! M1.5 placement primitives; no assumptions about exported actor rotations.
use crate::terrain::reference::ue_to_local;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlacementCell(pub i32, pub i32);

/// Convert source coordinates using the same origin and axes as terrain.
pub fn local_position(source: [f64; 3], origin: [f64; 3]) -> Option<[f32; 3]> {
    let local = ue_to_local(source, origin).map(|v| v as f32);
    local.iter().all(|v| v.is_finite()).then_some(local)
}

/// Half-open XZ cells; negative coordinates use floor, not truncation.
pub fn placement_cell(local: [f32; 3], size_m: f32) -> Option<PlacementCell> {
    if !size_m.is_finite() || size_m <= 0.0 || !local.iter().all(|v| v.is_finite()) {
        return None;
    }
    let index = |v: f32| {
        let n = (f64::from(v) / f64::from(size_m)).floor();
        (n >= f64::from(i32::MIN) && n <= f64::from(i32::MAX)).then_some(n as i32)
    };
    Some(PlacementCell(index(local[0])?, index(local[2])?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terrain_axes_and_origin() {
        let origin = [-81920.0, 147456.0, 0.0];
        assert_eq!(
            local_position([-81820.0, 147656.0, 300.0], origin),
            Some([1.0, 3.0, 2.0])
        );
        assert_eq!(local_position([f64::NAN, 0.0, 0.0], origin), None);
    }
    #[test]
    fn half_open_cells_and_invalid_inputs() {
        assert_eq!(
            placement_cell([-0.1, 100.0, 64.0], 64.0),
            Some(PlacementCell(-1, 1))
        );
        assert_eq!(
            placement_cell([-64.0, 0.0, 63.9], 64.0),
            Some(PlacementCell(-1, 0))
        );
        assert_eq!(placement_cell([0.0; 3], 0.0), None);
        assert_eq!(placement_cell([f32::MAX, 0.0, 0.0], 1.0), None);
    }
}
