//! Intervals between Bevy updates, not GPU durations.
use super::{R, V, json};
use std::collections::HashMap;
use std::io::{BufRead, Read};
const SAMPLES: usize = 240;
fn options(args: &[V]) -> R<V> {
    let (mut bench, mut serve, mut minutes) = (false, false, 0u64);
    for arg in args {
        match arg.as_str() {
            Some("--bench") if !bench => bench = true,
            Some("--serve") if !serve => serve = true,
            Some(s) if minutes == 0 && s.starts_with("--minutes=") => {
                let raw = &s[10..];
                minutes = raw.parse()?;
                if !(1..=60).contains(&minutes) || minutes.to_string() != raw {
                    return Err("invalid minutes".into());
                }
            }
            _ => return Err("invalid benchmark option".into()),
        }
    }
    if minutes != 0 && !bench {
        return Err("duration requires --bench".into());
    }
    Ok(json!({"bench":bench,"serve":serve,"durationMs":minutes*60000,"samples":SAMPLES}))
}
fn plan(frames: &[V]) -> R<V> {
    let mut indices = vec![];
    for view in ["portal0", "portal1247"] {
        let mut modes = vec![];
        for mode in ["open", "single", "split"] {
            let name = format!("{view}-{mode}");
            let index = frames
                .iter()
                .position(|f| f["name"] == name)
                .filter(|&i| frames[i]["outside"] != true)
                .ok_or_else(|| format!("Missing benchmark view {name}"))?;
            modes.push(index)
        }
        indices.extend_from_slice(&modes);
        indices.extend(modes.into_iter().rev());
    }
    Ok(json!(indices))
}
fn statistics(input: &V, count: usize) -> R<V> {
    let ticks = input
        .as_array()
        .filter(|v| count > 0 && v.len().checked_sub(1) == Some(count))
        .ok_or("Incomplete timestamps")?;
    let mut ms = Vec::with_capacity(count);
    for pair in ticks.windows(2) {
        let interval =
            pair[1].as_f64().ok_or("Invalid tick")? - pair[0].as_f64().ok_or("Invalid tick")?;
        if interval <= 0. || !interval.is_finite() {
            return Err("Invalid interval".into());
        }
        ms.push(interval);
    }
    let elapsed = ticks[count].as_f64().unwrap() - ticks[0].as_f64().unwrap();
    let rate = 1000. * count as f64 / elapsed;
    if !elapsed.is_finite() || !rate.is_finite() {
        return Err("Invalid elapsed time".into());
    }
    ms.sort_unstable_by(f64::total_cmp);
    let rank = |p: usize| ms[(count * p).div_ceil(100) - 1];
    Ok(
        json!({"count":count,"elapsedMs":elapsed,"updatesPerSecond":rate,"p50":rank(50),"p95":rank(95),"p99":rank(99),"max":ms[count-1],"over33":ms.iter().filter(|&&v|v>1000./30.).count()}),
    )
}
fn summary(rows: &[V], mut data: impl Read) -> R<V> {
    let mut first = HashMap::new();
    let mut output = vec![];
    let mut remaining = 64 * 1024 * 1024usize;
    for (i, row) in rows.iter().enumerate() {
        let name = row["name"].as_str().ok_or("missing view")?;
        let meta = &row["meta"];
        let heap = meta["heapBytes"]
            .as_u64()
            .filter(|n| (1..=9007199254740991).contains(n));
        if heap.is_none() || meta["device"]["backend"].as_str().unwrap_or("").is_empty() {
            return Err(format!("Missing Bevy metadata {i}").into());
        }
        if meta["interrupted"] == true {
            return Err(format!("Background or interrupted run {i}").into());
        }
        let len = usize::try_from(row["bytes"].as_u64().ok_or("Missing pixels")?)?;
        remaining = remaining.checked_sub(len).ok_or("Oversized frame set")?;
        let mut pixels = vec![0; len];
        data.read_exact(&mut pixels)?;
        if !len.is_multiple_of(4) || !pixels.chunks_exact(4).any(|p| p[..3] != [0, 0, 0]) {
            return Err(format!("Missing pixels {i}").into());
        }
        if let Some(previous) = first.insert(name, pixels)
            && previous != first[name]
        {
            return Err(format!("Unstable benchmark {name}").into());
        }
        let stats = statistics(&meta["ticks"], SAMPLES)?;
        let mut result = json!({"name":name,"heapBytes":heap});
        result
            .as_object_mut()
            .unwrap()
            .extend(stats.as_object().unwrap().clone());
        output.push(result);
    }
    if data.read(&mut [0])? != 0 {
        return Err("unexpected trailing pixels".into());
    }
    Ok(V::Array(output))
}
pub fn run(mode: &str) -> R<()> {
    let mut input = std::io::stdin().lock();
    let mut line = String::new();
    input.read_line(&mut line)?;
    let v: V = serde_json::from_str(&line)?;
    let array = || v.as_array().map(Vec::as_slice).ok_or("expected array");
    let result = match mode {
        "options" => options(array()?)?,
        "plan" => plan(array()?)?,
        "captures" => captures(&v["scene"], &v["views"], &v["bench"])?,
        "statistics" => statistics(
            &v["ticks"],
            usize::try_from(v["count"].as_u64().unwrap_or(SAMPLES as u64))?,
        )?,
        "summary" => summary(array()?, input)?,
        _ => return Err("unknown frame operation".into()),
    };
    println!("{result}");
    Ok(())
}

