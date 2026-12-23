use l2_assets::hash;
use serde_json::{Value as V, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

const INDEX: &str = "content/.registry/registry.json";
const MAPS: [&str; 2] = ["17_22", "17_23"];
struct Project(PathBuf);
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Project {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "l2-world-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn put(&self, name: &str, data: impl AsRef<[u8]>) {
        let file = self.0.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, data).unwrap()
    }
    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.0.join(name)).unwrap()
    }
    fn run(&self, args: &[&str], input: &[u8]) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_asset-index"))
            .args(args)
            .current_dir(&self.0)
            .env_remove("L2_EDITOR_IMPORT_ROOT")
            .env("PATH", "")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        child.wait_with_output().unwrap()
    }
    fn cmd(&self, op: &str) -> Vec<u8> {
        ok(self.run(&[op], &[]))
    }
    fn publish(&self, name: &str, assets: V, report: V) -> String {
        let bytes = ok(self.run(
            &["--publish-collection"],
            json!([null, name, {}, assets, report])
                .to_string()
                .as_bytes(),
        ));
        String::from_utf8(bytes).unwrap().trim().to_owned()
    }
    fn clean(&self) {
        assert!(self.0.join("temp").read_dir().unwrap().next().is_none());
        assert!(!self.0.join("data").exists());
    }
    fn settings(&self, source: &Path) {
        self.put(
            ".local/editor-settings.ini",
            format!("[sources]\nroot={}\n", source.display()),
        )
    }
    fn heights(&self) {
        let regions = MAPS.map(|id| {
            self.put(&height(id), id);
            json!({"id":id,"heightHash":hash(id.as_bytes()).unwrap()})
        });
        self.put(
            "content/Maps/placements.json",
            json!({"regions":regions}).to_string(),
        )
    }
}
fn height(id: &str) -> String {
    format!("content/Maps/{id}/Terrain/height.bin")
}
fn ok(out: Output) -> Vec<u8> {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}
fn fails(out: Output, msg: &str) {
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && err.contains(msg),
        "expected {msg}, got {err}"
    );
}
#[test]
fn both_heights_verified_before_write() {
    let p = Project::new();
    p.heights();
    fails(p.run(&["--export-world"], &[]), "клиент");
    p.put(&height("17_23"), "bad");
    fails(p.run(&["--build-heights"], &[]), "17_23");
    assert!(!p.0.join("assets").exists());
    p.put(&height("17_23"), "17_23");
    p.cmd("--build-heights");
    for id in MAPS {
        assert_eq!(
            p.read(&format!("assets/world/regions/{id}/terrain/height.bin")),
            id.as_bytes()
        )
    }
    assert!(!p.0.join("data").exists());
}
#[test]
fn missing_source_never_uses_game_files() {
    let p = Project::new();
    p.settings(&p.0);
    p.put("assets/world/regions/17_22/terrain/height.bin", "obsolete");
    p.put(&height("17_22"), "editor");
    assert!(!p.run(&["--export-world"], &[]).status.success());
    assert_eq!(p.read(&height("17_22")), b"editor");
    p.clean()
}
#[test]
fn restore_preserves_working_revision() {
    let p = Project::new();
    let rev = p.publish("staticMesh", json!([]), json!({"models":[]}));
    let before = p.read(INDEX);
    fs::rename(p.0.join("assets"), p.0.join("previous")).unwrap();
    let build = String::from_utf8(p.cmd("--restore-library")).unwrap();
    assert_eq!(p.read(INDEX), before);
    assert_eq!(
        serde_json::from_slice::<V>(&before).unwrap()["current"],
        rev
    );
    let path = format!("registry/{}.json", build.trim());
    assert_eq!(
        p.read(&format!("assets/{path}")),
        p.read(&format!("previous/{path}"))
    );
    assert!(!p.0.join("data").exists())
}
#[test]
fn manifest_mismatch_does_not_activate() {
    let p = Project::new();
    let version=json!({"schema":1,"assets":[],"imports":{"staticMesh":{"models":[]}},"build":hash(b"other build").unwrap()}).to_string();
    let current = hash(version.as_bytes()).unwrap();
    let index = json!({"schema":1,"current":current,"versions":[current]}).to_string();
    p.put(
        &format!("content/.registry/versions/{current}.json"),
        version,
    );
    p.put(INDEX, &index);
    fails(p.run(&["--restore-library"], &[]), "manifest differs");
    assert_eq!(p.read(INDEX), index.as_bytes());
    assert!(!p.0.join("assets/registry").exists());
}

