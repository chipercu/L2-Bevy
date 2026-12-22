//! Local placement audit. One L2H1 frame, then numeric actor rows on stdin.
//! No paths from the client or the editor are interpreted by this tool.
use crate::terrain::{
    format::Heightfield,
    reference::{self, CHUNK_CELLS, REFERENCE_ORIGIN},
};
use std::io::{self, Error, Read, Write};

fn invalid() -> Error {
    Error::other("Invalid placement input")
}

// Ry(-yaw) * Rz(pitch) * Rx(roll), in Bevy XYZW order. Compute the
// quaternion directly so the standalone compiler needs no engine linkage.
fn orientation(angles: [i32; 3]) -> [f32; 4] {
    let [(p, cp), (y, cy), (r, cr)] =
        angles.map(|n| (f64::from(n as i16) * std::f64::consts::PI / 65536.).sin_cos());
    [
        cy * cp * r - y * p * cr,
        cy * p * r - y * cp * cr,
        cy * p * cr + y * cp * r,
        cy * cp * cr + y * p * r,
    ]
    .map(|v| v as f32)
}

fn cell(h: &Heightfield, local: [f64; 3]) -> Option<[usize; 2]> {
    let (gx, gy) = reference::grid_at_with(
        h,
        REFERENCE_ORIGIN,
        local[0],
        local[2],
        reference::GeometryOptions::STARTUP,
    )?;
    // A point on the final vertex belongs to the last cell, exactly as in height_at.
    Some([
        (gx.floor() as usize).min(h.quads_x() - 1) / CHUNK_CELLS,
        (gy.floor() as usize).min(h.quads_y() - 1) / CHUNK_CELLS,
    ])
}

fn row(h: &Heightfield, line: &str, output: &mut impl Write) -> io::Result<()> {
    let mut fields = line.split_ascii_whitespace();
    let id = fields
        .next()
        .ok_or_else(invalid)?
        .parse::<u32>()
        .map_err(|_| invalid())?;
    if id == 0 {
        return Err(invalid());
    }
    let mut number = || {
        fields
            .next()
            .ok_or_else(invalid)?
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(invalid)
    };
    let source = [number()?, number()?, number()?];
    let mut angle = [0; 3];
    for v in &mut angle {
        let n = number()?;
        *v = n as i32;
        if n != f64::from(*v) {
            return Err(invalid());
        }
    }
    let uniform = number()? as f32;
    let [x, y, z] = [number()? as f32, number()? as f32, number()? as f32];
    let pivot = [number()?, number()?, number()?];
    if fields.next().is_some() {
        return Err(invalid());
    }
    match transform(
        h,
        TransformInput {
            source,
            angle,
            uniform,
            axes: [x, y, z],
            pivot,
        },
    )? {
        Err(reason) => writeln!(output, r#"{{"ref":{id},"reason":"{reason}"}}"#),
        Ok(Pose {
            chunk: [cx, cy],
            origin,
            position,
            rotation,
            scale,
        }) => writeln!(
            output,
            r#"{{"ref":{id},"chunk":[{cx},{cy}],"origin":{origin:?},"position":{position:?},"rotation":{rotation:?},"scale":{scale:?}}}"#
        ),
    }
}

#[cfg(all(feature = "editor", windows))]
pub mod report;

struct TransformInput {
    source: [f64; 3],
    angle: [i32; 3],
    uniform: f32,
    axes: [f32; 3],
    pivot: [f64; 3],
}
struct Pose {
    chunk: [usize; 2],
    origin: [f64; 3],
    position: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
}
fn transform(h: &Heightfield, input: TransformInput) -> io::Result<Result<Pose, &'static str>> {
    let TransformInput {
        source,
        angle,
        uniform,
        axes: [x, y, z],
        pivot,
    } = input;
    let scale = [x * uniform, z * uniform, y * uniform];
    let error = if pivot != [0.; 3] {
        Some("pivot")
    } else if !scale.iter().product::<f32>().is_normal() {
        Some("scale")
    } else {
        None
    };
    if let Some(reason) = error {
        return Ok(Err(reason));
    }
    let local = reference::ue_to_local(source, REFERENCE_ORIGIN);
    let Some([cx, cy]) = cell(h, local) else {
        return Ok(Err("outside"));
    };
    let mut origin = reference::vertex_with(
        h,
        cx * CHUNK_CELLS,
        cy * CHUNK_CELLS,
        REFERENCE_ORIGIN,
        reference::GeometryOptions::STARTUP,
    );
    origin[1] = 0.;
    let position: [f32; 3] = std::array::from_fn(|i| (local[i] - origin[i]) as f32);
    if !position.iter().all(|v| v.is_finite()) {
        return Err(invalid());
    }
    let rotation = orientation(angle);
    Ok(Ok(Pose {
        chunk: [cx, cy],
        origin,
        position,
        rotation,
        scale,
    }))
}

