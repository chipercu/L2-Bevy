use super::*;

fn sources() -> (V, V) {
    let a = json!({"file":"Textures/A.utx","bytes":500,"hash":"a","objects":[{"kind":"texture","classPath":"Engine.Texture","ref":1,"path":"A.Wood","working":16,"runtime":20}],"other":0,"imports":[]});
    let b = json!({"file":"StaticMeshes/B.usx","bytes":500,"hash":"a","objects":[{"kind":"mesh","path":"B.Log","ref":1,"classPath":"Engine.StaticMesh"}],"other":0,"imports":[["a.WOOD","Engine.Texture"]]});
    (a, b)
}
fn plan(packages: V, entries: V) -> V {
    analyze(&json!({"packages":packages,"revision":null,"entries":entries,"free":10})).unwrap()
}

#[test]
fn external_palette_invalidates_verified_image() {
    let (mut a, _) = sources();
    let path = "C.Palettes.P1";
    let file = "Textures/C.utx";
    a["objects"][0]["palette"] = json!(path);
    let state = json!({"a.wood":{"file":a["file"],"ref":1,"hash":"a","classPath":"Engine.Texture","state":"verified","palette":{"file":file,"path":path,"packageHash":"v1"}}});
    let read = |hash: &str| {
        plan(
            json!([a,{"file":file,"hash":hash,"objects":[],"bytes":100}]),
            state.clone(),
        )["packages"][0]
            .clone()
    };
    assert_eq!(read("v1")["verified"], 1);
    assert_eq!(read("v1")["dependencies"], json!([file]));
    assert_eq!(read("v2")["changed"], 1);
    assert_eq!(
        plan(json!([a]), state)["packages"][0]["issues"][0]["reason"],
        "missing"
    );
}

#[test]
fn scope_and_package_collisions() {
    let (mut a, b) = sources();
    let mut copy = a.clone();
    copy["file"] = json!("SysTextures/a.utx");
    let r = plan(
        json!([a,copy,b,{"file":"Z.utx","error":"bad","bytes":10}]),
        json!({}),
    );
    assert_eq!(r["total"]["conflict"], 2);
    assert_eq!(r["packages"][2]["issues"][0]["reason"], "ambiguous");
    assert_eq!(r["unreadable"], 1);
    assert_eq!(r["review"], 4);
    let mut d = a["objects"][0].clone();
    d["id"] = json!("01");
    d["scoped"] = json!("02");
    let mut e = d.clone();
    e["ref"] = json!(2);
    e["scoped"] = json!("03");
    a["objects"] = json!([d, e]);
    let r = plan(json!([a, b]), json!({}));
    assert_eq!(r["total"]["qualified"], 2);
    assert_eq!(r["total"]["conflict"], 0);
    assert_eq!(r["packages"][1]["issues"][0]["reason"], "ambiguous");
    a["objects"] = json!([d, d]);
    assert_eq!(plan(json!([a]), json!({}))["total"]["conflict"], 2);
}

#[test]
fn working_estimate_requires_verified_identity() {
    let (mut a, b) = sources();
    let run = |hash: &str, state: &str| {
        plan(
            json!([a, b]),
            json!({"a.wood":{"file":a["file"],"ref":1,"hash":hash,"classPath":"Engine.Texture","state":state}}),
        )
    };
    assert_eq!(run("a", "verified")["total"]["working"], 0);
    let changed = run("different", "verified");
    assert_eq!(changed["total"]["working"], 16);
    assert_eq!(changed["recheck"], 2);
    let repair = run("a", "repair");
    assert_eq!(repair["total"]["working"], 16);
    assert_eq!(repair["total"]["repair"], 1);
    a["bytes"] = json!(67108865);
    a["objects"][0]["problem"] = json!("unknown format");
    let r = plan(json!([a]), json!({}));
    assert_eq!(r["total"]["working"], 0);
    assert_eq!(r["total"]["unsupported"], 1);
    assert_eq!(r["large"], 1);
}

