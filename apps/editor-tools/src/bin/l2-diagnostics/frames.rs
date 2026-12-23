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
    assert_eq!(s["p99"], 10.);
    assert_eq!(s["over33"], 1);
    assert!(statistics(&json!([0, 1, 1]), 2).is_err());
    assert!(options(&[json!("--minutes=60")]).is_err());
    let meta = json!({"device":{"backend":"WebGPU"},"heapBytes":8,"ticks":(0..=SAMPLES).collect::<Vec<_>>()});
    let row = json!({"name":"a","bytes":4,"meta":meta});
    assert!(summary(&[row.clone(), row.clone()], &b"abcdabcd"[..]).is_ok());
    assert!(summary(&[row.clone(), row], &b"abcdabce"[..]).is_err());
}