fn original(required: &[&str]) -> Option<PathBuf> {
    let config = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.local/editor-settings.ini");
    let path = std::env::var_os("L2_ARCHIVE_CLIENT")
        .map(PathBuf::from)
        .or_else(|| {
            l2_editor_tools::settings(&config)
                .unwrap()
                .0
                .first()
                .map(PathBuf::from)
        });
    if let Some(root) = &path {
        for file in required {
            if !root.join(file).try_exists().unwrap() {
                assert!(
                    std::env::var_os("L2_ARCHIVE_CLIENT").is_none(),
                    "missing {file} in L2_ARCHIVE_CLIENT"
                );
                eprintln!("Skipping original comparison: missing {file}");
                return None;
            }
        }
    }
    if path.is_none() {
        eprintln!("Original client not configured");
    }
    path
}
fn package(root: &Path, name: &str) -> Vec<u8> {
    l2_export::catalog::package(&root.join(name)).unwrap().1
}
fn framed(packages: &[&[u8]]) -> Vec<u8> {
    let mut out = vec![];
    for data in packages {
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(*data)
    }
    out
}
// Legacy reference digests from 129b271 (Salvation 17_22, 17_23).
#[test]
fn original_heights_and_rollback() {
    let Some(root) = original(&[
        "Maps/17_22.unr",
        "Maps/17_23.unr",
        "Maps/SkyLevel.unr",
        "Textures/T_17_22.utx",
        "Textures/T_17_23.utx",
    ]) else {
        return;
    };
    let p = Project::new();
    p.settings(&root);
    let map = package(&root, "Maps/17_22.unr");
    let wrong = package(&root, "Textures/T_17_23.utx");
    let input = framed(&[&map, &wrong]);
    for (region, error) in [("17_22", "height texture"), ("17_23", "region mismatch")] {
        fails(p.run(&["--export-height", region], &input), error);
    }
    let hashes = [
        "ce147981a3d48419745b130a4a4ce305a8e143f739db53dc6480d7166d146cb3",
        "3f7906121854f5abea3f4809d66c1734ba6d6065b3324db53983d4bbfadd015d",
    ];
    let placements = |second: &str| {
        p.put("content/Maps/placements.json",json!({"regions":[{"id":MAPS[0],"heightHash":hashes[0]},{"id":MAPS[1],"heightHash":second}]}).to_string())
    };
    p.put(&height(MAPS[0]), "original");
    placements(&"0".repeat(64));
    fails(p.run(&["--export-world"], &[]), "17_23");
    assert_eq!(p.read(&height(MAPS[0])), b"original");
    p.clean();
    placements(hashes[1]);
    p.cmd("--export-world");
    for (id, digest) in MAPS.into_iter().zip(hashes) {
        assert_eq!(hash(&p.read(&height(id))).unwrap(), digest)
    }
    p.clean();
}
#[test]
fn original_environment_and_level_order() {
    let Some(root) = original(&["Maps/17_22.unr", "Maps/17_23.unr", "Maps/SkyLevel.unr"]) else {
        return;
    };
    let p = Project::new();
    p.settings(&root);
    let [sky, a, b] =
        ["SkyLevel", "17_22", "17_23"].map(|id| package(&root, &format!("Maps/{id}.unr")));
    for (map, digest) in [
        (
            &a,
            "29c23226996c521d153a12d54b47ff6f00feebf22015ece70548095cc1749046",
        ),
        (
            &b,
            "4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945",
        ),
    ] {
        let lamps: V =
            serde_json::from_slice(&ok(p.run(&["--level-lamps"], &framed(&[map])))).unwrap();
        assert_eq!(hash(&serde_json::to_vec(&lamps).unwrap()).unwrap(), digest);
    }
    let export = |first: &[u8], left: &[u8], right: &[u8]| {
        p.run(&["--export-environment"], &framed(&[first, left, right]))
    };
    let expected = ok(export(&sky, &a, &b));
    assert_eq!(
        hash(&expected).unwrap(),
        "288fe0fe33d4e8c4cb28eec584f6e84f38e21b17852ec3383f54fb996b7763f0"
    );
    fails(export(&a, &a, &b), "SkyLevel");
    fails(export(&sky, &b, &a), "region mismatch");
    p.put("content/Maps/placements.json", "unrelated");
    assert_eq!(
        serde_json::from_slice::<V>(&p.cmd("--export-environment-content")).unwrap(),
        json!(["environment.json"])
    );
    assert_eq!(p.read("content/Maps/environment.json"), expected);
    p.clean();
}