#[test]
fn repeated_views_and_stalls() {
    let mut ticks = (0..=100).map(|n| n * 10).collect::<Vec<_>>();
    ticks[100] = 1990;
    let s = statistics(&json!(ticks), 100).unwrap();
    assert_eq!(s["elapsedMs"], 1990.);
    assert_eq!(s["count"], 100);
    assert_eq!(s["max"], 1000.);
    assert_eq!(s["updatesPerSecond"], 100000. / 1990.);
    for k in ["p50", "p95", "p99"] {
        assert_eq!(s[k], 10.)
    }
    assert_eq!(s["over33"], 1);
    assert!(statistics(&json!([0, 1, 1]), 2).is_err());
    assert!(options(&[json!("--minutes=60")]).is_err());
    let meta = json!({"device":{"backend":"WebGPU"},"heapBytes":8,"ticks":(0..=SAMPLES).collect::<Vec<_>>()});
    let row = json!({"name":"a","bytes":4,"meta":meta});
    assert!(summary(&[row.clone(), row.clone()], &b"abcdabcd"[..]).is_ok());
    assert!(summary(&[row.clone(), row], &b"abcdabce"[..]).is_err());
}
// A timing run is meaningful only for the same scene, build and device.
fn captures(scene: &V, views: &V, bench: &V) -> R<V> {
    let hash = views["wasmSHA256"].as_str().ok_or("missing build")?;
    if hash.len() != 64
        || !hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || views["device"]["backend"]
            .as_str()
            .is_none_or(str::is_empty)
        || ["wasmSHA256", "device", "agent", "adapter"]
            .iter()
            .any(|k| views[*k] != bench[*k])
    {
        return Err("Different builds or browser devices".into());
    }
    let frames = scene["frames"].as_array().ok_or("missing frames")?;
    let timed = plan(frames)?;
    let order: Vec<usize> = serde_json::from_value(timed)?;
    let mut selected = vec![];
    for (report, indices, measure) in [
        (views, (0..frames.len()).collect::<Vec<_>>(), false),
        (bench, order, true),
    ] {
        let rows = report["comparisons"]
            .as_array()
            .ok_or("missing comparisons")?;
        if report["routes"] != scene["routes"]
            || report["triangles"] != scene["triangles"]
            || rows.len() != indices.len()
        {
            return Err("Inconsistent scene".into());
        }
        if measure && report["timing"].as_array().map(Vec::len) != Some(indices.len()) {
            return Err("Wrong timing sequence".into());
        }
        for (i, (&index, row)) in indices.iter().zip(rows).enumerate() {
            let frame = &frames[index];
            let name = frame["name"].as_str().ok_or("missing view name")?;
            if measure && report["timing"][i]["name"] != name {
                return Err("Wrong timing sequence".into());
            }
            let count = |k: &str| {
                row[k]
                    .as_u64()
                    .filter(|n| *n <= 512 * 384)
                    .ok_or("invalid pixel count")
            };
            let drawn = count("drawn")?;
            let outside = frame["outside"] == true;
            if row["name"] != name
                || count("lost")? + count("gained")? > count("changed")?
                || (outside && drawn != 0)
                || (!outside
                    && drawn == 0
                    && ["-open", "-single", "-split"]
                        .iter()
                        .any(|k| name.ends_with(k)))
            {
                return Err(format!("Unexpected capture {name}").into());
            }
            if !measure && (name.ends_with("-neighbors") || name.ends_with("-split")) {
                let mut result = json!({});
                for k in ["name", "changed", "lost", "gained", "onlyZ", "onlyV198"] {
                    if let Some(v) = row.get(k) {
                        result[k] = v.clone()
                    }
                }
                selected.push(result)
            }
        }
    }
    Ok(V::Array(selected))
}