#[test]
fn typed_cycles_and_mesh_scope() {
    let (mut a, mut b) = sources();
    let mut c = a.clone();
    let mut other = a.clone();
    a["imports"] = json!([["B.Log", "Engine.StaticMesh"], ["C.Bad", "Engine.Texture"]]);
    let r = plan(json!([a, b]), json!({}));
    assert_eq!(r["total"]["working"], 16);
    assert_eq!(r["total"]["runtime"], 20);
    assert_eq!(r["free"], 10);
    assert_eq!(r["issues"], 1);
    assert_eq!(r["review"], 2);
    assert_eq!(r["packages"][1]["dependencies"], json!([a["file"]]));
    a["imports"] = json!([]);
    b["imports"] = json!([["A.Wood", "Engine.Shader"]]);
    assert_eq!(
        plan(json!([a, b]), json!({}))["packages"][1]["issues"][0]["reason"],
        "class"
    );
    c["file"] = json!("Textures/C.utx");
    c["imports"] = json!([["a.wood", "Engine.Texture"]]);
    c["objects"] = json!([{"kind":"material","path":"C.Pine","classPath":"Engine.Shader","ref":1}]);
    b["imports"] = json!([["C.Pine", "Engine.Shader"]]);
    a["imports"] = json!([["B.Log", "Engine.StaticMesh"]]);
    a["objects"]
        .as_array_mut()
        .unwrap()
        .push(json!({"kind":"material","path":"A.Wood","classPath":"Engine.Shader","ref":2}));
    other["file"] = json!("Textures/D.utx");
    other["objects"][0]["path"] = json!("D.Wood");
    let r = plan(json!([b, a, c, other]), json!({}));
    assert_eq!(r["meshes"]["count"], 3);
    assert_eq!(r["meshes"]["working"], 16);
    assert_eq!(r["total"]["working"], 32);
    assert_eq!(r["meshes"]["review"], 3);
    assert_eq!(r["packages"][1]["issues"][0]["count"], 2);
    assert_eq!(r["packages"][2]["issues"], json!([]));
    assert_eq!(r["packages"][2]["meshScope"], true);
    assert!(r["packages"][3].get("meshScope").is_none());
}

#[test]
fn trial_selection() {
    let key = "a".repeat(64);
    let mesh = json!({"file":"StaticMeshes/A.usx","hash":key,"bytes":256,"mesh":1,"dependencies":["Textures/W.utx"]});
    let mat = json!({"file":"Textures/W.utx","hash":"b".repeat(64),"bytes":200,"dependencies":["SysTextures/Y.utx"]});
    let img = json!({"file":"SysTextures/Y.utx","hash":"c".repeat(64),"bytes":200,"dependencies":[mat["file"]]});
    let groups = |p: V, k: V| trial_groups(&json!({"packages":p,"selection":k}));
    let rows = json!([mat, img, mesh]);
    for k in [json!([]), json!([key])] {
        assert_eq!(groups(rows.clone(), k).unwrap(), vec![vec![2, 0, 1]])
    }
    for k in [
        json!([key, key]),
        json!([img["hash"]]),
        json!([mesh["file"]]),
    ] {
        assert!(groups(rows.clone(), k).is_err())
    }
    let mut duplicate = mesh.clone();
    duplicate["file"] = json!("StaticMeshes/B.usx");
    assert!(groups(json!([mesh, duplicate, mat, img]), json!([key])).is_err());
    duplicate["file"] = json!("StaticMeshes/../A.usx");
    duplicate["dependencies"] = json!([]);
    assert!(groups(json!([duplicate]), json!([])).is_err());
    let mut sample:Vec<_>=(0..50).map(|i|json!({"file":format!("StaticMeshes/A{i}.usx"),"hash":format!("{i:064x}"),"bytes":100+i,"mesh":1,"rank":i,"dependencies":if i==1{vec!["Textures/X.utx"]}else{vec![]}})).collect();
    sample.push(json!({"file":"Textures/X.utx","bytes":900,"hash":"f".repeat(64),"rank":50,"dependencies":[]}));
    let selected = |v: &[V]| {
        groups(json!(v), json!([]))
            .unwrap()
            .into_iter()
            .map(|g| g.into_iter().map(|i| v[i].clone()).collect::<Vec<_>>())
            .collect::<Vec<_>>()
    };
    let a = selected(&sample);
    sample.reverse();
    assert_eq!(a, selected(&sample));
    assert!(a.len() <= 16 && a.iter().any(|g| g[0]["file"] == "StaticMeshes/A1.usx"));
}
