//! Bounded editor graph evaluator. Inputs are topologically ordered. All file
//! access and KTX2 packaging stay with the local asset service.
use std::io::{self, Read, Write};
type Pixel = [f32; 4];
struct Op<'a> {
    code: u8,
    ramp: Option<&'a [u8]>,
    ports: [usize; 3],
    faces: [u8; 6],
    v: [f32; 5],
    a: Pixel,
    b: Pixel,
    tex: Option<(usize, usize, &'a [u8], f32, f32)>,
}
fn cut<'a>(data: &mut &'a [u8], n: usize) -> Result<&'a [u8], &'static str> {
    let (head, tail) = data.split_at_checked(n).ok_or("short material input")?;
    *data = tail;
    Ok(head)
}
fn word(p: &[u8]) -> usize {
    u32::from_le_bytes(p[..4].try_into().unwrap()) as usize
}
fn pixel(p: &[u8]) -> Pixel {
    std::array::from_fn(|i| f32::from(p[i]) / 255.)
}
fn sample(op: &Op<'_>, u: f32, v: f32) -> Pixel {
    let (w, h, image, x, y) = op.tex.unwrap();
    let [r, s, t, q, _] = op.v;
    let wrap = |p: f32, n: usize| ((p.rem_euclid(1.) * n as f32) as usize).min(n - 1);
    let ix = wrap(r * (u - 0.5) + s * (v - 0.5) + 0.5 + x, w);
    let iy = wrap(t * (u - 0.5) + q * (v - 0.5) + 0.5 + y, h);
    pixel(&image[(ix + w * iy) * 4..])
}

// Match the longitude and latitude used by bsp_split.wgsl.
fn cube_uv(x: f32, y: f32, z: f32) -> (usize, f32, f32) {
    let (a, b, c) = (x.abs(), y.abs(), z.abs());
    let (face, u, v, major) = if a >= b && a >= c {
        if x > 0. {
            (0, -z, -y, a)
        } else {
            (1, z, -y, a)
        }
    } else if b >= c {
        if y > 0. { (2, x, z, b) } else { (3, x, -z, b) }
    } else if z > 0. {
        (4, x, -y, c)
    } else {
        (5, -x, -y, c)
    };
    let project = |t: f32| (0.5 + 0.5 * t / major).clamp(0., 1. - f32::EPSILON);
    (face, project(u), project(v))
}

#[test]
fn cube_centers_and_edges() {
    for (i, [x, y, z]) in [
        [1., 0., 0.],
        [-1., 0., 0.],
        [0., 1., 0.],
        [0., -1., 0.],
        [0., 0., 1.],
        [0., 0., -1.],
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(cube_uv(x, y, z), (i, 0.5, 0.5));
    }
    assert!(cube_uv(1., -1., 0.).2 < 1.);
}
// Editor approximation, not a simulation of the native spark engine.
// The periodic field is sampled offline and uses the source RGBA palette.
fn fire(op: &Op<'_>, u: f32, v: f32) -> Pixel {
    let [phase, heat, area, frequency, offset] = op.v;
    let tau = std::f32::consts::TAU;
    let time = tau * (phase + offset);
    let x = u * tau;
    let y = v * tau;
    let rise = y + time * (1. + (frequency * 4.).round());
    let turbulence = (x * 3. + (rise + x).sin()).sin()
        + (x * 5. - rise * 2. + time).sin() * 0.5
        + (x * 9. + rise * 3.).cos() * 0.25;
    let field = (0.5 + 0.3 * turbulence + 0.18 * (y + time).sin()) * heat + area - 0.25;
    let i = (field.clamp(0., 1.) * 255.).round() as usize;
    pixel(&op.ramp.unwrap()[4 * i..])
}

