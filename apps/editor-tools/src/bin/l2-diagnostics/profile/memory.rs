use super::*;
use std::collections::HashMap;
fn mib(v: &V) -> R<u64> {
    Ok((v.as_u64().ok_or("invalid memory size")? + 524288) / 1048576)
}
fn totals(types: &HashMap<u64, String>, rows: &V) -> R<V> {
    let mut result = json!({});
    for row in rows.as_array().ok_or("process data")? {
        let name = &types
            .get(&row["Id"].as_u64().ok_or("pid")?)
            .ok_or("unknown process")?;
        for (src, key) in [
            ("WorkingSet64", "workingMiB"),
            ("PrivateMemorySize64", "privateMiB"),
        ] {
            let value = result[name.as_str()][key].as_u64().unwrap_or(0) + mib(&row[src])?;
            result[name.as_str()][key] = json!(value);
        }
    }
    if result == json!({}) {
        return Err("Нет процессов Chrome".into());
    }
    Ok(result)
}
fn sample(c: &mut Chrome, point: &str) -> R<V> {
    let info = c.send("SystemInfo.getProcessInfo", json!({}))?;
    let mut types = HashMap::new();
    for p in info["processInfo"].as_array().ok_or("processInfo")? {
        let name = p["type"].as_str().unwrap_or("").to_ascii_lowercase();
        if matches!(name.as_str(), "renderer" | "gpu")
            && let Some(id) = p["id"].as_u64()
        {
            types.insert(id, name);
        }
    }
    if types.is_empty() {
        return Err("Нет процессов Chrome".into());
    }
    let ids = types
        .keys()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let out=shell().arg(format!("ConvertTo-Json -Compress -InputObject @(Get-Process -Id {ids} -ErrorAction SilentlyContinue | Select-Object Id,WorkingSet64,PrivateMemorySize64)")).output()?;
    let mut result = totals(&types, &serde_json::from_slice(&out.stdout)?)?;
    let heap = c.send("Runtime.getHeapUsage", json!({}))?;
    let mut stats = c.eval("({...l2Profile, wasm:l2MemorySize()})")?;
    result["point"] = json!(point);
    result["jsMiB"] = json!(mib(&heap["usedSize"])?);
    result["wasmMiB"] = json!(mib(&stats["wasm"])?);
    result["freedBufferMiB"] = json!(mib(&stats["freedBufferBytes"])?);
    let rest = stats.as_object_mut().ok_or("stats")?;
    rest.remove("wasm");
    rest.remove("freedBufferBytes");
    result.as_object_mut().unwrap().extend(rest.clone());
    println!("{result}");
    if stats["errors"] != 0 || !stats["lost"].is_null() {
        return Err(format!("WebGPU: {stats}").into());
    }
    Ok(stats)
}
pub(super) fn run(c: &mut Chrome, release: bool, rounds: u16) -> R<()> {
    c.ready(
        release,
        "window.l2Profile?.submits > 30 && !!window.l2MemorySize",
    )?;
    wait(5000);
    let initial = sample(c, "initial")?;
    if release {
        c.eval("document.querySelector('canvas').focus()")?;
        c.send(
            "Input.dispatchMouseEvent",
            json!({"type":"mouseWheel","x":600,"y":450,"deltaY":-6200,"deltaX":0}),
        )?;
        wait(500);
    }
    for i in 1..=rounds {
        for (key, pose, name) in [
            ("a", "0,-20,33,1,-0.2,0", "-town"),
            ("d", "0,30,475,1,-0.2,0", "-south"),
        ] {
            if release {
                let k = key.to_ascii_uppercase();
                for (action, ms) in [("keyDown", 4750), ("keyUp", 3500)] {
                    c.send("Input.dispatchKeyEvent",json!({"type":action,"key":key,"code":format!("Key{k}"),"windowsVirtualKeyCode":k.as_bytes()[0]}))?;
                    wait(ms);
                }
            } else {
                c.eval(&format!("l2EditorCommands.push('bsp-view:{pose}')"))?;
                wait(5200)
            }
            sample(c, &format!("{i}{}", if release { key } else { name }))?;
        }
    }
    c.send("HeapProfiler.collectGarbage", json!({}))?;
    let after = sample(c, "afterGC")?;
    if after["textures"] == initial["textures"] || after["submits"] == initial["submits"] {
        return Err("Проверьте движение камеры и загрузку окружения".into());
    }
    Ok(())
}
#[test]
fn rounds_each_process() {
    let types = HashMap::from([(1, "gpu".into()), (2, "gpu".into())]);
    let data = json!([{"Id":1,"WorkingSet64":524288,"PrivateMemorySize64":0},{"Id":2,"WorkingSet64":524288,"PrivateMemorySize64":1048576}]);
    assert_eq!(
        totals(&types, &data).unwrap(),
        json!({"gpu":{"workingMiB":2,"privateMiB":1}})
    );
}
