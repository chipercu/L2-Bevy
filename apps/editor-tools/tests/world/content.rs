use super::*;
const TREE: &str = "content/.registry/tree.json";
const A: &str = "1111111111111111";
const B: &str = "2222222222222222";
const MAT: &str = "content/Materials/Town/Road/Floor.material.json";
fn fixture() -> (Project, V, V, String) {
    let p = Project::new();
    let (_, mut s) = surface(&p, 4, &[57; 64]);
    s.as_object_mut().unwrap().remove("levels");
    let a = json!({"kind":"texture","id":A,"file":"Textures/Town.utx","path":"Town.Road.Stone","links":[],"dependencies":[],"surface":s});
    let b = json!({"kind":"material","id":B,"file":a["file"],"path":"Town.Road.Floor","links":[{"path":a["path"],"targetId":A}],"dependencies":[A]});
    let rev = p.publish("test", json!([a, b]), json!({}));
    (p, a, b, rev)
}
fn parse(data: Vec<u8>) -> V {
    serde_json::from_slice(&data).unwrap()
}
fn publish(p: &Project, name: &str, records: V, outputs: V) -> String {
    let current = &parse(p.read(INDEX))["current"];
    let bytes = ok(p.run(
        &["--publish-collection"],
        json!([current, name, outputs, records, {}])
            .to_string()
            .as_bytes(),
    ));
    String::from_utf8(bytes).unwrap().trim().to_owned()
}
fn catalog(p: &Project) -> Output {
    p.run(&["--read-assets", "editor-models", "current"], &[])
}
fn request(p: &Project, change: V, initial: bool) -> Output {
    let doc = json!({"layoutRequest":true,"change":change,"pending":null,"animationsOnly":false,"initial":initial});
    p.run(&["--sync-content"], doc.to_string().as_bytes())
}
fn sync(p: &Project, change: V) -> V {
    ok(request(p, change, false));
    parse(p.read(TREE))
}
fn row<'a>(doc: &'a V, id: &str) -> &'a V {
    doc["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap()
}

#[test]
fn immutable_references_and_stale_edits() {
    let (p, _, _, current) = fixture();
    let before = sync(&p, V::Null);
    let r = row(&before, A);
    assert_eq!(r["dir"], "Textures/Town/Road");
    assert_eq!(r["name"], "Stone");
    assert_eq!(r["ext"], ".ktx2");
    let mut edit =
        json!({"id":A,"dir":"Textures/Другая","name":"Камень","generation":before["generation"]});
    let next = sync(&p, edit.clone());
    fails(request(&p, edit.clone(), false), "изменился");
    assert_eq!(sync(&p, V::Null), next);
    let view = parse(ok(catalog(&p)));
    assert_eq!(view["registry"]["assets"][1]["dependencies"], json!([A]));
    assert_eq!(view["current"], current);
    let file = "content/Textures/Другая/Камень.ktx2";
    assert!(p.0.join(file).exists());
    assert!(!p.0.join("content/Textures/Town/Road/Stone.ktx2").exists());
    p.put(file, "external edit");
    edit["generation"] = next["generation"].clone();
    edit["name"] = json!("x");
    fails(request(&p, edit, false), "изменён");
    assert_eq!(p.read(file), b"external edit");
    assert_eq!(parse(p.read(TREE)), next);
    assert_eq!(parse(p.read(INDEX))["current"], current);
    assert_eq!(parse(p.read(MAT))["id"], B);
}
#[test]
fn typed_layout_and_recovery() {
    let (p, a, b, _) = fixture();
    let mesh = json!({"kind":"mesh","id":"3".repeat(16),"file":"StaticMeshes/Town.usx","path":"Town.Road.Box","links":[],"dependencies":[]});
    let mut other = mesh.clone();
    other["id"] = json!("4".repeat(16));
    other["file"] = a["file"].clone();
    let mut ui = a.clone();
    ui["id"] = json!("5".repeat(16));
    ui["file"] = json!("SysTextures/UI.utx");
    ui["path"] = json!("UI.Icon");
    let mut embedded = a.clone();
    embedded["id"] = json!("6".repeat(16));
    embedded["file"] = mesh["file"].clone();
    publish(
        &p,
        "test",
        json!([a, b, mesh, other, ui, embedded]),
        json!({}),
    );
    let doc = sync(&p, V::Null);
    for (id, dir, name) in [
        ("4", "StaticMeshes/Town/Road", "Box (UTX)"),
        ("6", "Textures/Town/Road", "Stone (USX)"),
        ("5", "Textures/UI", "Icon"),
    ] {
        let r = row(&doc, &id.repeat(16));
        assert_eq!(r["dir"], dir);
        assert_eq!(r["name"], name);
    }
    let mut manual = sync(
        &p,
        json!({"id":A,"generation":doc["generation"],"dir":"Textures/Custom","name":"Stone"}),
    );
    let old = manual["rows"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["id"] == B)
        .unwrap();
    let sha = old["sha"].clone();
    old["dir"] = json!("Textures/Town/Road");
    let legacy = p.0.join("content/Textures/Town/Road/Floor.material.json");
    fs::rename(p.0.join(MAT), &legacy).unwrap();
    manual.as_object_mut().unwrap().remove("layout");
    p.put(TREE, manual.to_string());
    p.put(MAT, "unmanaged");
    fails(request(&p, V::Null, true), "уже есть");
    assert!(legacy.exists());
    assert_eq!(parse(p.read(TREE)), manual);
    fs::remove_file(p.0.join(MAT)).unwrap();
    ok(request(&p, V::Null, true));
    let moved = parse(p.read(TREE));
    assert!(!legacy.exists());
    assert_eq!(parse(p.read(MAT))["dependencies"][0], A);
    assert_eq!(row(&moved, A)["dir"], "Textures/Custom");
    assert_eq!(row(&moved, B)["sha"], sha);
    ok(request(&p, V::Null, true));
    assert_eq!(parse(p.read(TREE)), moved);
    assert_eq!(sync(&p, V::Null), moved);
}