fn codec(header: [u32; 6], data: &[u8]) -> Vec<u8> {
    let mut input: Vec<_> = header.into_iter().flat_map(u32::to_le_bytes).collect();
    input.extend(data);
    l2_textures::stream::process(&input).unwrap()
}
fn surface(p: &Project, w: u32, pixels: &[u8]) -> (String, V) {
    let d = hash(pixels).unwrap();
    let name = format!("content/.registry/textures/{d}-{w}x{w}-1.ktx2");
    p.put(&name, codec([0, w, w, 1, 1, 0], pixels));
    (name, json!({"width":w,"height":w,"levels":1,"digest":d}))
}
fn record(i: usize, name: &str, s: &V) -> V {
    json!({"id":format!("{:016x}",i+1),"path":name,"kind":"texture","surface":s,"links":[],"dependencies":[]})
}
#[test]
fn corrupt_sky_preserves_all_outputs() {
    let p = Project::new();
    let mut data = vec![];
    let mut records = vec![];
    let mut last = String::new();
    for (i, name) in [
        "Textures.WhiteCloud",
        "Textures.Cloud_Final04",
        "Textures.StarField_largeStar02",
        "moon.Default_Moon",
    ]
    .iter()
    .enumerate()
    {
        let pixels = vec![32 + i as u8; 512 * 512 * 4];
        let (file, s) = surface(&p, 512, &pixels);
        last = file;
        data.extend(codec([1, 512, 512, 1, 1, 0], &pixels));
        records.push(record(i, &format!("L2_Skies.{name}"), &s));
    }
    p.publish("sky", json!(records), json!({}));
    p.heights();
    let row = "-81820 147756 200 15 140 25 100 1 3 80 0";
    p.put(
        "content/Maps/environment.json",
        json!({"schema":1,"maps":MAPS,"rows":[row]}).to_string(),
    );
    let files: Vec<String> = serde_json::from_slice(&p.cmd("--build-world")).unwrap();
    assert_eq!(files.len(), 4);
    assert_eq!(
        p.read("assets/world/environment/lights.l2e"),
        ok(p.run(&["--environment"], row.as_bytes()))
    );
    assert!(p.read("assets/world/environment/sky.ktx2") == codec([0, 512, 512, 10, 4, 16], &data));
    p.put(&files[0], "previous");
    p.put(&last, "broken");
    let snapshot = || files.iter().map(|f| p.read(f)).collect::<Vec<_>>();
    let before = snapshot();
    fails(p.run(&["--build-world"], &[]), "KTX2");
    assert!(before == snapshot());
    p.clean();
}

