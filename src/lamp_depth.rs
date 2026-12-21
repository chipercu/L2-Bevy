//! Static point-light visibility. Same rasterizer for the offline publisher and live editor.
//! Six 64x64 perspective faces per layer in +X,-X,+Y,-Y,+Z,-Z order.
pub const SIDE: usize = 64;
pub const WIDTH: usize = 3 * SIDE;
pub const HEIGHT: usize = 2 * SIDE;
pub const STRIDE: usize = WIDTH * HEIGHT * 2;
pub const LIMIT: usize = 128;
pub type Point = [f32; 3];
pub type Triangle = [Point; 3];

pub fn cells(scene: &[u8]) -> Option<&[u8]> {
    let Some(rest) = scene.strip_prefix(b"L2BSP001") else {
        return Some(scene);
    };
    let n = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
    let rest = rest.get(4usize.checked_add(n)?..)?;
    let size = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
    rest[4..].get(..size)
}

pub fn blockers(scene: &[u8]) -> Option<Vec<Triangle>> {
    let b = cells(scene)?;
    let modern = b.starts_with(b"BSPED277") || b.starts_with(b"BSPED254");
    if !modern && !b.starts_with(b"BSPED228") && !b.starts_with(b"BSPED252") {
        return None;
    }
    let n = u32::from_le_bytes(b.get(8..12)?.try_into().ok()?) as usize;
    if n > 100000 {
        return None;
    }
    let mut points = Vec::with_capacity(n);
    for row in b.get(12..12 + 24 * n)?.chunks_exact(24) {
        let p: Point = std::array::from_fn(|i| {
            f64::from_le_bytes(row[8 * i..8 * i + 8].try_into().unwrap()) as f32
        });
        if !p.iter().all(|v| v.is_finite() && v.abs() <= 100000.) {
            return None;
        }
        points.push(p);
    }
    let mut rows = &b[12 + 24 * n..];
    let mut excluded = std::collections::BTreeSet::new();
    if !b.starts_with(b"BSPED228") {
        let count = u32::from_le_bytes(rows.get(..4)?.try_into().ok()?) as usize;
        if count > 256 {
            return None;
        }
        let stride = if modern { 160 } else { 48 };
        for fx in rows.get(4..4 + stride * count)?.chunks_exact(stride) {
            let mode = u32::from_le_bytes(fx[4..8].try_into().ok()?);
            // Water, sheets and graphs with alpha must not fill windows or doors.
            if mode != 5 || !modern || f32::from_le_bytes(fx[152..156].try_into().ok()?) != 0. {
                excluded.insert(u32::from_le_bytes(fx[..4].try_into().ok()?));
            }
        }
        rows = &rows[4 + stride * count..];
    }
    if rows.len() % 56 != 0 || rows.len() > 56 * 100000 {
        return None;
    }
    let mut triangles = Vec::new();
    for record in rows.chunks_exact(56) {
        let word = |i: usize| u32::from_le_bytes(record[i..i + 4].try_into().unwrap());
        let draw = word(12);
        if !matches!(draw, 1 | 4 | 0x10000000..=0x1fffffff)
            || excluded.contains(&if draw == 4 { word(4) } else { draw })
        {
            continue;
        }
        let p = |i| points.get(word(i) as usize).copied();
        triangles.push([p(16)?, p(20)?, p(24)?]);
    }
    Some(triangles)
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn raster(dst: &mut [u8], face: usize, tri: Triangle) {
    // Clip in homogeneous face coordinates before dividing, including triangles
    // crossing the lamp plane. The inequalities also reject the opposite face.
    let mut poly = [[0.; 3]; 10];
    poly[..3].copy_from_slice(&tri);
    let mut n = 3;
    for plane in [
        [1., 0., 1.],
        [-1., 0., 1.],
        [0., 1., 1.],
        [0., -1., 1.],
        [0., 0., 1.],
    ] {
        let near = if plane[2] == 1. && plane[0] == 0. && plane[1] == 0. {
            0.01
        } else {
            0.
        };
        let input = poly;
        let mut prev = input[n - 1];
        let mut a = dot(prev, plane) - near;
        let count = n;
        n = 0;
        for &p in &input[..count] {
            let b = dot(p, plane) - near;
            if (a < 0.) != (b < 0.) {
                let t = a / (a - b);
                poly[n] = std::array::from_fn(|i| prev[i] + t * (p[i] - prev[i]));
                n += 1;
            }
            if b >= 0. {
                poly[n] = p;
                n += 1;
            }
            a = b;
            prev = p;
        }
        if n < 3 {
            return;
        }
    }
    let normal = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
    let distance = dot(normal, tri[0]);
    if distance.abs() < 1e-9 {
        return;
    }
    let scale = SIDE as f32 / 2.;
    let mut lo = SIDE as f32;
    let mut hi = 0f32;
    for p in &mut poly[..n] {
        p[0] = scale * (1. + p[0] / p[2]);
        p[1] = scale * (1. + p[1] / p[2]);
        lo = lo.min(p[1]);
        hi = hi.max(p[1]);
    }
    let offset = (face / 3 * SIDE * WIDTH + face % 3 * SIDE) * 2;
    // A clipped triangle is convex. Intersect each scanline with its two edges.
    for y in (lo.floor() as usize)..(hi.ceil() as usize).min(SIDE) {
        let v = y as f32 + 0.5;
        let mut left = SIDE as f32;
        let mut right = 0f32;
        let mut a = poly[n - 1];
        for &b in &poly[..n] {
            if (a[1] > v) != (b[1] > v) {
                let x = a[0] + (v - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
                left = left.min(x);
                right = right.max(x);
            }
            a = b;
        }
        for x in ((left - 0.5001).ceil() as usize)..((right + 0.5001).floor() as usize).min(SIDE) {
            let ray = [(x as f32 + 0.5) / scale - 1., v / scale - 1., 1.];
            let depth = distance / dot(normal, ray);
            if !(0.01..=24.).contains(&depth) {
                continue;
            }
            let i = offset + 2 * (y * WIDTH + x);
            let mm = (depth * 1000.).round() as u16;
            if mm < u16::from_le_bytes([dst[i], dst[i + 1]]) {
                dst[i..i + 2].copy_from_slice(&mm.to_le_bytes());
            }
        }
    }
}

pub fn bake(dst: &mut [u8], walls: &[Triangle], eye: Point, radius: f32) {
    dst.fill(255);
    for triangle in walls {
        let v = triangle.map(|p| sub(p, eye));
        if (0..3).any(|i| v.iter().all(|p| p[i] > radius) || v.iter().all(|p| p[i] < -radius)) {
            continue;
        }
        for axis in 0..3 {
            for side in 0..2 {
                let sign = if side == 0 { 1. } else { -1. };
                if v.iter().all(|p| sign * p[axis] < 0.01) {
                    continue;
                }
                let tri = v.map(|p| [p[(axis + 1) % 3], p[(axis + 2) % 3], sign * p[axis]]);
                raster(dst, axis * 2 + side, tri);
            }
        }
    }
}

// Match by world position, independent of Bevy's cluster ordering. The first
// layer is a sparse table. A zero entry is an unshadowed light.
pub fn lookup(atlas: &mut [u8], positions: &[Point]) -> bool {
    atlas[..STRIDE].fill(0);
    for (i, p) in positions.iter().enumerate() {
        let [x, y, z] = p.map(|v| if v == 0. { 0 } else { v.to_bits() });
        let mut h = x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663) ^ z.wrapping_mul(83492791);
        h ^= h >> 16;
        h = h.wrapping_mul(0x7feb352d);
        h ^= h >> 15;
        let tag = (h >> 16) as u8;
        let mut found = false;
        for j in 0..8 {
            let slot = (h.wrapping_add(j) & 16383) as usize;
            let k = 2 * (slot % 128 + slot / 128 * WIDTH);
            if atlas[k] == 0 {
                atlas[k] = i as u8 + 1;
                atlas[k + 1] = tag;
                found = true;
                break;
            }
            if atlas[k + 1] == tag {
                let other = atlas[k] as usize - 1;
                if p != &positions[other] {
                    return false;
                }
                found = true;
                break;
            }
        }
        if !found {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wall(a: f32, b: f32, z: f32) -> [Triangle; 2] {
        let v = [[a, -4., z], [b, -4., z], [b, 4., z], [a, 4., z]];
        [[v[0], v[1], v[2]], [v[2], v[3], v[0]]]
    }
    fn sample(depth: &[u8], face: usize, x: usize, y: usize) -> u16 {
        let k = 2 * ((face / 3 * SIDE + y) * WIDTH + face % 3 * SIDE + x);
        u16::from_le_bytes([depth[k], depth[k + 1]])
    }
    #[test]
    fn doorway_blocks_both_sides_only_and_moves_with_lamp() {
        let walls = [wall(-5., -0.5, 2.), wall(0.5, 5., 2.)].concat();
        let mut d = vec![0; STRIDE];
        bake(&mut d, &walls, [0.; 3], 24.);
        assert_eq!(sample(&d, 4, 32, 32), 65535);
        for x in [0, 16, 48, 63] {
            assert_eq!(sample(&d, 4, x, 32), 2000)
        }
        assert_eq!(sample(&d, 5, 48, 32), 65535);
        bake(&mut d, &walls, [1., 0., 0.], 24.);
        assert_eq!(sample(&d, 4, 32, 32), 2000);
        assert_eq!(sample(&d, 4, 16, 32), 65535);
        bake(&mut d, &wall(-5., 5., 2.), [0.; 3], 24.);
        assert_eq!(sample(&d, 4, 32, 32), 2000);
    }
    #[test]
    fn nearest_wall_wins_on_all_faces_and_cube_edges() {
        let mut d = vec![0; STRIDE];
        for axis in 0..3 {
            for side in 0..2 {
                let s = if side == 0 { 1. } else { -1. };
                let mut walls = [wall(-8., 8., s * 3.), wall(-8., 8., s)].concat();
                for p in walls.iter_mut().flatten() {
                    p.swap(axis, 2)
                }
                bake(&mut d, &walls, [0.; 3], 24.);
                for y in 0..SIDE {
                    for x in 0..SIDE {
                        assert_eq!(sample(&d, axis * 2 + side, x, y), 1000);
                    }
                }
            }
        }
    }
    #[test]
    fn no_water_portals_or_retired_geometry() {
        let mut scene = b"BSPED277".to_vec();
        scene.extend(3u32.to_le_bytes());
        scene.extend([0; 72]);
        scene.extend(0u32.to_le_bytes());
        for style in [0u32, 1, 3, 4, 5, 6, 7] {
            let mut row = [0u8; 56];
            row[12..16].copy_from_slice(&style.to_le_bytes());
            scene.extend(row);
        }
        assert_eq!(blockers(&scene).unwrap().len(), 2);
        scene.pop();
        assert!(blockers(&scene).is_none());
    }
}
