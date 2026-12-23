//! Read-only evidence from the same bounds-checked streams as GLB conversion.
use crate::{
    geometry::{Section, inspect},
    normals::triangles,
};
use l2_ue2::mesh::Mesh;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct Evidence {
    pub normals: Option<[usize; 5]>,
    pub invalid: Option<Invalid>,
    pub partial: Vec<[usize; 2]>,
    pub count: usize,
    pub restored: bool,
    pub slots: Vec<(usize, usize)>,
}
pub struct Invalid {
    pub channels: usize,
    pub count: usize,
    pub model_ref: i32,
    pub problems: Vec<Problem>,
    pub corners: Option<[usize; 6]>,
}
pub struct Problem {
    pub channel: usize,
    pub invalid: usize,
    pub used: usize,
    pub affected: Vec<(usize, usize)>,
}
pub fn collect(mesh: &Mesh, base: usize) -> Result<Evidence, &'static str> {
    let mut out = Evidence::default();
    match inspect(mesh, base, Some(&mut out)) {
        Ok(g) => {
            out.count = g.count;
            out.restored = g.partial_uv.first().is_some_and(|p| p[0] == 1) && g.channels > 1;
            out.partial = g.partial_uv;
            out.slots = g
                .sections
                .iter()
                .enumerate()
                .filter(|(_, s)| s.faces != 0)
                .map(|(i, s)| (i, s.hi))
                .collect();
        }
        Err("non-finite UV") if out.invalid.is_some() => {}
        Err(e) => return Err(e),
    }
    Ok(out)
}
fn length(v: [f64; 3]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}
pub(crate) fn directions(
    stream: &[u8],
    faces: &[u8],
    sections: &[Section],
    zero: &[usize],
    short: &[usize],
) -> [usize; 5] {
    let mut sums = short
        .iter()
        .chain(zero)
        .map(|&id| (id, [0.; 3]))
        .collect::<HashMap<_, _>>();
    let mut pairs = 0;
    for s in sections.iter().filter(|s| s.faces > 0) {
        let mut pending = HashMap::new();
        for (mut ids, cross) in triangles(stream, &faces[2 * s.first..2 * s.first + 6 * s.faces]) {
            if cross == [0.; 3] || !ids.iter().any(|id| sums.contains_key(id)) {
                continue;
            }
            for id in ids {
                if let Some(sum) = sums.get_mut(&id) {
                    for k in 0..3 {
                        sum[k] += cross[k]
                    }
                }
            }
            let pos = (0..3).min_by_key(|&i| ids[i]).unwrap();
            ids.rotate_left(pos);
            let [a, b, c] = ids;
            if let Some(n) = pending.get_mut(&[a, c, b])
                && *n > 0
            {
                *n -= 1;
                pairs += 1
            } else {
                *pending.entry(ids).or_insert(0) += 1
            }
        }
    }
    let (mut negative, mut tangent, mut none) = (0, 0, 0);
    for id in short {
        let sum = sums[id];
        let len = length(sum);
        if len == 0. {
            none += 1;
            continue;
        }
        // The triangle iterator already swaps Y/Z and therefore reverses handedness.
        let n = [0, 2, 1].map(|k| {
            let at = 24 * id + 12 + k * 4;
            f32::from_le_bytes(stream[at..at + 4].try_into().unwrap()) as f64
        });
        let dot = (0..3).map(|k| sum[k] * n[k]).sum::<f64>() / (len * length(n));
        negative += usize::from(dot < 0.);
        tangent += usize::from(dot.abs() < 0.2);
    }
    [pairs, short.len(), negative, tangent, none]
}
fn finite(b: &[u8]) -> bool {
    b.chunks_exact(4)
        .all(|v| f32::from_le_bytes(v.try_into().unwrap()).is_finite())
}
fn index(pair: &[u8]) -> usize {
    u16::from_le_bytes(pair.try_into().unwrap()) as usize
}
fn word(v: &[u8]) -> usize {
    u32::from_le_bytes(v[..4].try_into().unwrap()) as usize
}
fn corners(
    tail: &[u8],
    end: usize,
    stream: &[u8],
    indices: &[u8],
    uv: &[u8],
) -> Option<[usize; 6]> {
    let faces = indices.len() / 6;
    if !(1..8192).contains(&faces) {
        return None;
    }
    let count = if faces < 64 {
        vec![faces as u8]
    } else {
        vec![64 | (faces & 63) as u8, (faces >> 6) as u8]
    };
    let start = tail.len().checked_sub(9 + 84 * faces)?;
    let header = start.checked_sub(count.len() + 4)?;
    if word(&tail[header..]) != end - 9
        || tail[header + 4..start] != count
        || !tail.ends_with(&[8, 0, 0, 0, 0, 0, 0, 0, 0])
    {
        return None;
    }
    let mut records = HashMap::new();
    for rec in tail[start..].chunks_exact(84) {
        if word(&rec[36..]) != 1 || records.insert(&rec[..36], &rec[40..]).is_some() {
            return None;
        }
    }
    let mut seen = HashMap::new();
    let mut conflicts = HashSet::new();
    let mut stats = [faces, 0, 0, 0, 0, 0];
    for tri in indices.chunks_exact(6) {
        let ids = [0, 2, 4].map(|i| index(&tri[i..i + 2]));
        let key = ids.map(|i| &stream[i * 24..i * 24 + 12]).concat();
        let row = records.remove(key.as_slice())?;
        for (i, id) in ids.into_iter().enumerate() {
            let a = &uv[id * 8..id * 8 + 8];
            let b = &row[i * 8..i * 8 + 8];
            if finite(a) {
                stats[4] += usize::from(a != b);
                continue;
            }
            stats[1] += 1;
            stats[2] += usize::from(a == b);
            stats[3] += usize::from(!finite(b));
            if seen.insert(id, b).is_some_and(|v| v != b) {
                conflicts.insert(id);
            }
        }
    }
    stats[5] = conflicts.len();
    Some(stats)
}
pub(crate) fn invalid(
    invalid: &[(usize, &[u8])],
    channels: usize,
    count: usize,
    model_ref: i32,
    stream: &[u8],
    faces: &[u8],
    sections: &[Section],
    tail: &[u8],
    end: usize,
) -> Invalid {
    let problems = invalid
        .iter()
        .map(|&(channel, data)| {
            let bad = data
                .chunks_exact(8)
                .enumerate()
                .filter_map(|(i, v)| (!finite(v)).then_some(i))
                .collect::<HashSet<_>>();
            let mut used = HashSet::new();
            let mut affected = vec![];
            for (i, s) in sections.iter().enumerate().filter(|(_, s)| s.faces > 0) {
                let set = faces[2 * s.first..2 * s.first + 6 * s.faces]
                    .chunks_exact(2)
                    .map(index)
                    .filter(|id| bad.contains(id))
                    .collect::<HashSet<_>>();
                if !set.is_empty() {
                    affected.push((i, set.len()));
                    used.extend(set);
                }
            }
            Problem {
                channel,
                invalid: bad.len(),
                used: used.len(),
                affected,
            }
        })
        .collect();
    let corners = if channels == 1 {
        corners(tail, end, stream, faces, invalid[0].1)
    } else {
        None
    };
    Invalid {
        channels,
        count,
        model_ref,
        problems,
        corners,
    }
}
#[test]
fn opposing_faces_cancel() {
    let stream = [
        0f32, 0., 0., 0., 0., 0.001, 1., 0., 0., 0., 0., 1., 0., 1., 0., 0., 0., 1.,
    ]
    .into_iter()
    .flat_map(f32::to_le_bytes)
    .collect::<Vec<_>>();
    let s = Section {
        first: 0,
        faces: 2,
        lo: 0,
        hi: 2,
        aux: 0,
        original: None,
    };
    assert_eq!(
        directions(
            &stream,
            &[0, 0, 1, 0, 2, 0, 0, 0, 2, 0, 1, 0],
            &[s],
            &[],
            &[0]
        ),
        [1, 1, 0, 0, 1]
    );
}
#[test]
fn section_local_pairing_and_handedness() {
    let stream = [
        0f32, 0., 0., 0., 0., -1e-6, 1., 0., 0., 0., 0., 1e-6, 0., 1., 0., 1e-6, 0., 0.,
    ]
    .into_iter()
    .flat_map(f32::to_le_bytes)
    .collect::<Vec<_>>();
    let section = |first, faces| Section {
        first,
        faces,
        lo: 0,
        hi: 2,
        aux: 0,
        original: None,
    };
    let sample = |last: [u8; 3], sections: &[Section]| {
        let ids = [0, 1, 2]
            .into_iter()
            .chain(last)
            .flat_map(|v| [v, 0])
            .collect::<Vec<_>>();
        directions(&stream, &ids, sections, &[], &[0, 1, 2])
    };
    assert_eq!(sample([1, 1, 2], &[section(0, 2)]), [0, 3, 1, 1, 0]);
    assert_eq!(sample([1, 0, 2], &[section(0, 2)]), [1, 3, 0, 0, 3]);
    assert_eq!(sample([1, 0, 2], &[section(0, 1), section(3, 1)])[0], 0);
    assert_eq!(sample([1, 2, 0], &[section(0, 2)])[0], 0);
}
