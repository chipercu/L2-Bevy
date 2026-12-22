//! Recover UV1 only when ordered triangle positions, section, and every
//! existing UV1 pair prove a unique correspondence in both directions.
use crate::geometry::Section;
use std::collections::HashMap;

fn word(b: &[u8]) -> usize {
    u32::from_le_bytes(b[..4].try_into().unwrap()) as usize
}

pub(crate) fn complete(
    tail: &[u8],
    base: usize,
    stream: &[u8],
    indices: &[u8],
    sections: &[Section],
    channels: usize,
    prefix: &[u8],
) -> Option<Vec<u8>> {
    let faces = indices.len() / 6;
    // Restrict the probe to observed two-byte compact counts and layouts.
    if !(64..8192).contains(&faces) || !matches!(channels, 2 | 3) {
        return None;
    }
    let size = 60 + 24 * channels;
    let count = [64 | (faces as u8 & 63), (faces >> 6) as u8];
    let mut headers = tail
        .windows(6)
        .enumerate()
        .filter(|(i, h)| h[4..] == count && word(h) == base + i + 6 + faces * size);
    let start = headers.next()?.0 + 6;
    if headers.next().is_some() {
        return None;
    }
    let records = tail.get(start..start + faces * size)?;
    let mut lookup: HashMap<(&[u8], usize), Vec<usize>> = HashMap::new();
    for (i, r) in records.chunks_exact(size).enumerate() {
        if word(&r[36..]) != channels {
            return None;
        }
        let bucket = lookup.entry((&r[..36], word(&r[size - 8..]))).or_default();
        if bucket.len() >= 8 {
            return None;
        }
        bucket.push(i);
    }
    let mut used = vec![false; faces];
    let mut pairs = vec![None; stream.len() / 24];
    for (slot, s) in sections.iter().enumerate() {
        for face in s.first / 3..s.first / 3 + s.faces {
            let tri = &indices[6 * face..];
            let ids = [0, 2, 4].map(|j| u16::from_le_bytes([tri[j], tri[j + 1]]) as usize);
            let mut xyz = [0; 36];
            for (dst, id) in xyz.chunks_exact_mut(12).zip(ids) {
                dst.copy_from_slice(&stream[24 * id..24 * id + 12]);
            }
            let candidates = lookup.get(&(xyz.as_slice(), slot))?;
            let pair = |index: usize, j: usize| {
                let pos = index * size + 64 + 8 * j;
                &records[pos..pos + 8]
            };
            let mut matched = candidates.iter().copied().filter(|&index| {
                ids.iter().enumerate().all(|(j, &id)| {
                    prefix
                        .get(id * 8..id * 8 + 8)
                        .is_none_or(|p| p == pair(index, j))
                })
            });
            let index = matched.next()?;
            if matched.next().is_some() || used[index] {
                return None;
            }
            used[index] = true;
            for (j, id) in ids.into_iter().enumerate() {
                let p = pair(index, j);
                if pairs[id].replace(p).is_some_and(|prev| prev != p) {
                    return None;
                }
            }
        }
    }
    let data = pairs.into_iter().collect::<Option<Vec<_>>>()?.concat();
    data.chunks_exact(4)
        .all(|b| f32::from_le_bytes(b.try_into().unwrap()).is_finite())
        .then_some(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uv1_needs_unique_complete_consistent_evidence() {
        let mut stream = vec![0; 66 * 24];
        let mut indices = Vec::new();
        let mut tail = vec![0; 6 + 64 * 108];
        let end = tail.len() as u32 + 100;
        tail[..4].copy_from_slice(&end.to_le_bytes());
        tail[4..6].copy_from_slice(&[64, 1]);
        for id in 0..66 {
            stream[id * 24] = id as u8;
        }
        for i in 0..64 {
            let at = 6 + (63 - i) * 108;
            tail[at + 36] = 2;
            for (j, id) in [0, 1, i + 2].into_iter().enumerate() {
                indices.extend((id as u16).to_le_bytes());
                tail[at + j * 12] = id as u8;
                tail[at + 64 + j * 8..at + 68 + j * 8].copy_from_slice(&(id as f32).to_le_bytes());
            }
        }
        let sections = [Section {
            first: 0,
            lo: 0,
            hi: 65,
            aux: 0,
            faces: 64,
            original: None,
        }];
        let run = |t: &[u8]| complete(t, 100, &stream, &indices, &sections, 2, &[0; 8]);
        let data = run(&tail).unwrap();
        assert_eq!(data.len(), 66 * 8);
        assert_eq!(&data[65 * 8..65 * 8 + 4], &65f32.to_le_bytes());
        assert!(run(&tail[1..]).is_none());
        assert!(run(&tail[..tail.len() - 1]).is_none());
        for at in [0, 4, 6, 42, 70, 78, 106] {
            tail[at] ^= 1;
            assert!(run(&tail).is_none());
            tail[at] ^= 1;
        }
        let mut ambiguous = tail.clone();
        ambiguous.copy_within(6..114, 114);
        assert!(run(&ambiguous).is_none());
        tail[86..90].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(run(&tail).is_none());
    }
}