fn render(mut data: &[u8]) -> Result<Vec<u8>, &'static str> {
    let header = cut(&mut data, 12)?;
    let side = word(&header[4..]);
    let count = word(&header[8..]);
    if &header[..4] != b"MAT1"
        || !matches!(side, 128 | 256 | 512 | 1024)
        || !(2..=48).contains(&count)
    {
        return Err("material limits");
    }
    let mut ops: Vec<Op> = Vec::with_capacity(count);
    for index in 0..count {
        let row = cut(&mut data, 32)?;
        let code = row[0];
        let ports = std::array::from_fn(|i| usize::from(row[i + 1]));
        let mut v: [f32; 5] =
            std::array::from_fn(|i| f32::from_bits(word(&row[4 + i * 4..]) as u32));
        if !v.iter().all(|x| x.is_finite() && x.abs() <= 360.)
            || (code == 7) != (index + 1 == count)
        {
            return Err("invalid parameter");
        }
        let required = match code {
            0..=2 | 10 | 11 => 0,
            3..=5 | 8 | 9 => 2,
            6 | 7 => 1,
            _ => return Err("invalid operation"),
        };
        if ports
            .iter()
            .enumerate()
            .any(|(i, p)| *p >= index && (i < required || *p != 255))
        {
            return Err("invalid link");
        }
        if code == 6 && (!(0.0..=3.0).contains(&v[0]) || v[0].fract() != 0.) {
            return Err("invalid channel");
        }
        if code == 9 {
            let [rgb, alpha, gain, invert, _] = v;
            if !(0.0..=7.).contains(&rgb)
                || rgb.fract() != 0.
                || !(0.0..=4.).contains(&alpha)
                || alpha.fract() != 0.
                || !(0.0..=4.).contains(&gain)
                || !matches!(invert, 0. | 1.)
                || ((rgb >= 5. || alpha == 0.) && ports[2] == 255)
            {
                return Err("invalid combiner");
            }
        }
        let tex = if code == 1 {
            let size = cut(&mut data, 8)?;
            let (w, h) = (word(size), word(&size[4..]));
            if !(1..=2048).contains(&w) || !(1..=2048).contains(&h) {
                return Err("texture size");
            }
            let (s, c) = v[4].to_radians().sin_cos();
            let [u, wv, x, y, _] = v;
            v = [u * c, -wv * s, u * s, wv * c, 0.];
            Some((w, h, cut(&mut data, 4 * w * h)?, x, y))
        } else {
            None
        };
        let faces: [u8; 6] = row[24..30].try_into().unwrap();
        if code == 10
            && faces
                .iter()
                .any(|&i| ops.get(i as usize).is_none_or(|source| source.code != 1))
        {
            return Err("invalid cube face");
        }
        let ramp = if code == 11 {
            if !v.iter().all(|n| (0.0..=1.).contains(n)) {
                return Err("fire parameter");
            }
            Some(cut(&mut data, 1024)?)
        } else {
            None
        };
        ops.push(Op {
            ramp,
            faces,
            code,
            ports,
            v,
            a: pixel(&row[24..]),
            b: pixel(&row[28..]),
            tex,
        });
    }
    if !data.is_empty() {
        return Err("trailing material bytes");
    }
    let mut rgba = Vec::with_capacity(4 * side * side);
    let mut values = [[0.; 4]; 48];
    for y in 0..side {
        for x in 0..side {
            let (u, v) = (
                (x as f32 + 0.5) / side as f32,
                (y as f32 + 0.5) / side as f32,
            );
            for (i, op) in ops.iter().enumerate() {
                let [a, b, m] = op.ports;
                let k = op.v[0];
                let out = match op.code {
                    0 => op.a,
                    1 => sample(op, u, v),
                    11 => fire(op, u, v),
                    10 => {
                        let (sin, cos) = ((u - 0.5) * std::f32::consts::TAU).sin_cos();
                        let (y, r) = ((0.5 - v) * std::f32::consts::PI).sin_cos();
                        let (face, s, t) = cube_uv(sin * r, y, cos * r);
                        sample(&ops[op.faces[face] as usize], s, t)
                    }
                    2 => {
                        if ((u * k).floor() as i32 + (v * k).floor() as i32) % 2 == 0 {
                            op.a
                        } else {
                            op.b
                        }
                    }
                    3 | 4 | 8 => std::array::from_fn(|c| {
                        let (l, r) = (values[a][c], values[b][c]);
                        if c == 3 {
                            l * r
                        } else if op.code == 3 {
                            l * r * k
                        } else if op.code == 8 {
                            (l - r) * k
                        } else {
                            (l + r) * k
                        }
                    }),
                    5 => {
                        let f = if m == 255 { k } else { values[m][0] };
                        std::array::from_fn(|c| values[a][c] * (1. - f) + values[b][c] * f)
                    }
                    6 => [values[a][k as usize]; 4],
                    7 => {
                        let mut p = values[a];
                        if b != 255 {
                            p[3] = values[b][0];
                        }
                        p
                    }
                    9 => {
                        let [rgb, alpha, gain, invert, _] = op.v;
                        let (left, right) = (values[a], values[b]);
                        let mask = if m == 255 { [1.; 4] } else { values[m] };
                        let f = if invert == 1. { 1. - mask[3] } else { mask[3] };
                        std::array::from_fn(|c| {
                            let (l, r) = (left[c], right[c]);
                            if c == 3 {
                                return match alpha as u8 {
                                    0 => f,
                                    1 => l * r,
                                    2 => l + r,
                                    3 => l,
                                    _ => r,
                                };
                            }
                            let value = match rgb as u8 {
                                0 => l,
                                1 => r,
                                2 => l * r,
                                3 => l + r,
                                4 => l - r,
                                5 => l * (1. - f) + r * f,
                                6 => l + r * f,
                                _ => mask[c],
                            };
                            value * gain
                        })
                    }
                    _ => unreachable!(),
                };
                values[i] = out.map(|n| n.clamp(0., 1.));
            }
            rgba.extend(values[count - 1].map(|n| (255. * n).round() as u8));
        }
    }
    Ok(rgba)
}
pub fn export() -> io::Result<()> {
    let mut data = Vec::new();
    io::stdin()
        .take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut data)?;
    if data.len() > 64 * 1024 * 1024 {
        return Err(io::Error::other("material size"));
    }
    io::stdout()
        .lock()
        .write_all(&render(&data).map_err(io::Error::other)?)
}
#[test]
fn fire_preserves_palette_and_wraps() {
    let mut data = b"MAT1".to_vec();
    data.extend(128u32.to_le_bytes());
    data.extend(2u32.to_le_bytes());
    let mut row = [0u8; 32];
    row[..4].copy_from_slice(&[11, 255, 255, 255]);
    row[4..24].copy_from_slice(
        [0f32, 1., 0.25, 0.5, 0.]
            .map(f32::to_le_bytes)
            .as_flattened(),
    );
    data.extend(row);
    for i in 0..=255u8 {
        data.extend([i, 45, 56, 128]);
    }
    row[..4].copy_from_slice(&[7, 0, 255, 255]);
    data.extend(row);
    let initial = render(&data).unwrap();
    assert!(initial.chunks_exact(4).all(|p| p[1..] == [45, 56, 128]));
    data[16..20].copy_from_slice(&0.25f32.to_le_bytes());
    assert_ne!(render(&data).unwrap(), initial);
    data[16..20].copy_from_slice(&1f32.to_le_bytes());
    assert!(
        render(&data)
            .unwrap()
            .iter()
            .zip(initial)
            .all(|(a, b)| a.abs_diff(b) <= 1)
    );
    data[16..20].copy_from_slice(&2f32.to_le_bytes());
    assert!(render(&data).is_err());
    assert!(render(&data[..512]).is_err());
}

