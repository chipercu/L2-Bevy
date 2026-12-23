use super::*;
fn strings(s: &str) -> Vec<String> {
    s.split_whitespace().map(String::from).collect()
}
fn props(b: &[u8]) -> R<V> {
    properties(
        b,
        &strings("None Diffuse TwoSided InternalTime Unknown Opacity"),
        true,
    )
}
#[test]
fn explicit_null_and_bool() {
    let v = props(&[1, 5, 2, 2, 0xd3, 0, 5, 5, 0, 0, 255]).unwrap();
    assert_eq!(v["tags"][0]["decoded"]["ref"], 2);
    assert_eq!(v["tags"][1]["decoded"]["value"], true);
    assert_eq!(v["tags"][2]["decoded"]["ref"], 0);
    assert_eq!(v["nativeBytes"], 1);
}
#[test]
fn signed_index_and_unknown() {
    let v = props(&[1, 0x15, 0xc1, 1, 3, 0xa2, 1, 1, 0, 0, 0, 4, 0x09, 12, 0]).unwrap();
    assert_eq!(v["tags"][0]["decoded"]["ref"], -65);
    assert_eq!(v["tags"][1]["index"], 1);
    assert_eq!(v["tags"][2]["rawHex"], "0c");
    assert_eq!(v["tags"][2]["decoded"]["kind"], "unsupported");
}
#[test]
fn truncated_and_invalid() {
    for b in [
        &[1, 5][..],
        &[1, 0x15, 1, 2, 0],
        &[3, 0xa2, 128, 0, 0, 0, 0, 0],
        &[2, 0xd3, 1, 0],
        &[1, 5, 1],
        &[1, 5, 128, 0],
    ] {
        assert!(props(b).is_err())
    }
}
fn matrix(duplicate: bool) -> V {
    let mut b = vec![1, 0x5a, 2, 117];
    for i in 0..4 {
        b.extend([3 + i, 0x5a, 7, 25]);
        for j in 0..4 {
            b.extend([
                if duplicate && i == 0 && j == 0 {
                    9
                } else {
                    8 + j
                },
                0x24,
            ]);
            b.extend(
                (if [3, 0, 1, 2][j as usize] == i {
                    1f32
                } else {
                    0f32
                })
                .to_le_bytes(),
            );
        }
        b.push(0);
    }
    b.extend([0, 0]);
    properties(
        &b,
        &strings("None M Matrix XPlane YPlane ZPlane WPlane Plane W X Y Z"),
        true,
    )
    .unwrap()["tags"][0]
        .take()
}
#[test]
fn matrix_planes() {
    let t = matrix(false);
    assert_eq!(t["decoded"]["kind"], "matrix");
    for a in ["X", "Y", "Z", "W"] {
        for b in ["X", "Y", "Z", "W"] {
            assert_eq!(
                t["decoded"]["planes"][format!("{a}Plane")][b],
                if a == b { 1.0 } else { 0.0 }
            )
        }
    }
    assert_eq!(text(&t["rawHex"]).len(), 234)
}
#[test]
fn duplicate_matrix_component() {
    let t = matrix(true);
    assert_eq!(t["decoded"]["kind"], "unsupported");
    assert_eq!(text(&t["rawHex"]).len(), 234)
}
#[test]
fn enum_prefix_and_extent() {
    let names = strings("None E_First E_Second");
    let p = json!({"exports":[]});
    let parse = |b: &[u8]| evidence::binding(b, &names, &p, "enum");
    assert_eq!(
        parse(&[0, 0, 0, 2, 1, 2]).unwrap()["values"],
        json!(["E_First", "E_Second"])
    );
    assert!(parse(&[0, 0, 0, 2, 1, 2, 0]).is_err());
    assert!(parse(&[0, 0, 1, 2, 1, 2]).is_err());
}
#[test]
fn property_bindings() {
    let names = strings("None");
    let mut b = [0u8; 13];
    b[3] = 1;
    b[12] = 1;
    let mut p = json!({"exports":[{"classPath":"Core.Enum","path":"Engine.E"}],"imports":[{"className":"Class","path":"Core.Object"}]});
    assert_eq!(
        evidence::binding(&b, &names, &p, "byte property").unwrap()["enumPath"],
        "Engine.E"
    );
    p["exports"][0] = json!({"classPath":"Core.Class","path":"Engine.Material","classRef":0});
    assert!(evidence::binding(&b, &names, &p, "byte property").is_err());
    assert_eq!(
        evidence::binding(&b, &names, &p, "object property").unwrap()["classPath"],
        "Engine.Material"
    );
    b[12] = 129;
    assert_eq!(
        evidence::binding(&b, &names, &p, "object property").unwrap()["classPath"],
        "Core.Object"
    );
    p["imports"][0]["className"] = json!("Package");
    assert!(evidence::binding(&b, &names, &p, "object property").is_err())
}
#[test]
fn palette_extent() {
    let mut b = vec![0, 64, 4];
    b.resize(1027, 0);
    let p = json!({"exports":[{"classPath":"Engine.Palette","offset":0,"size":1027}]});
    let props = json!({"tags":[{"name":"Palette","decoded":{"kind":"object","ref":1}}]});
    let parse = |p: &V| evidence::palette(&b, &strings("None"), p, &props);
    assert_eq!(parse(&p).unwrap()["entries"], 256);
    let mut short = p;
    short["exports"][0]["size"] = json!(1026);
    assert!(parse(&short).is_err())
}
fn texture(extended: bool) -> Vec<u8> {
    let mut data = vec![
        6, 34, 0, 0, 0, 0, 6, 162, 1, 0, 0, 0, 0, 1, 1, 3, 2, 34, 4, 0, 0, 0, 3, 34, 4, 0, 0, 0, 4,
    ];
    if extended {
        data.extend([211, 0])
    } else {
        data.push(131)
    }
    data.extend([5, 3, 0, 1]);
    data.extend((data.len() as u32 + 13).to_le_bytes());
    data.extend([8, 0, 0, 0, 0, 0, 0, 0, 0, 4, 0, 0, 0, 4, 0, 0, 0, 2, 2]);
    data
}
fn tex(b: &[u8]) -> R<V> {
    tags::texture(
        b,
        &strings("None Format USize VSize bMasked bTwoSided InternalTime"),
        123,
        0,
    )
}
#[test]
fn dxt_mip_and_bool() {
    for extended in [true, false] {
        let v = tex(&texture(extended)).unwrap();
        assert_eq!(
            v["tags"],
            json!({"Format":3,"USize":4,"VSize":4,"bMasked":true,"bTwoSided":false})
        );
        assert_eq!(v["mips"], json!([{"width":4,"height":4,"bytes":8}]))
    }
    assert_eq!(tags::expected(7, 4, 4), tags::expected(8, 4, 4));
}
#[test]
fn invalid_texture() {
    let mut data = texture(false);
    let n = data.len();
    assert!(tex(&data[..n - 1]).is_err());
    data[n - 23] ^= 1;
    assert!(tex(&data).is_err());
    let mut data = texture(false);
    data[8] = 128;
    assert!(tex(&data).is_err())
}
fn engine() -> V {
    let cls = |id: i64, path: &str, parent: &str| json!({"ref":id,"classRef":0,"path":path,"superPath":parent,"classPath":"Core.Class"});
    json!({"file":"Engine.u","package":"Engine","sha256":"fixture","imports":[],"exports":[cls(1,"Engine.Material","Core.Object"),cls(2,"Engine.Texture","Engine.Material"),cls(3,"Engine.Shader","Engine.Material"),
 {"ref":4,"path":"Engine.Material.DefaultMaterial","classPath":"Core.ObjectProperty","name":"DefaultMaterial","outer":1},
 {"ref":5,"path":"Engine.Texture.DetailScale","classPath":"Core.FloatProperty","name":"DetailScale","outer":2},
 {"ref":6,"path":"Engine.TextureA","classPath":"Engine.Texture"}]})
}
#[test]
fn inheritance() {
    let packages = [
        engine(),
        json!({"file":"A.u","package":"A","exports":[{"classRef":0,"path":"A.C","superPath":"A.D"},{"classRef":0,"path":"A.D","superPath":"A.C"}]}),
    ];
    let idx = Index::new(&packages);
    assert_eq!(
        idx.compatible("Engine.Texture", "Engine.Material"),
        "derived"
    );
    assert_eq!(
        idx.compatible("Engine.Shader", "Engine.Texture"),
        "incompatible"
    );
    assert_eq!(idx.chain("Missing.C").status, "missing-package");
    assert_eq!(idx.chain("A.C").status, "cycle");
    let chain = idx.chain("Engine.Texture");
    assert_eq!(
        idx.property(&chain, "DefaultMaterial")["owner"],
        "Engine.Material"
    );
    assert_eq!(idx.property(&chain, "Unknown")["status"], "undeclared")
}
#[test]
fn signed_refs_and_ambiguity() {
    let import = |path: &str, class: &str| json!({"path":path,"className":class,"classPackage":"Engine","outer":-3});
    let p = json!({"file":"A.utx","package":"A","exports":[{"ref":1,"path":"A.T","classPath":"Engine.Texture"}],"imports":[import("Engine.TextureA","Material"),import("Engine.TextureA","Shader"),{"path":"Engine","outer":0,"className":"Package"},import("Missing.T","Material")]});
    let packages = [p, engine(), engine()];
    let idx = Index::new(&packages[..2]);
    for (id, status) in [
        (0, "null"),
        (1, "local"),
        (-1, "external"),
        (-2, "class-mismatch"),
        (-3, "package"),
        (-4, "missing-package"),
        (2, "invalid"),
    ] {
        assert_eq!(idx.resolve(&packages[0], id)["status"], status)
    }
    assert_eq!(
        Index::new(&packages).resolve(&packages[0], -1)["status"],
        "ambiguous-package"
    )
}
#[test]
fn zero_and_null_override_candidates() {
    let packages = [engine()];
    let idx = Index::new(&packages);
    let tag =
        |name: &str, decoded: V| json!({"name":name,"index":null,"offset":0,"decoded":decoded});
    let a = tag("DefaultMaterial", json!({"kind":"object","ref":6}));
    let b = tag("DetailScale", json!({"kind":"number","value":8}));
    let engine = evidence::Engine {
        source: Some(&packages[0]),
        layouts: vec![
            json!({"status":"candidate","path":"Engine.Material","tags":[a]}),
            json!({"status":"candidate","path":"Engine.Texture","tags":[b]}),
        ],
        ..Default::default()
    };
    let mut m = json!({"properties":{"tags":[tag("DefaultMaterial",json!({"kind":"object","ref":0})),tag("DetailScale",json!({"kind":"number","value":0}))]}});
    let mut stats = json!({});
    let chain = idx.chain("Engine.Texture");
    engine.defaults(&idx, &chain, &mut m, &mut stats);
    assert_eq!(stats["explicitOverrides"], 2);
    assert_eq!(m["defaultsEvidence"]["inherited"], json!([]));
    m["properties"]["tags"] = json!([]);
    engine.defaults(&idx, &chain, &mut m, &mut stats);
    assert_eq!(stats["inheritedCandidates"], 2);
    assert_eq!(
        m["defaultsEvidence"]["inherited"][0]["reference"]["target"]["file"],
        "Engine.u"
    )
}
#[test]
fn material_edges() {
    let tag = |name: &str, id: i64, state: &str| json!({"name":name,"index":null,"offset":0,"decoded":{"kind":"object","ref":id},"reference":{"status":state,"target":{"file":"A.utx","ref":id}}});
    let p = json!({"file":"A.utx","package":"A","materials":[{"path":"A.S","ref":1,"properties":{"tags":[tag("Diffuse",2,"local"),tag("Opacity",0,"null"),tag("Detail",-1,"missing-package"),tag("Palette",3,"local")]}},{"path":"A.T","ref":2,"properties":{"tags":[]}}]});
    let mut report = json!({"packages":[p]});
    let a = audit::build(&report).unwrap();
    assert_eq!(
        list(&a["nodes"][0]["edges"])
            .iter()
            .map(|e| text(&e["kind"]))
            .collect::<Vec<_>>(),
        ["material", "null", "unresolved", "non-catalog-object"]
    );
    assert_eq!(a["nodes"][0]["edges"][0]["targetId"], "a/a.t");
    report["packages"][0]["materials"]
        .as_array_mut()
        .unwrap()
        .reverse();
    assert_eq!(a, audit::build(&report).unwrap())
}
#[test]
fn imported_materials() {
    let imports = json!([{"ref":-1,"path":"Engine.TextureA","classPackage":"Engine","className":"Material"},{"ref":-2,"path":"Missing.T","classPackage":"Engine","className":"Texture"},{"ref":-3,"path":"Missing.Other","classPackage":"Core","className":"Object"}]);
    let packages = [
        engine(),
        json!({"file":"Maps/A.unr","package":"A","exports":[],"imports":imports}),
    ];
    let idx = Index::new(&packages);
    let mut stats = json!({});
    let mut missing = Map::new();
    summary::imports(&packages[1], &idx, &mut stats, &mut missing, true);
    assert_eq!(stats["materialImports"]["materialImports"], 2);
    assert_eq!(stats["materialImports"]["status"]["external"], 1);
    assert_eq!(
        stats["materialImports"]["bySourceKind"]["world-map"]["unresolved"],
        1
    );
    assert_eq!(missing["missing"]["package"], "Missing")
}
#[test]
fn graph_closure() {
    let edge = |id: &str, other: &str, property: &str| json!({"id":id,"source":{"classPath":"Engine.Texture"},"edges":[{"kind":"material","targetId":other,"property":property}]});
    let nodes = [
        edge("a", "b", "AnimNext"),
        edge("b", "a", "FallbackMaterial"),
        edge("d", "missing", "Diffuse"),
    ];
    assert_eq!(
        audit::closure(&nodes, "a", 2).unwrap(),
        json!({"status":"complete","ids":["a","b"],"unresolved":0})
    );
    for (id, limit, status) in [
        ("a", 1, "limit"),
        ("d", 2, "incomplete"),
        ("x", 4, "unknown-root"),
    ] {
        assert_eq!(audit::closure(&nodes, id, limit).unwrap()["status"], status)
    }
    assert!(audit::closure(&nodes, "a", 0).is_err())
}
#[test]
fn empty_inventory_and_wrapped_table_fixture() -> R<()> {
    let dir = std::env::temp_dir().join(format!("l2-audit-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let result = (|| -> R<()> {
        for folder in [
            "System-ru",
            "Textures",
            "StaticMeshes",
            "Animations",
            "Maps",
        ] {
            fs::create_dir(dir.join(folder))?
        }
        let mut header = [0x9e2a83c1u32, 123 + (37 << 16), 0, 0, 36, 0, 36, 0, 36];
        let words = |h: [u32; 9]| h.into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>();
        let f = dir.join("System-ru/Engine.u");
        fs::write(&f, words(header))?;
        let empty = inventory(&dir, &[], false)?;
        assert_eq!(empty["summary"]["packages"], 1);
        assert_eq!(empty["summary"]["missingRoots"], json!([]));
        let mut names = vec![];
        for name in ["Core", "Class", "Material", "Texture", "Sample"] {
            names.push(name.len() as u8 + 1);
            names.extend(name.as_bytes());
            names.extend([0; 5]);
        }
        let imports = 36 + names.len() as u32;
        header[3..].copy_from_slice(&[5, 36, 3, imports + 7, 1, imports]);
        let mut b = words(header);
        b.extend(names);
        b.extend([0, 1, 0, 0, 0, 0, 0]);
        for (c, s, n) in [(0, 0, 2), (0, 1, 3), (2, 0, 4)] {
            b.extend([c, s, 0, 0, 0, 0, n, 0, 0, 0, 0, 0])
        }
        for (version, key) in [
            (111, 0xac),
            (121, b"engine.u".iter().fold(0u8, |a, b| a.wrapping_add(*b))),
        ] {
            let mut wrapped = format!("Lineage2Ver{version}")
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>();
            wrapped.extend(b.iter().map(|x| x ^ key));
            fs::write(&f, wrapped)?;
            let p = scan(&dir, "System-ru/Engine.u")?;
            assert_eq!(p["exports"][2]["classPath"], "Engine.Texture");
            assert_eq!(p["exports"][2]["offset"], 0);
            let mut q = p.clone();
            q["package"] = json!("engine");
            q["file"] = json!("engine.U");
            let v = summary::assemble(std::slice::from_ref(&p), json!([]), json!([]), None)?;
            assert_eq!(v["summary"]["materialObjects"], 1);
            assert_eq!(v["summary"]["importStatus"]["missing"], 1);
            let v = summary::assemble(&[p, q], json!([]), json!([]), None)?;
            assert_eq!(v["summary"]["materialObjects"], 0);
            assert_eq!(v["summary"]["packageCollisions"][0]["id"], "engine");
        }
        for bad in [&b[..35], &[0u8; 40]] {
            fs::write(&f, bad)?;
            assert!(scan(&dir, "System-ru/Engine.u").is_err())
        }
        Ok(())
    })();
    fs::remove_dir_all(dir)?;
    result
}
#[cfg(windows)]
#[test]
fn original_salvation_catalog() -> R<()> {
    let settings = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.local/editor-settings.ini");
    if !settings.exists() {
        return Ok(());
    }
    let roots = l2_editor_tools::saved_roots(&settings)?;
    let Some(root) = roots.first() else {
        return Ok(());
    };
    let root = Path::new(root);
    let files = strings(
        "System-ru/Core.u System-ru/Engine.u Textures/GL_CV_LOD_T.utx Textures/GL_sl_tx.utx StaticMeshes/GL_sl_st.usx",
    );
    if !files.iter().all(|f| root.join(f).is_file()) {
        return Ok(());
    }
    let v = inventory(root, &files, true)?;
    let nodes = list(&v["materialCatalog"]["nodes"]);
    let shader = nodes
        .iter()
        .find(|n| fold(&n["source"]["path"]).ends_with(".gl_cv_chimney_lod_m"))
        .unwrap();
    let target = |key: &str| {
        list(&shader["edges"])
            .iter()
            .find(|e| e["property"] == key)
            .unwrap()["targetId"]
            .clone()
    };
    assert!(target("Diffuse").is_string());
    assert_eq!(target("Diffuse"), target("Opacity"));
    assert_eq!(text(&shader["source"]["objectSha256"]).len(), 64);
    let mesh = &v["packages"][0];
    for id in ["gl_sl_tx.stone004", "gl_sl_tx.stone004_1"] {
        let imp = list(&mesh["imports"])
            .iter()
            .find(|x| fold(&x["path"]) == id)
            .unwrap();
        assert_eq!(imp["materialReference"]["status"], "external");
        assert_eq!(
            imp["materialReference"]["target"]["classPath"],
            "Engine.Texture"
        )
    }
    assert_eq!(v["summary"]["materialCatalog"]["identityConflicts"], 0);
    assert_eq!(v["summary"]["materialCatalog"]["propertyErrors"], 0);
    Ok(())
}