#[test]
fn names_and_unmanaged_files() {
    let (p, a, b, _) = fixture();
    let mut c = a.clone();
    c["id"] = json!("3".repeat(16));
    c["path"] = json!("Town.Road.STONE");
    publish(&p, "test", json!([a, b, c]), json!({}));
    let doc = sync(&p, V::Null);
    let name = |i: usize| doc["rows"][i]["name"].as_str().unwrap().to_lowercase();
    assert_ne!(name(0), name(2));
    let reject = |dir: &str, name: &str| {
        let req = json!({"generation":doc["generation"],"id":A,"dir":dir,"name":name});
        assert!(!request(&p, req, false).status.success(), "{dir}/{name}");
    };
    for name in [
        "..",
        "aux",
        "bad.",
        "x:",
        "NUL.txt",
        "a/b",
        "a\\b",
        ".registry",
        "a\n",
    ] {
        reject("Textures", name)
    }
    for dir in [
        "Maps",
        "../Textures",
        "Textures/..",
        "Textures//a",
        ".registry",
        "C:/other",
    ] {
        reject(dir, "test")
    }
    let file = "content/Textures/own.ktx2";
    p.put(file, "existing");
    reject("Textures", "own");
    assert_eq!(p.read(file), b"existing");
    assert_eq!(parse(p.read(TREE)), doc);
}
#[test]
fn migration_conflict_backup_and_retry() {
    let (p, _, _, current) = fixture();
    let dir = p.0.join("content");
    let db = dir.join(".registry");
    for e in fs::read_dir(&db).unwrap() {
        let e = e.unwrap();
        fs::rename(e.path(), dir.join(e.file_name())).unwrap()
    }
    fs::remove_dir(db).unwrap();
    let old = "content/world/regions/17_22/bsp/draft.json";
    let dest = "content/Maps/17_22/BSP/draft.json";
    p.put(old, "test");
    p.put(dest, "other");
    assert!(!p.run(&["--migrate-content"], &[]).status.success());
    assert_eq!(p.read(dest), b"other");
    assert_eq!(p.read(old), b"test");
    fs::remove_file(p.0.join(dest)).unwrap();
    let result = parse(p.cmd("--migrate-content"));
    assert_eq!(result["current"], current);
    assert_eq!(result["assets"], 2);
    assert_eq!(p.read(dest), b"test");
    assert!(
        Path::new(result["backup"].as_str().unwrap())
            .join("registry.json")
            .is_file()
    );
    assert_eq!(parse(p.cmd("--migrate-content"))["migrated"], false);
}
#[test]
fn damaged_and_missing_builds() {
    let (p, _, _, current) = fixture();
    let version = format!("content/.registry/versions/{current}.json");
    let meta = parse(p.read(&version));
    let build = meta["build"].as_str().unwrap();
    let file = format!("assets/registry/{build}.json");
    p.put(&file, "damaged");
    fails(catalog(&p), "SHA-256");
    fs::remove_file(p.0.join(file)).unwrap();
    assert_eq!(parse(ok(catalog(&p)))["revision"], current);
    fails(
        p.run(&["--read-assets", "editor-models", &"f".repeat(64)], &[]),
        "Нет такой версии",
    );
    p.put(&version, "damaged");
    fails(catalog(&p), "SHA-256");
}
#[test]
fn damaged_payload_requires_repair() {
    let (p, mut a, _, _) = fixture();
    let d = a["surface"]["digest"].as_str().unwrap();
    let file = format!("content/.registry/textures/{d}-4x4-1.ktx2");
    let bytes = p.read(&file);
    let sha = hash(&bytes).unwrap();
    a["classPath"] = json!("Engine.Texture");
    a["ref"] = json!(1);
    a["packageHash"] = json!("b".repeat(64));
    let revision = publish(
        &p,
        "test",
        json!([a]),
        json!({(A):{"sha256":sha,"bytes":bytes.len(),"file":format!("textures/{sha}.ktx2")}}),
    );
    assert_eq!(sync(&p, V::Null), sync(&p, V::Null));
    a["working"] = json!(64);
    a["runtime"] = json!(72);
    let request = json!({"revision":revision,"packages":[{"file":a["file"],"bytes":128,"hash":a["packageHash"],"objects":[a]}]});
    let plan =
        || parse(ok(p.run(&["--import-plan"], request.to_string().as_bytes())))["total"].clone();
    assert_eq!(plan()["verified"], 1);
    p.put(&file, "invalid");
    assert_eq!(plan()["repair"], 1);
    assert_eq!(plan()["working"], 64);
}

