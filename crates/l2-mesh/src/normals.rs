//! Recover missing and unreliable directions in glTF space. Never weld vertices across seams.
fn square(v: [f64; 3]) -> f64 {
    v.iter().map(|x| x * x).sum()
}

pub fn fill(
    normals: &mut [u8],
    stream: &[u8],
    indices: &[u8],
    zero: &[usize],
    short: &[usize],
) -> Vec<usize> {
    if zero.is_empty() && short.is_empty() {
        return Vec::new();
    }
    let mut missing = [zero, short].concat();
    missing.sort_unstable();
    let mut sums = vec![[0.; 3]; missing.len()];
    let mut largest = sums.clone();
    let triangles = || triangles(stream, indices);
    for (ids, face) in triangles() {
        for id in ids {
            if let Ok(i) = missing.binary_search(&id) {
                for (sum, value) in sums[i].iter_mut().zip(face) {
                    *sum += value;
                }
                if square(face) > square(largest[i]) {
                    largest[i] = face;
                }
            }
        }
    }
    // For a short but nonzero source vector, require an area-weighted
    // direction in the same hemisphere as every incident nondegenerate face.
    // Otherwise preserve the normalized source instead of choosing a side.
    let mut conflict = vec![false; missing.len()];
    if !short.is_empty() {
        for (ids, face) in triangles() {
            if square(face) == 0. {
                continue;
            }
            for id in ids {
                if let Ok(i) = missing.binary_search(&id) {
                    let dot = face.iter().zip(sums[i]).map(|(x, y)| x * y).sum::<f64>();
                    if dot <= 0. {
                        conflict[i] = true;
                    }
                }
            }
        }
    }
    let mut generated = Vec::new();
    for (i, &id) in missing.iter().enumerate() {
        let mut v = sums[i];
        // Opposite faces can cancel. Break ties by original triangle order.
        let cancelled = square(v) <= square(largest[i]) * 1e-20;
        if (conflict[i] || cancelled) && short.binary_search(&id).is_ok() {
            continue;
        }
        if cancelled {
            v = largest[i];
        }
        let length = square(v).sqrt();
        if length == 0. {
            continue;
        }
        for (k, x) in v.into_iter().enumerate() {
            let at = 12 * id + 4 * k;
            normals[at..at + 4].copy_from_slice(&((x / length) as f32).to_le_bytes());
        }
        generated.push(id);
    }
    generated
}

#[test]
fn collinear_source_points_stay_degenerate_before_rounding_to_metres() {
    let mut stream = [0; 72];
    for (i, x) in [0f32, 1., 7.].into_iter().enumerate() {
        let at = i * 24;
        stream[at..at + 4].copy_from_slice(&x.to_le_bytes());
        stream[at + 4..at + 8].copy_from_slice(&(3. * x).to_le_bytes());
    }
    let mut normals = [0; 36];
    let generated = fill(&mut normals, &stream, &[0, 0, 1, 0, 2, 0], &[1], &[]);
    assert!(generated.is_empty());
    assert_eq!(normals, [0; 36]);
}

#[test]
fn short_directions_require_consistent_faces() {
    let mut stream = [0; 96];
    for (i, [x, y]) in [[0f32, 0.], [1., 0.], [0., 1.], [0., -2.]]
        .into_iter()
        .enumerate()
    {
        stream[24 * i..24 * i + 4].copy_from_slice(&x.to_le_bytes());
        stream[24 * i + 4..24 * i + 8].copy_from_slice(&y.to_le_bytes());
    }
    let original = [7u8; 48];
    let mut normals = original;
    let triangle = [0, 0, 1, 0, 2, 0];
    assert_eq!(fill(&mut normals, &stream, &triangle, &[], &[0]), [0]);
    assert_eq!(&normals[4..8], &(-1f32).to_le_bytes());
    assert_eq!(&normals[12..], &original[12..]);
    // Opposite duplicate, larger opposing face, or no area.
    for ids in [
        vec![0, 1, 2, 0, 2, 1],
        vec![0, 1, 2, 0, 1, 3],
        vec![0, 1, 1],
    ] {
        let indices = ids
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        normals = original;
        assert!(fill(&mut normals, &stream, &indices, &[], &[0]).is_empty());
        assert_eq!(normals, original);
    }
    let both = [triangle, [0, 0, 2, 0, 1, 0]].concat();
    assert_eq!(fill(&mut normals, &stream, &both, &[1], &[0]), [1]);
    assert_eq!(&normals[..12], &original[..12]);
}

pub(crate) fn triangles<'a>(
    stream: &'a [u8],
    indices: &'a [u8],
) -> impl Iterator<Item = ([usize; 3], [f64; 3])> + 'a {
    // Use source centimetres before rounding to metres to keep collinear points collinear.
    let point = move |id: usize| -> [f64; 3] {
        [0, 2, 1].map(|k| {
            let at = id * 24 + k * 4;
            f32::from_le_bytes(stream[at..at + 4].try_into().unwrap()) as f64
        })
    };
    indices.chunks_exact(6).map(move |tri| {
        let ids: [usize; 3] =
            std::array::from_fn(|k| u16::from_le_bytes([tri[2 * k], tri[2 * k + 1]]) as usize);
        let [a, b, c] = ids.map(point);
        let face: [f64; 3] = std::array::from_fn(|k| {
            let j = (k + 1) % 3;
            let l = (k + 2) % 3;
            (b[j] - a[j]) * (c[l] - a[l]) - (b[l] - a[l]) * (c[j] - a[j])
        });
        (ids, face)
    })
}
