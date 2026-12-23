use super::*;
fn asset(p: &Project, name: &str, data: &[u8]) -> V {
    let sha = hash(data);
    p.put(&format!("distribution/blobs/{}/{sha}", &sha[..2]), data);
    json!({"path":name,"bytes":data.len(),"sha256":sha})
}
fn manifest(p: &Project, assets: &[V], packages: Option<&V>) {
    let mut doc = json!({"schema":if packages.is_some(){2}else{1},"assets":assets});
    let body = if let Some(groups) = packages {
        doc["packages"] = groups.clone();
        json!({"assets":assets,"packages":groups})
    } else {
        json!(assets)
    };
    doc["contentVersion"] = json!(hash(body.to_string().as_bytes()));
    p.put("distribution/manifest.json", doc.to_string())
}
fn compile(p: &Project, out: &str, max: usize, small: usize) -> Output {
    p.run(&[
        "packs",
        "distribution",
        out,
        &max.to_string(),
        &small.to_string(),
    ])
}
#[test]
fn offline_packs_deduplicate_and_preserve_source() {
    let p = Project::new();
    let assets = [
        asset(&p, "a", b"abc"),
        asset(&p, "b", b"abc"),
        asset(&p, "c", b"def"),
        asset(&p, "large", &[0; 300]),
    ];
    manifest(&p, &assets, None);
    let original = fs::read(p.path("distribution/manifest.json")).unwrap();
    let report = parse(&success(compile(&p, "out", 16 << 20, 100)));
    let metrics = &report["metrics"];
    assert_eq!(metrics["uniqueBlobs"], 3);
    assert_eq!(metrics["requestsAfter"], 2);
    assert_eq!(metrics["indexOverhead"], 112);
    let pack = &report["packs"][0];
    let sha = pack["sha256"].as_str().unwrap();
    assert_eq!(
        hex(&fs::read(p.path(&format!("out/{sha}.l2pack"))).unwrap()),
        include_str!("../two-blobs.hex").trim()
    );
    assert_eq!(
        hash(&fs::read(p.path(&format!("out/{sha}.l2pack"))).unwrap()),
        sha
    );
    assert_eq!(pack["blobs"].as_array().unwrap().len(), 2);
    assert_eq!(parse(&success(compile(&p, "out2", 16 << 20, 100))), report);
    assert!(!compile(&p, "out", 16 << 20, 100).status.success());
    rejected(compile(&p, "distribution/bad", 16 << 20, 100), "outside");
    assert_eq!(
        fs::read(p.path("distribution/manifest.json")).unwrap(),
        original
    )
}
#[test]
fn required_aliases_claim_blobs_first() {
    let p = Project::new();
    let assets = [
        asset(&p, "world/prepared-v1/a", b"shared"),
        asset(&p, "world/prepared-v1/b", b"optional"),
        asset(&p, "core/a", b"shared"),
        asset(&p, "core/b", b"required"),
    ];
    let groups = json!([{"id":"optional","required":false,"paths":[assets[0]["path"],assets[1]["path"]]},{"id":"core","required":true,"paths":[assets[2]["path"],assets[3]["path"]]}]);
    let mut expected = [
        assets[2]["sha256"].as_str().unwrap(),
        assets[3]["sha256"].as_str().unwrap(),
    ];
    expected.sort();
    for (i, g) in [None, Some(&groups)].into_iter().enumerate() {
        manifest(&p, &assets, g);
        let doc = parse(&success(compile(
            &p,
            &format!("out{i}"),
            16 << 20,
            256 << 10,
        )));
        assert_eq!(doc["packs"].as_array().unwrap().len(), 2);
        assert_eq!(doc["packs"][0]["blobs"], json!(expected));
        assert_eq!(doc["packs"][1]["blobs"], json!([assets[1]["sha256"]]));
        assert_eq!(doc["metrics"]["uniqueBlobs"], 3)
    }
}
#[test]
fn unchanged_buckets_survive_insert_and_delete() {
    let p = Project::new();
    let assets: Vec<_> = (0..65)
        .map(|i| {
            let n = format!("asset-{i}");
            asset(&p, &n, n.as_bytes())
        })
        .collect();
    let build = |n, name| {
        manifest(&p, &assets[..n], None);
        parse(&success(compile(&p, name, 256, 256 << 10)))
    };
    let before = build(64, "before");
    let after = build(65, "after");
    let prefix = &assets[64]["sha256"].as_str().unwrap()[..1];
    let packs = after["packs"].as_array().unwrap();
    let mut count = 0;
    for pack in before["packs"].as_array().unwrap() {
        if pack["blobs"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| !v.as_str().unwrap().starts_with(prefix))
        {
            count += 1;
            assert!(packs.iter().any(|v| v["sha256"] == pack["sha256"]))
        }
    }
    assert!(count > 0);
    assert!(packs.iter().all(|v| v["bytes"].as_u64().unwrap() <= 256));
    let mut actual: Vec<_> = packs
        .iter()
        .flat_map(|p| p["blobs"].as_array().unwrap())
        .map(|v| v.as_str().unwrap())
        .collect();
    let mut expected: Vec<_> = assets
        .iter()
        .map(|v| v["sha256"].as_str().unwrap())
        .collect();
    actual.sort();
    expected.sort();
    assert_eq!(actual, expected);
    assert_eq!(build(64, "restored"), before)
}
