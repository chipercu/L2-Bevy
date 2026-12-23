use super::*;

fn inputs(optional: bool, update: bool) -> V {
    let mut assets = vec![
        json!({"path":"a","bytes":10,"sha256":"a".repeat(64)}),
        json!({"path":if optional{"world/prepared-v1/b"}else{"b"},"bytes":20,"sha256":"b".repeat(64)}),
    ];
    let mut loose = vec![];
    if update {
        assets.push(json!({"path":"c","bytes":30,"sha256":"d".repeat(64)}));
        loose.push("d".repeat(64))
    }
    let version = hash(&serde_json::to_vec(&assets).unwrap());
    json!([{"schema":1,"assets":assets,"contentVersion":version},{"schema":1,"contentVersion":version,"packs":[{"sha256":"c".repeat(64),"bytes":142,"blobs":[assets[0]["sha256"],assets[1]["sha256"]]}],"loose":loose}])
}
fn run(v: &V) -> Output {
    Project::new().pipe(&["benchmark", "-"], v.to_string().as_bytes())
}
fn scenarios(v: &V) -> V {
    parse(&success(run(v)))["scenarios"].take()
}
#[test]
fn partial_cache_and_pack_overhead() {
    let mut v = inputs(false, false);
    let s = scenarios(&v);
    assert_eq!(s[0]["blobBytes"], 30);
    assert_eq!(s[0]["packRequests"], 1);
    assert_eq!(s[0]["extraBytes"], 112);
    assert_eq!(s[2]["packBytes"], 0);
    assert_eq!(s[3]["extraBytes"], 122);
    assert_eq!(s[4]["extraBytes"], 132);
    assert_eq!(s[4]["clientBytes"], 10);
    assert_eq!(s[1]["clientRequests"], 1);
    assert_eq!(s[5]["clientExtraBytes"], 122);
    v[1]["packs"] = json!([]);
    rejected(run(&v), "Incomplete")
}
#[test]
fn mixed_optional_pack_uses_loose_required_blob() {
    let s = scenarios(&inputs(true, false));
    assert_eq!(s[1]["packBytes"], 142);
    assert_eq!(s[1]["clientBytes"], 10);
    assert_eq!(s[1]["clientRequests"], 1)
}
#[test]
fn release_update_reuses_only_required_digests() {
    let mut args = inputs(false, true);
    args.as_array_mut()
        .unwrap()
        .push(inputs(true, false)[0].take());
    let rows = scenarios(&args);
    let update = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "release-update-launcher")
        .unwrap();
    assert_eq!(update["missing"], 2);
    assert_eq!(update["blobBytes"], 50);
    assert_eq!(update["clientRequests"], 2);
    assert_eq!(update["clientBytes"], 172);
    args[2] = args[0].clone();
    assert_eq!(
        scenarios(&args).as_array().unwrap().last().unwrap()["clientRequests"],
        0
    )
}
#[test]
fn http_request_and_payload_accounting() {
    let p = Project::new();
    let out = parse(&success(p.run(&[
        "benchmark-http",
        "4",
        "32",
        "0",
        "2",
        "6",
    ])));
    let samples = out["samples"].as_array().unwrap();
    assert_eq!(samples.len(), 6);
    for s in samples {
        let packed = s["mode"] == "pack";
        assert_eq!(s["requests"], if packed { 1 } else { 4 });
        assert_eq!(s["payloadBytes"], if packed { 336 } else { 128 });
        assert!(
            s["elapsedMs"]
                .as_f64()
                .is_some_and(|n| n.is_finite() && n >= 0.)
        )
    }
    rejected(
        p.run(&["benchmark-http", "0", "4096", "5", "3", "6"]),
        "Invalid",
    )
}
