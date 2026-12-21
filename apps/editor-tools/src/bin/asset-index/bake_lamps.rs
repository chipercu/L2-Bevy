//! Release lighting is baked against the same compiled cells as the client.
use l2_world::lamp_depth::{self, LIMIT, STRIDE};
use std::io::{self, Read, Write};

fn compile(input: &[u8]) -> Option<Vec<u8>> {
    let n = u32::from_le_bytes(input.get(4..8)?.try_into().ok()?) as usize;
    if !input.starts_with(b"L2E1") || n > 4096 {
        return None;
    }
    let (lights, scene) = input.split_at_checked(8 + n * 28)?;
    let walls = lamp_depth::blockers(scene)?;
    let mut out = lights.to_vec();
    out[..4].copy_from_slice(b"L2E2");
    for row in lights[8..].chunks_exact(28) {
        let f = |i: usize| f32::from_le_bytes(row[i..i + 4].try_into().unwrap());
        if row[22] != 1 || f(12) == 0. || f(16) == 0. {
            continue;
        }
        let eye = [f(0), f(4), f(8)];
        if !eye.iter().all(|v| v.is_finite()) || out.len() - lights.len() >= LIMIT * STRIDE {
            return None;
        }
        let start = out.len();
        out.resize(start + STRIDE, 255);
        lamp_depth::bake(&mut out[start..], &walls, eye, 24.);
    }
    Some(out)
}

pub fn export() -> io::Result<()> {
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(16 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 16 * 1024 * 1024 {
        return Err(io::Error::other("oversized BSP cells"));
    }
    let out = compile(&bytes).ok_or_else(|| io::Error::other("Invalid BSP lighting input"))?;
    io::stdout().lock().write_all(&out)
}
