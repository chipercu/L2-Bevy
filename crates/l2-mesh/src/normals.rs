//! Fill only missing directions in glTF space. Never weld vertices across seams.
fn square(v: [f64; 3]) -> f64 {
    v.iter().map(|x| x * x).sum()
}

pub fn fill(normals: &mut [u8], stream: &[u8], indices: &[u8], missing: &[usize]) -> Vec<usize> {
    if missing.is_empty() {
        return Vec::new();
    }
    // Use source centimetres before rounding to metres to keep collinear points collinear.
    let point = |id: usize| -> [f64; 3] {
        [0, 2, 1].map(|k| {
            let at = id * 24 + k * 4;
            f32::from_le_bytes(stream[at..at + 4].try_into().unwrap()) as f64
        })
    };
    let mut sums = vec![[0.; 3]; missing.len()];
    let mut largest = sums.clone();
    for tri in indices.chunks_exact(6) {
        let ids: [usize; 3] =
            std::array::from_fn(|k| u16::from_le_bytes([tri[2 * k], tri[2 * k + 1]]) as usize);
        let [a, b, c] = ids.map(point);
        let face = std::array::from_fn(|k| {
            let j = (k + 1) % 3;
            let l = (k + 2) % 3;
            (b[j] - a[j]) * (c[l] - a[l]) - (b[l] - a[l]) * (c[j] - a[j])
        });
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
    let mut generated = Vec::new();
    for (i, &id) in missing.iter().enumerate() {
        let mut v = sums[i];
        // Opposite faces can cancel. Break ties by original triangle order.
        if square(v) <= square(largest[i]) * 1e-20 {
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
    let generated = fill(&mut normals, &stream, &[0, 0, 1, 0, 2, 0], &[1]);
    assert!(generated.is_empty());
    assert_eq!(normals, [0; 36]);
}