#[test]
fn source_material_edits_preserve_slot_overrides() {
    let (p, a, mut b, _) = fixture();
    b["packageHash"] = json!("a".repeat(64));
    b["ref"] = json!(12);
    let id = "5".repeat(16);
    let links = [1, 2].map(|slot| json!({"slot":slot,"targetId":B,"path":b["path"]}));
    let mesh = json!({"kind":"mesh","id":id,"path":"Town.Lamp","file":"StaticMeshes/Town.usx","links":links,"dependencies":[B]});
    let rev = publish(&p, "test", json!([a, b, mesh]), json!({}));
    sync(&p, V::Null);
    let original = p.read(MAT);
    let graph = json!({"schema":1,"name":"Floor","size":256,"sourceId":B,"nodes":[{"type":"color","id":1,"x":48,"y":96,"values":["#38cbb0",1],"inputs":[]},{"type":"output","id":2,"x":354,"y":96,"values":[],"inputs":[1,null]}]});
    let source = json!({"id":B,"hash":b["packageHash"],"ref":12});
    let mut payload = json!({"source":source,"graph":graph,"id":B,"revision":0});
    let post = |op: &str, data: &V| {
        p.run(
            &[
                "--material-file",
                op,
                "70481c44-c498-4d13-b020-aaba88774fc3",
            ],
            data.to_string().as_bytes(),
        )
    };
    let library = || parse(ok(p.run(&["--material-file", "library", "-"], &[])));
    let state = || {
        parse(ok(p.run(
            &["--material-file", "state", "-"],
            include_bytes!("../../../../scripts/terrain-reference.json"),
        )))
    };
    let slot = format!("m:{id}:1");
    let other = format!("m:{id}:2");
    let mut bad = payload.clone();
    bad["source"]["hash"] = json!("0".repeat(64));
    assert!(!post("editor-save", &bad).status.success());
    let result = parse(ok(post("editor-save", &payload)));
    assert_eq!(parse(p.read(MAT))["edit"]["graph"], graph);
    assert_eq!(result["targets"][&slot]["id"], B);
    assert_eq!(parse(p.read(TREE))["rows"].as_array().unwrap().len(), 3);
    assert_eq!(parse(ok(catalog(&p)))["revision"], rev);
    assert_eq!(library()["materials"].as_array().unwrap().len(), 1);
    fails(post("editor-save", &payload), "Библиотека изменилась");
    assert_eq!(state()["targets"][&other]["id"], B);
    payload["revision"] = json!(1);
    ok(post("editor-save", &payload));
    assert_eq!(library()["materials"].as_array().unwrap().len(), 1);
    let copy = parse(ok(post(
        "editor-save",
        &json!({"graph":graph,"id":null,"revision":2}),
    )));
    let custom = &copy["selected"];
    assert_ne!(custom, B);
    ok(post(
        "editor-assign",
        &json!({"id":custom,"target":slot,"revision":3}),
    ));
    assert_eq!(state()["targets"][&slot]["id"], *custom);
    let current = p.read(MAT);
    p.put(MAT, "outside change");
    let revert = || {
        post(
            "editor-revert",
            &json!({"source":source,"id":B,"revision":4}),
        )
    };
    assert!(!revert().status.success());
    assert_eq!(library()["revision"], 4);
    p.put(MAT, current);
    ok(revert());
    let restored = state();
    assert_eq!(restored["targets"][&slot]["id"], *custom);
    assert!(restored["targets"].get(&other).is_none());
    assert_eq!(p.read(MAT), original);
}