#[test]
fn independent_combiner_channels() {
    let mut buf = b"MAT1".to_vec();
    buf.extend(128u32.to_le_bytes());
    buf.extend(5u32.to_le_bytes());
    for rgba in [[255, 0, 0, 64], [0, 0, 255, 128], [0, 255, 0, 51]] {
        let mut row = [0u8; 32];
        row[1..4].fill(255);
        row[24..28].copy_from_slice(&rgba);
        buf.extend(row);
    }
    let offset = buf.len();
    let mut row = [0u8; 32];
    row[..4].copy_from_slice(&[9, 0, 1, 2]);
    row[4..20].copy_from_slice([5f32, 1., 1., 1.].map(f32::to_le_bytes).as_flattened());
    buf.extend(row);
    let mut end = [0u8; 32];
    end[..4].copy_from_slice(&[7, 3, 255, 255]);
    buf.extend(end);
    assert_eq!(&render(&buf).unwrap()[..4], &[51, 0, 204, 32]);
    buf[offset + 3] = 255;
    assert!(render(&buf).is_err());
}
#[test]
fn material_order_and_alpha() {
    let mut buf = b"MAT1".to_vec();
    buf.extend(128u32.to_le_bytes());
    buf.extend(3u32.to_le_bytes());
    for (code, src) in [(0, 255), (6, 0), (7, 0)] {
        let mut row = [0u8; 32];
        row[..4].copy_from_slice(&[code, src, if code == 7 { 1 } else { 255 }, 255]);
        row[24..28].copy_from_slice(&[64, 32, 16, 255]);
        buf.extend(row);
    }
    assert_eq!(&render(&buf).unwrap()[..4], &[64, 32, 16, 64]);
    buf[45] = 1;
    assert!(render(&buf).is_err());
    assert!(render(&buf[..40]).is_err());
}