#[test]
fn captures_require_matching_scene_device_and_timing() {
    let mut frames = vec![];
    for view in ["portal0", "portal1247"] {
        for mode in ["open", "single", "split"] {
            frames.push(
                json!({"name":format!("{view}-{mode}"),"drawn":12,"lost":0,"gained":0,"changed":0}),
            )
        }
    }
    let scene = json!({"routes":[{"zone":11}],"triangles":10,"frames":frames});
    let mut views = json!({"routes":scene["routes"],"triangles":10,"device":{"backend":"BrowserWebGpu"},"wasmSHA256":"1".repeat(64),"comparisons":frames});
    let mut bench = views.clone();
    let order: Vec<usize> = serde_json::from_value(plan(&frames).unwrap()).unwrap();
    bench["comparisons"] = json!(order.iter().map(|i| &frames[*i]).collect::<Vec<_>>());
    bench["timing"] = bench["comparisons"].clone();
    assert_eq!(
        captures(&scene, &views, &bench)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
    for (key, value) in [
        ("wasmSHA256", json!("2".repeat(64))),
        ("routes", json!([])),
        ("timing", json!([])),
        ("device", json!({"backend":"other"})),
    ] {
        let mut bad = bench.clone();
        bad[key] = value;
        assert!(captures(&scene, &views, &bad).is_err())
    }
    let mut bad = bench.clone();
    bad["timing"][0]["name"] = json!("other");
    assert!(captures(&scene, &views, &bad).is_err());
    views["comparisons"][0]["drawn"] = json!(0);
    assert!(captures(&scene, &views, &bench).is_err())
}

#[test]
fn duration_plan_and_nearest_rank() -> R<()> {
    let args = |a: &[&str]| options(&a.iter().map(|x| json!(x)).collect::<Vec<_>>());
    assert_eq!(
        args(&[])?,
        json!({"bench":false,"serve":false,"durationMs":0,"samples":SAMPLES})
    );
    assert_eq!(
        args(&["--bench", "--minutes=30", "--serve"])?,
        json!({"bench":true,"serve":true,"durationMs":1800000,"samples":SAMPLES})
    );
    for bad in [
        &["--minutes=10"][..],
        &["--bench", "--minutes=0"],
        &["--bench", "--minutes=61"],
        &["--serve", "--serve"],
        &["--bench", "--minutes=1", "--minutes=2"],
    ] {
        assert!(args(bad).is_err())
    }
    let mut frames = vec![];
    for view in ["portal0", "portal1247"] {
        for mode in ["open", "single", "split"] {
            frames.push(json!({"name":format!("{view}-{mode}")}))
        }
    }
    assert_eq!(plan(&frames)?, json!([0, 1, 2, 2, 1, 0, 3, 4, 5, 5, 4, 3]));
    assert!(plan(&frames[1..]).is_err());
    frames[2]["outside"] = json!(true);
    assert!(plan(&frames).is_err());
    for bad in [
        json!([0, 1]),
        json!([0, 1, 1]),
        json!([0, 1, -1]),
        json!([0, null, 2]),
        json!([0, 1, null]),
    ] {
        assert!(statistics(&bad, 2).is_err())
    }
    Ok(())
}
#[test]
fn reject_black_interrupted_or_missing_frames() -> R<()> {
    let mut row = json!({"name":"a","bytes":4,"meta":{"ticks":(0..=SAMPLES).map(|i|i*20).collect::<Vec<_>>(),"heapBytes":65536,"device":{"backend":"BrowserWebGpu"}}});
    let run = |row: &V, pixels: &[u8]| summary(std::slice::from_ref(row), pixels);
    assert_eq!(run(&row, &[0, 8, 0, 255])?[0]["updatesPerSecond"], 50.);
    assert!(run(&row, &[0, 0, 0, 255]).is_err());
    row["meta"]["interrupted"] = json!(true);
    assert!(run(&row, &[0, 8, 0, 255]).is_err());
    row["meta"] = V::Null;
    assert!(run(&row, &[0, 8, 0, 255]).is_err());
    Ok(())
}
