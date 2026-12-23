use super::*;
const TERRAIN: &str = "world/regions/17_22/terrain/";
const LAMPS: &str = "world/environment/lights.l2e";
fn blob(out: &Path, sha: &str) -> PathBuf {
    out.join(format!("blobs/{}/{sha}", &sha[..2]))
}
fn asset<'a>(doc: &'a V, path: &str) -> &'a str {
    doc["manifest"]["assets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["path"] == path)
        .unwrap()["sha256"]
        .as_str()
        .unwrap()
}
fn paths(doc: &V) -> Vec<&str> {
    doc["manifest"]["assets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["path"].as_str().unwrap())
        .collect()
}
#[test]
fn release_history_repairs_and_light_overrides() {
    let p = Project::new();
    p.put(
        "web/pkg/snippets/example/inline0.js",
        "export const fixture=1;",
    );
    p.put(
        "web/pkg/l2_bevy.js",
        "import './snippets/example/inline0.js';",
    );
    p.put("web/pkg/l2_bevy_bg.wasm", "fixture wasm");
    for extra in [
        "assets/world/bsp/chunks-backup-a/draft.json",
        "assets/world/bsp/visual-preview/editor.bin",
        "assets/shaders/bsp_split.wgsl",
        "assets/world/regions/17_22/terrain/edits.json",
        "assets/world/regions/17_22/height.bin",
        "assets/terrain/materials/17_22/mask0.png",
        "content/world/regions/17_22/terrain/height.bin",
        "data/cache/test.glb",
    ] {
        p.put(extra, "private")
    }
    for (dir, c, ext) in [
        ("materials", "b", "json"),
        ("textures", "c", "ktx2"),
        ("meshes", "a", "l2m"),
        ("registry", "b", "json"),
    ] {
        p.put(&format!("assets/{dir}/{}.{ext}", c.repeat(64)), "private")
    }
    let core = [
        "shaders/sky.wgsl",
        "shaders/world_light.wgsl",
        "textures/terrain/diffuse.ktx2",
    ]
    .map(String::from);
    let height = format!("{TERRAIN}height.bin");
    let mut starter = vec![
        height.clone(),
        format!("{TERRAIN}layers.l2t"),
        format!("{TERRAIN}weights.ktx2"),
        LAMPS.to_string(),
        "world/environment/sky.ktx2".into(),
    ];
    starter.sort();
    let streaming =
        ["0_0.l2c", "0_0_lod3.l2c", "manifest.json"].map(|name| format!("{TERRAIN}chunks/{name}"));
    let mut all: Vec<_> = core
        .iter()
        .chain(&starter)
        .chain(&streaming)
        .cloned()
        .collect();
    all.sort();
    for name in &all {
        p.put(&format!("assets/{name}"), name)
    }
    let out = p.path("assets/distribution");
    let publish = |value: &str| {
        let path = format!("assets/{height}");
        p.put(&path, value);
        success(p.run(&["publish", "release"]));
        assert_eq!(fs::read_to_string(p.path(&path)).unwrap(), value);
        parse(&fs::read(out.join("release.json")).unwrap())
    };
    let a = publish("A");
    let b = publish("B");
    assert_eq!(publish("B"), b);
    let c = publish("C");
    assert!(a.get("previous").is_none());
    assert_eq!(a["files"][2]["name"], "snippets/example/inline0.js");
    assert_eq!(b["previous"]["releaseVersion"], a["releaseVersion"]);
    assert_eq!(c["previous"]["releaseVersion"], b["releaseVersion"]);
    assert!(c["previous"].get("previous").is_none());
    for release in [&a, &b, &c] {
        assert_eq!(paths(release), all);
        let groups: Vec<_> = release["manifest"]["packages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| json!([v["required"], v["paths"]]))
            .collect();
        assert_eq!(
            json!(groups),
            json!([[true, core], [true, starter], [false, streaming]])
        );
        let sha = asset(release, &height);
        assert_eq!(hash(&fs::read(blob(&out, sha)).unwrap()), sha);
        for file in release["files"].as_array().unwrap() {
            let path = out
                .join("releases")
                .join(release["releaseVersion"].as_str().unwrap())
                .join(file["name"].as_str().unwrap());
            assert_eq!(hash(&fs::read(path).unwrap()), file["sha256"])
        }
    }

    let verify = || p.run(&["verify", "release"]);
    let pointer = out.join("manifest.json");
    let original = fs::read(&pointer).unwrap();
    let mut changed = parse(&original);
    changed["packages"][1]["required"] = json!(false);
    fs::write(&pointer, changed.to_string()).unwrap();
    rejected(verify(), "Manifest mismatch");
    fs::write(&pointer, original).unwrap();
    for (path, reason) in [
        (blob(&out, asset(&c, &height)), "Damaged asset"),
        (
            out.join("releases")
                .join(c["releaseVersion"].as_str().unwrap())
                .join("l2_bevy_bg.wasm"),
            "Damaged engine file",
        ),
    ] {
        fs::write(path, "X").unwrap();
        rejected(verify(), reason);
        assert_eq!(publish("C"), c);
        success(verify());
    }
    let bsp = "world/regions/17_22/bsp/scene.l2b";
    let shader = "shaders/bsp_split.wgsl";
    p.put(&format!("assets/{bsp}"), "prepared");
    p.put(&format!("assets/{bsp}.tmp"), "private");
    p.put("assets/world/regions/17_22/bsp/draft.json", "private");
    let mut lights = [0; 36];
    lights[..4].copy_from_slice(b"L2E1");
    lights[4] = 1;
    lights[20..24].copy_from_slice(&12f32.to_le_bytes());
    let lamp = format!("assets/{LAMPS}");
    p.put(&lamp, lights);
    p.put(
        "content/Maps/17_22/Lighting/lights.json",
        json!({"schema":1,"source":hash(&lights),"changes":{"0":{"x":-3.5,"radius":24}}})
            .to_string(),
    );
    let d = publish("D");
    let raw = fs::read(blob(&out, asset(&d, LAMPS))).unwrap();
    assert_eq!(raw[8..12], (-3.5f32).to_le_bytes());
    assert_eq!(raw[20..24], 24f32.to_le_bytes());
    assert_eq!(fs::read(p.path(&lamp)).unwrap(), lights);
    all.extend([bsp.to_string(), shader.to_string()]);
    all.sort();
    assert_eq!(paths(&d), all);
    for (i, name) in [shader, bsp].iter().enumerate() {
        assert!(
            d["manifest"]["packages"][i]["paths"]
                .as_array()
                .unwrap()
                .contains(&json!(name))
        )
    }
}