fn reference() -> V {
    serde_json::from_str(include_str!("../../../scripts/terrain-reference.json")).unwrap()
}
#[test]
fn authored_matrices_checked_before_output() {
    let p = Project::new();
    for (region, rows) in reference().as_object().unwrap() {
        let mut layers = vec![];
        for row in rows.as_array().unwrap() {
            let mut matrix = json!({});
            for (i, key) in ["XPlane", "YPlane", "ZPlane", "WPlane"].iter().enumerate() {
                matrix[*key] = json!({"X":row["u"][i],"Y":row["v"][i]});
            }
            layers
                .push(json!({"Texture":row["ref"],"AlphaMap":row["mask"],"TerrainMatrix":matrix}));
        }
        if region == "17_23" {
            let x = &mut layers[0]["TerrainMatrix"]["XPlane"]["X"];
            *x = json!(x.as_f64().unwrap() + 0.001);
        }
        p.put(
            &format!("ref/source/Maps/{region}/terrain-layers.json"),
            json!([{"layers":layers}]).to_string(),
        );
    }
    fails(
        p.run(&["--build-terrain", "ref", "out"], &[]),
        "Matrix changed 17_23",
    );
    assert!(!p.0.join("out").exists());
}

fn terrain_project(duplicate: bool) -> Project {
    let p = Project::new();
    let (_, s) = surface(&p, 256, &vec![18; 256 * 256 * 4]);
    let mut records = vec![];
    let mut count = 0;
    for rows in reference().as_object().unwrap().values() {
        for row in rows.as_array().unwrap() {
            count += 1;
            let name = row["ref"].as_str().unwrap();
            if !records.iter().any(|r: &V| r["path"] == name) {
                records.push(record(records.len(), name, &s));
            }
        }
    }
    assert_eq!(count, 14);
    if duplicate {
        let name = records[0]["path"].as_str().unwrap().to_lowercase();
        records.push(record(records.len(), &name, &s));
    }
    p.publish("terrain", json!(records), json!({}));
    p
}
fn u32_at(bytes: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap())
}
fn preview(p: &Project, args: V, data: &[u8], status: u32) -> Vec<u8> {
    let header = json!({"op":"terrain","args":args,"length":data.len()}).to_string();
    let mut input = framed(&[header.as_bytes()]);
    input.extend(data);
    let out = ok(p.run(&["--editor-operations"], &input));
    assert_eq!(&out[..4], b"L2OP");
    assert_eq!(
        u32_at(&out, 4),
        status,
        "{}",
        String::from_utf8_lossy(&out[12..out.len().min(230)])
    );
    assert_eq!(u32_at(&out, 8) as usize, out.len() - 12);
    out[12..].to_vec()
}
#[test]
fn terrain_slots_require_unambiguous_sources() {
    let p = terrain_project(true);
    let err = preview(&p, json!({}), &[], 422);
    assert!(String::from_utf8_lossy(&err).contains("ambiguous"));
    let p = terrain_project(false);
    for slot in ["t:17_22:8", "t:17_23:6", "t:17_22:-1", "t:17_22:01"] {
        preview(&p, json!({"slot":slot,"sample":{}}), &[], 422);
    }
}