#[test]
fn stale_trial_leaves_working_directory_unchanged() {
    let p = Project::new();
    for name in ["a.rgba.zst", "b.rgba", "c.glb", "d.l2m", "e.ktx2", "f.json"] {
        p.put(name, "input");
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_asset-index"))
        .arg("--trial")
        .current_dir(&p.0)
        .env("L2_EDITOR_IMPORT_ROOT", &p.0)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"{}").unwrap();
    fails(child.wait_with_output().unwrap(), "Источник");
    assert_eq!(p.0.read_dir().unwrap().count(), 6);
}

#[test]
#[ignore = "requires staged editor server"]
fn restart_preserves_names_and_texture_identity() {
    let (p, a, _, rev) = fixture();
    let mut other = a.clone();
    other["id"] = json!("4".repeat(16));
    other["path"] = json!("Town.Test.Brick");
    let current = publish(&p, "extra", json!([other]), json!({}));
    assert_ne!(current, rev);
    let s = plan::Server::start(&p.0);
    let status = s.api("status", None, &[], 200);
    let save = |request: &V, code| {
        s.bytes(
            "content",
            Some((status["token"].as_str().unwrap(), "")),
            request.to_string().as_bytes(),
            code,
        )
    };
    let before = s.api("content.json", None, &[], 200);
    let mut change = json!({"action":"move","id":A,"dir":"Textures/Town/NewGroup","name":"Walk","generation":before["generation"]});
    let doc = parse(save(&change, 200));
    save(&change, 409);
    change["id"] = other["id"].clone();
    change["generation"] = doc["generation"].clone();
    save(&change, 409);
    drop(s);
    let s = plan::Server::start(&p.0);
    let restored = s.api("content.json", None, &[], 200);
    assert_eq!(row(&restored, A)["name"], "Walk");
    assert_eq!(restored["current"], current);
    let get = |route: &str, code| s.bytes(route, None, &[], code);
    get(&format!("texture/{A}/{}", "0".repeat(64)), 409);
    let digest = a["surface"]["digest"].as_str().unwrap();
    assert_eq!(get(&format!("texture/{A}/{digest}"), 200), vec![57; 64]);
    assert_eq!(get(&format!("swatch/{A}"), 200)[14], 57);
    get(&format!("swatch/{}?file=tree.json", "4".repeat(16)), 404);
}

#[test]
fn animation_rejects_stale_edits_and_incompatible_frames() {
    let p = Project::new();
    let mut records = Vec::new();
    for i in 1..=3u8 {
        let w = if i == 3 { 4 } else { 2 };
        let raw = vec![i; w as usize * 8];
        let d = hash(&raw).unwrap();
        p.put(
            &format!("content/.registry/textures/{d}-{w}x2-1.ktx2"),
            codec([0, w, 2, 1, 1, 0], &raw),
        );
        records.push(json!({"id":i.to_string().repeat(16),"path":format!("Town.Flame{i}"),"kind":"texture","file":"Textures/Town.utx","links":[],"dependencies":[],"surface":{"width":w,"height":2,"levels":1,"type":"texture","digest":d}}));
    }
    p.publish("staticMesh", json!(records), json!({}));
    sync(&p, V::Null);
    let save = |revision: u32, id: &V, frames: V, fps: u32| {
        let input = json!({"revision":revision,"id":id,"clip":{"frames":frames,"fps":fps,"name":"Flame","loop":true,"loopStart":0}});
        p.run(
            &[
                "--material-file",
                "editor-animation",
                "58adf4d9-3acf-41e2-bd36-059fa4457502",
            ],
            input.to_string().as_bytes(),
        )
    };
    let saved = parse(ok(save(0, &V::Null, json!([A, B]), 20)));
    let id = &saved["clipId"];
    let file = "content/Textures/Town/Flame.anim.json";
    assert!(id.is_string());
    assert_eq!(parse(p.read(file))["id"], *id);
    fails(save(0, id, json!([A, B]), 20), "Библиотека изменилась");
    assert!(!save(1, id, json!([A, "3".repeat(16)]), 20).status.success());
    ok(save(1, id, json!([B, A]), 8));
    let library = || parse(ok(p.run(&["--material-file", "library", "-"], &[])));
    assert_eq!(library()["animations"][0]["frames"], json!([B, A]));
    let graph = parse(ok(p.run(
        &[
            "--material-file",
            "editor-asset",
            "58adf4d9-3acf-41e2-bd36-059fa4457502",
        ],
        json!({"animation":id}).to_string().as_bytes(),
    )));
    assert_eq!(graph["fps"], 8);
    assert_eq!(graph["frames"].as_array().unwrap().len(), 2);
    p.put(file, "outside change");
    assert!(!save(2, id, json!([B, A]), 15).status.success());
    assert_eq!(library()["revision"], 2);
}