fn compile(mut input: impl Read, mut output: impl Write) -> io::Result<()> {
    let mut length = [0; 4];
    input.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length) as usize;
    if !(40..=crate::terrain::format::MAX_FILE_BYTES).contains(&length) {
        return Err(invalid());
    }
    let mut bytes = vec![0; length];
    input.read_exact(&mut bytes)?;
    let h = Heightfield::decode(&bytes).map_err(Error::other)?;
    if h.header().scale[..2].contains(&0.) {
        return Err(invalid());
    }
    const MAX: usize = 16 * 1024 * 1024;
    let mut text = String::new();
    input.take((MAX + 1) as u64).read_to_string(&mut text)?;
    if text.len() > MAX {
        return Err(invalid());
    }
    for (i, line) in text.lines().enumerate() {
        if i >= 50_000 {
            return Err(invalid());
        }
        row(&h, line, &mut output)?;
    }
    output.flush()
}

pub fn export() -> io::Result<()> {
    compile(io::stdin().lock(), io::BufWriter::new(io::stdout().lock()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn field() -> Vec<u8> {
        let mut bytes = vec![0; 40 + 2 * 129 * 129];
        bytes[0..4].copy_from_slice(b"L2H1");
        bytes[4..6].copy_from_slice(&2u16.to_le_bytes());
        bytes[6..8].copy_from_slice(&129u16.to_le_bytes());
        bytes[8..10].copy_from_slice(&129u16.to_le_bytes());
        for (i, x) in [-81920.0f32, 147456., 0., 100., 100., 1.]
            .into_iter()
            .enumerate()
        {
            bytes[12 + i * 4..16 + i * 4].copy_from_slice(&x.to_le_bytes());
        }
        bytes
    }
    #[test]
    fn startup_grid_ignores_diagnostic_yaw_and_keeps_outer_boundary() {
        let mut data = field();
        let h = Heightfield::decode(&data).unwrap();
        assert_eq!(cell(&h, [-0.51, 0., 0.]), Some([0, 1]));
        assert_eq!(cell(&h, [-0.5, 0., 0.]), Some([1, 1]));
        assert_eq!(cell(&h, [63.5, 0., 0.]), Some([1, 1]));
        assert_eq!(cell(&h, [63.51, 0., 0.]), None);
        data[36..40].copy_from_slice(&16384i32.to_le_bytes());
        let rotated = Heightfield::decode(&data).unwrap();
        assert_eq!(cell(&rotated, [10., 0., 30.]), Some([1, 1]));
        assert_eq!(cell(&rotated, [0., 0., -65.]), None);
    }
    #[test]
    fn placement_records_reject_missing_or_unusable_fields() {
        let h = Heightfield::decode(&field()).unwrap();
        let mut out = Vec::new();
        for (tail, reason) in [("0 1 1 1 0 0 0", "scale"), ("1 1 1 1 0 2 0", "pivot")] {
            out.clear();
            row(&h, &format!("7 -81920 147456 0 0 0 0 {tail}"), &mut out).unwrap();
            assert!(std::str::from_utf8(&out).unwrap().contains(reason));
        }
        assert!(row(&h, "7 10", &mut out).is_err());
        assert!(row(&h, "7 -81920 147456 0 0.5 0 0 1 1 1 1 0 0 0", &mut out).is_err());
        assert!(compile(&[255; 4][..], &mut out).is_err());
        assert!(compile(&[40, 0, 0, 0][..], &mut out).is_err());
    }
    #[test]
    fn positive_pitch_lifts_forward_and_signed_turns_wrap() {
        let q = orientation([16384, 0, 0]);
        assert!((2. * q[2] * q[3] - 1.).abs() < 1e-6);
        assert_eq!(
            orientation([13, -32768, -65552]),
            orientation([13, 32768, -16])
        );
    }
}
