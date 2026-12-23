use super::*;
pub struct Clip {
    pub name: String,
    pub start: i32,
    pub frames: i32,
    pub rate: f64,
    pub(super) range: std::ops::Range<usize>,
}
pub struct Animation {
    pub reference: i32,
    pub bones: Vec<Bone>,
    pub clips: Vec<Clip>,
}
pub struct Track {
    pub rotations: Vec<[f64; 4]>,
    pub positions: Vec<[f64; 3]>,
    pub times: Vec<f64>,
}
pub struct Motion {
    pub tracks: Vec<Track>,
    pub max_error: f64,
}
pub(super) fn read(r: &mut Cursor, reference: i32) -> Result<Animation> {
    check(r.name()? == "None" && r.int()? == 1, "animation header")?;
    let bones = r.skeleton(false)?;
    let end = r.int()? as usize;
    let motions = r.list(8192, |r| {
        let next = r.int()? as usize;
        let start = r.pos();
        check(next > start && next <= end, "motion extent")?;
        r.skip(next - start)?;
        Ok(start..next)
    })?;
    check(
        r.pos() == end && r.count(8192)? == motions.len(),
        "motion table end",
    )?;
    let mut clips = vec![];
    for range in motions {
        r.skip(4)?;
        let name = r.name()?;
        for _ in 0..r.count(8192)? {
            r.name()?;
        }
        let start = r.int()?;
        let frames = r.int()?;
        for _ in 0..r.count(8192)? {
            r.float()?;
            r.name()?;
            r.r.compact()?;
            r.skip(4)?;
        }
        let rate = r.float()?;
        r.skip(12)?;
        r.r.compact()?;
        r.skip(9)?;
        r.array(8)?;
        for _ in 0..r.count(8192)? {
            r.skip(4)?;
            r.array(8)?;
        }
        r.skip(8)?;
        r.array(8)?;
        clips.push(Clip {
            name,
            start,
            frames,
            rate,
            range,
        })
    }
    check(r.r.remaining() == 0, "sequence table mismatch")?;
    Ok(Animation {
        reference,
        bones,
        clips,
    })
}
impl Track {
    fn sample(&self, t: f64, duration: f64) -> Result<([f64; 4], [f64; 3])> {
        let t = t % duration;
        let right = self.times.partition_point(|&s| s <= t) % self.times.len();
        let left = if right == 0 {
            self.times.len() - 1
        } else {
            right - 1
        };
        let f = (t - self.times[left])
            / ((if right == 0 {
                duration
            } else {
                self.times[right]
            }) - self.times[left]);
        let a = self.rotations[left];
        let b = self.rotations[right];
        let sign = if (0..4).map(|i| a[i] * b[i]).sum::<f64>() < 0. {
            -1.
        } else {
            1.
        };
        let q: [f64; 4] = std::array::from_fn(|i| a[i] + f * (sign * b[i] - a[i]));
        let len = norm(&q);
        let p = if self.positions.len() == 1 {
            self.positions[0]
        } else {
            std::array::from_fn(|i| {
                self.positions[left][i] + f * (self.positions[right][i] - self.positions[left][i])
            })
        };
        check(
            len > 0. && len.is_finite() && p.iter().all(|x| x.is_finite()),
            "invalid pose",
        )?;
        Ok((q.map(|x| x / len), p))
    }
}
pub(super) fn tracks(r: &mut Cursor, frames: i32, count: usize) -> Result<Motion> {
    check((1..=256).contains(&frames), "unsupported frame count")?;
    let n = frames as usize;
    check(
        r.vec::<3>()? == [0.; 3] && r.float()? == frames as f64 && r.int()? == 0 && r.int()? == 0,
        "motion header",
    )?;
    check(r.count(count)? == count, "index count")?;
    for i in 0..count {
        check(r.int()? == i as i32, "bone index order")?;
    }
    let mut max_error = 0f64;
    let tracks = r.list(count, |r| {
        check(r.int()? == 0, "track flags")?;
        let rotations = r.list(n, |r| r.vec::<4>())?;
        let positions = r.list(n, |r| r.vec::<3>())?;
        let times = r.list(n, |r| r.float())?;
        check(
            !times.is_empty()
                && times.len() == rotations.len()
                && (positions.len() == 1 || positions.len() == times.len()),
            "key counts",
        )?;
        check(
            times[0] == 0.
                && times.windows(2).all(|v| v[0] < v[1])
                && times[times.len() - 1] < frames as f64,
            "key times",
        )?;
        for q in &rotations {
            max_error = max_error.max((norm(q) - 1.).abs());
        }
        check(max_error <= 0.0001, "rotation norm")?;
        let track = Track {
            rotations,
            positions,
            times,
        };
        for frame in 0..=2 * n {
            track.sample(frame as f64 / 2., frames as f64)?;
        }
        Ok(track)
    })?;
    check(tracks.len() == count, "track count")?;
    check(
        r.int()? == 0 && r.count(0)? == 0 && r.count(0)? == 0 && r.count(0)? == 0,
        "nonempty root track",
    )?;
    check(r.r.remaining() == 0, "motion tail")?;
    Ok(Motion { tracks, max_error })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sequence_extents_and_parent() {
        let mut b = [0; 78];
        b[..7].copy_from_slice(&[0, 1, 0, 0, 0, 1, 1]);
        b[15] = 25;
        b[19] = 1;
        b[20] = 25;
        b[25] = 1;
        b[30] = 2;
        b[36] = 12;
        b[41..45].copy_from_slice(&15f32.to_le_bytes());
        let names = ["None", "root", "idle"].map(str::to_owned);
        let parse = |d: &[u8]| {
            read(
                &mut Cursor {
                    r: Reader::new(d),
                    end: d.len(),
                    names: &names,
                },
                1,
            )
        };
        let a = parse(&b).unwrap();
        assert_eq!(a.clips[0].frames, 12);
        assert_eq!(a.clips[0].name, "idle");
        assert!(parse(&b[..77]).is_err());
        b[20] = 26;
        assert!(parse(&b).is_err());
        b[11] = 1;
        assert!(parse(&b).is_err());
    }
    #[test]
    fn sparse_loop_and_sign() {
        let mut track = Track {
            times: vec![0., 3.],
            rotations: vec![[0., 0., 0., 1.], [0., 0., 0., -1.]],
            positions: vec![[0.; 3], [6., 0., 0.]],
        };
        assert_eq!(
            track.sample(1.5, 4.).unwrap(),
            ([0., 0., 0., 1.], [3., 0., 0.])
        );
        assert_eq!(track.sample(3.5, 4.).unwrap().1[0], 3.);
        assert_eq!(track.sample(4., 4.).unwrap(), track.sample(0., 4.).unwrap());
        track.positions = vec![[1., 2., 3.]];
        track.rotations[1] = [1., 0., 0., 0.];
        let (q, p) = track.sample(1.5, 4.).unwrap();
        assert_eq!(p, [1., 2., 3.]);
        assert!((q[0] - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
    }
    #[test]
    fn bounded_motion() {
        let mut b = [0; 96];
        b[12..16].copy_from_slice(&4f32.to_le_bytes());
        for i in [24, 29, 67] {
            b[i] = 1
        }
        b[34] = 2;
        b[80] = 2;
        for i in [47, 63] {
            b[i..i + 4].copy_from_slice(&1f32.to_le_bytes())
        }
        b[85..89].copy_from_slice(&3f32.to_le_bytes());
        let read = |d: &[u8], n| {
            tracks(
                &mut Cursor {
                    r: Reader::new(d),
                    end: d.len(),
                    names: &[],
                },
                n,
                1,
            )
        };
        assert_eq!(read(&b, 4).unwrap().tracks[0].times, [0., 3.]);
        assert!(read(&b, 3).is_err());
        assert!(read(&b[..95], 4).is_err());
        assert!(read(&[&b[..], &[0]].concat(), 4).is_err());
        for i in [24, 25, 29, 30, 34, 49, 67, 80, 81, 88, 89, 95] {
            let mut bad = b;
            bad[i] ^= if i == 95 { 1 } else { 128 };
            assert!(read(&bad, 4).is_err(), "{i}");
        }
    }
}