#[test]
fn terrain_override_is_local_and_preserves_animation() {
    let p = terrain_project(false);
    let pixels = vec![72; 512 * 512 * 4];
    let tile = codec([0, 512, 512, 1, 1, 0], &pixels);
    let read = |path: &str, bytes: &[u8], mut sample: V, status| {
        sample["digest"] = json!(hash(bytes).unwrap());
        preview(
            &p,
            json!({"path":path,"slot":"t:17_22:0","sample":sample,"split":bytes.len()}),
            bytes,
            status,
        )
    };
    let a = "world/regions/17_22/terrain/layers.l2t";
    let b = "world/regions/17_23/terrain/layers.l2t";
    let first = read(a, &tile, json!({}), 200);
    let second = read(b, &tile, json!({}), 200);
    assert_eq!(&first[..4], b"L2T2");
    assert_eq!(&second[..4], b"L2T1");
    assert_ne!(u32_at(&first, 20), u32_at(&second, 40));
    let palette = read("textures/terrain/diffuse.ktx2", &tile, json!({}), 200);
    assert_eq!(u32_at(&palette, 32), 10);
    for bad in [json!({"normal":"map"}), json!({"layers":[-4,1,2,0]})] {
        read(a, &tile, bad, 422);
    }
    let frames = [35, 78].map(|v| codec([1, 8, 8, 1, 1, 0], &[v; 256]));
    let animated = codec([0, 8, 8, 4, 2, 16], &frames.concat());
    let layers = l2_textures::ktx2::terrain_frames(&animated, 2).unwrap();
    assert_eq!([layers[0], layers[256]], [35, 78]);
    assert!(l2_textures::ktx2::terrain_frames(&animated, 1).is_err());
    let desc = read(
        a,
        &animated,
        json!({"animation":{"count":2,"loopStart":0,"fps":12}}),
        200,
    );
    assert_eq!(
        [40, 48].map(|i| f32::from_bits(u32_at(&desc, i))),
        [12., 2.]
    );
    assert_eq!(
        f32::from_bits(u32_at(&desc, 36)),
        reference()["17_22"][0]["v"][3].as_f64().unwrap() as f32
    );
}

#[path = "world/content.rs"]
mod content;

#[path = "world/plan.rs"]
mod plan;

#[test]
fn usx_batch_preserves_good_models_around_damaged_uv0() {
    for (stem, bad, expected) in [
        (
            "FX_E_S",
            32,
            "f35de0cf513c389e9fed3ef54bb9cf1426a186d71099be49a48351cb0102076d",
        ),
        (
            "Steel_castle_Ctower_S",
            4,
            "e9cd5ad6d2733bbf84c0ed94665a4754822da1f004e5db00be05823eadc1f720",
        ),
    ] {
        let file = format!("{stem}.usx");
        let relative = format!("StaticMeshes/{file}");
        let Some(root) = original(&[&relative]) else {
            continue;
        };
        let (digest, data, _) = l2_export::catalog::package(&root.join(relative)).unwrap();
        if digest != expected {
            eprintln!("Skipping different revision of {file}");
            continue;
        }
        let (good, path) = l2_ue2::inventory::meshes(&data, stem)
            .unwrap()
            .into_iter()
            .find(|(id, _)| *id != bad)
            .unwrap();
        let mut input = (data.len() as u32).to_le_bytes().to_vec();
        input.extend(3u32.to_le_bytes());
        input.extend(data);
        for id in [good, bad, good] {
            input.extend(id.to_le_bytes())
        }
        let mut bytes = vec![];
        l2_export::usx::export(&file, &digest, &input[..], &mut bytes).unwrap();
        let mut rest = &bytes[..];
        let mut previous = None;
        for status in [0, 2, 0] {
            assert_eq!(rest[0], status, "{file}");
            let start = 9 + u32_at(rest, 1) as usize;
            let end = start + u32_at(rest, 5) as usize;
            let payload = &rest[start..end];
            rest = &rest[end..];
            if status == 2 {
                assert!(String::from_utf8_lossy(payload).contains("non-finite UV"));
                continue;
            }
            assert_eq!(&payload[..4], b"glTF");
            assert_eq!(u32_at(payload, 8) as usize, payload.len());
            let doc: V =
                serde_json::from_slice(&payload[20..20 + u32_at(payload, 12) as usize]).unwrap();
            let source = &doc["meshes"][0]["extras"]["source"];
            assert_eq!(source["packageHash"], digest);
            assert_eq!(source["ref"], good);
            assert_eq!(source["path"], path);
            if let Some(first) = previous {
                assert!(first == payload)
            }
            previous = Some(payload);
        }
        assert!(rest.is_empty());
    }
}
