//! Compatibility with the optional loose texture tree used by the old archive viewer.
use super::*;
struct Layer {
    reference: String,
    alpha: Option<String>,
    props: V,
}

fn split(s: &str) -> (&str, &str) {
    (s.split('.').next().unwrap(), s.rsplit('.').next().unwrap())
}
fn resolve(root: &Path, s: &str, mask: bool) -> Option<String> {
    let (pkg, name) = split(s);
    if [pkg, name]
        .iter()
        .any(|s| s.is_empty() || s.contains(['/', '\\', ':']))
    {
        return None;
    }
    for tree in ["Textures", "SysTextures"] {
        if !root.join(tree).is_dir() {
            continue;
        }
        let lower = pkg.to_lowercase();
        for dir in [
            pkg.to_string(),
            lower.clone(),
            pkg.replacen("t_", "T_", 1),
            pkg.replacen("T_", "t_", 1),
        ] {
            for n in [name.to_string(), name.to_lowercase(), name.to_uppercase()] {
                let mut paths = vec![];
                if mask
                    || lower
                        .strip_prefix("t_")
                        .and_then(|s| s.split_once('_'))
                        .is_some_and(|(x, y)| {
                            [x, y]
                                .iter()
                                .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                        })
                {
                    paths.extend([
                        format!("height/{n}.ktx2"),
                        format!("height/{n}.png"),
                        format!("{n}.ktx2"),
                        format!("{n}.png"),
                    ])
                }
                paths.extend([
                    format!("{dir}/{n}.ktx2"),
                    format!("{dir}/{n}.png"),
                    format!("{n}.ktx2"),
                    format!("{n}.png"),
                    format!("Texture/{n}.ktx2"),
                ]);
                for path in paths {
                    let rel = format!("{tree}/{dir}/{path}");
                    if root.join(&rel).is_file() {
                        return Some(format!("/assets/{rel}"));
                    }
                }
            }
        }
    }
    None
}
fn numeric(v: &V) -> f64 {
    v.as_f64().unwrap_or_default()
}
fn tagged(layer: &V) -> V {
    let period = |axis: &str, key: &str| {
        let scale = &layer["Scale"];
        let n = numeric(scale.get(axis).unwrap_or(&scale[axis.to_uppercase()]));
        let mul = numeric(&layer[key]);
        if n > 1. {
            n / if mul > 1e-6 { mul } else { 1. }
        } else {
            32.
        }
    };
    let mut out = json!({"u":period("x","UScale"),"v":period("y","VScale")});
    for (k, v) in [
        ("panU", &layer["UPan"]),
        ("panV", &layer["VPan"]),
        ("rot", &layer["TextureRotation"]),
        ("axis", &layer["TextureMapAxis"]),
        ("layerYaw", &layer["LayerRotation"]["yaw"]),
    ] {
        if numeric(v) != 0. && (k != "axis" || matches!(numeric(v), 1.0 | 2.0)) {
            out[k] = v.clone()
        }
    }
    let uv = ["X", "Y"].map(|key| {
        ["XPlane", "YPlane", "ZPlane", "WPlane"].map(|p| {
            let row = &layer["TerrainMatrix"][p];
            numeric(row.get(key).unwrap_or(&row[key.to_lowercase()]))
        })
    });
    if uv.iter().flatten().any(|v| v.abs() > 1e-8) {
        out["uv"] = json!(uv)
    }
    out
}
fn raw_period(bytes: &[u8]) -> V {
    let read = |i: usize| Some(f32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?) as f64);
    for (a, b) in [
        (220, 224),
        (244, 264),
        (200, 204),
        (280, 284),
        (284, 288),
        (176, 180),
    ] {
        if let (Some(u), Some(v)) = (read(a), read(b))
            && u > 1.
            && v > 1.
            && u <= 512.
            && v <= 512.
            && !((u - v).abs() > 1. && (u == 76. || v == 76.))
        {
            return json!({"u":u,"v":v});
        }
    }
    json!({"u":32,"v":32})
}
fn material(s: &str) -> String {
    let (p, n) = split(s);
    format!("{p}_{n}")
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

pub(super) fn build(
    root: &Path,
    tile: &str,
    p: &l2_ue2::Package,
    group: &V,
    raw: &[&[u8]],
    warnings: &mut Vec<V>,
    reg: &textures::Registry,
) -> Option<V> {
    let local = format!("T_{tile}.");
    let diffuse = |s: &str| {
        s.contains('.')
            && s.starts_with("T_")
            && !s.starts_with("T_texture.")
            && !s.starts_with(&local)
    };
    let mut seen = HashSet::new();
    let mut layers = vec![];
    for v in group["layers"].as_array().into_iter().flatten() {
        if let Some(s) = v["Texture"].as_str()
            && diffuse(s)
            && seen.insert(s.to_owned())
        {
            layers.push(Layer {
                reference: s.to_owned(),
                alpha: v["AlphaMap"].as_str().map(str::to_owned),
                props: tagged(v),
            })
        }
    }
    // Only the legacy viewer used this byte scan. Never infer runtime bindings from it.
    if layers.is_empty() {
        for bytes in raw {
            let names: Vec<_> = (0..bytes.len())
                .filter_map(|i| {
                    let id = l2_ue2::Reader::new(&bytes[i..]).compact().ok()?;
                    let name = l2_ue2::archive::object_name(p, id);
                    name.contains('.').then_some(name)
                })
                .collect();
            let alpha = names
                .iter()
                .find(|s| {
                    s.starts_with(&local) && !s.split('.').any(|x| x.eq_ignore_ascii_case("height"))
                })
                .cloned();
            for s in names {
                if diffuse(&s) && seen.insert(s.clone()) {
                    layers.push(Layer {
                        reference: s,
                        alpha: alpha.clone(),
                        props: raw_period(bytes),
                    })
                }
            }
        }
        if !layers.is_empty() {
            warnings.push(json!(format!(
                "{tile}: покрытие из raw Layers (props Texture=None)"
            )))
        }
    }
    let mut iter = layers.into_iter();
    let Some(mut base) = iter.next() else {
        warnings.push(json!(format!("{tile}: нет слоёв покрытия")));
        return None;
    };
    if resolve(root, &base.reference, false).is_none() {
        let (p, n) = split(&base.reference);
        let name = format!("{p}.{n}");
        if !reg
            .lookup
            .get(&name.to_lowercase())
            .is_some_and(|v| v["ref"] == name && v["error"].is_null())
        {
            warnings.push(json!(format!("{tile}: нет диффуза базы {name}")))
        }
        return None;
    }
    base.props["material"] = json!(material(&base.reference));
    let mut packed = vec![];
    for layer in iter {
        if resolve(root, &layer.reference, false).is_none() {
            warnings.push(json!(format!(
                "{tile}: пропуск слоя без текстуры {}",
                layer.reference
            )));
            continue;
        }
        let Some(alpha) = layer.alpha else { continue };
        let (p, n) = split(&alpha);
        let Some(url) = resolve(root, &alpha, true) else {
            warnings.push(json!(format!("{tile}: нет AlphaMap {p}.{n}")));
            continue;
        };
        let mut row = layer.props;
        let i = packed.len();
        row["material"] = json!(material(&layer.reference));
        row["alphaMap"] = json!(format!("{p}.{n}"));
        row["mask"] = json!(url);
        row["weight"] = json!(i / 4);
        row["channel"] = json!(i % 4);
        packed.push(row)
    }
    Some(json!({"base":base.props,"layers":packed}))
}
#[test]
fn legacy_period_and_material() {
    let p =
        tagged(&json!({"Scale":{"x":128,"Y":64},"UScale":2,"UPan":3,"LayerRotation":{"yaw":7}}));
    assert_eq!(p, json!({"u":64.0,"v":64.0,"panU":3,"layerYaw":7}));
    assert_eq!(material("T_A.Group.B-C"), "t_a_b_c");
    assert_eq!(raw_period(&[]), json!({"u":32,"v":32}));
}

#[test]
fn loose_ground_resolves_and_packs_masks() -> R<()> {
    let root = std::env::temp_dir().join(format!(
        "l2-ground-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&root)?;
    let dir = root.join("Textures/T_17_22/height");
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("Mask.png"), [])?;
    let tex = root.join("SysTextures/T_A");
    fs::create_dir_all(&tex)?;
    let mut layers = vec![json!({"Texture":"T_A.Base"})];
    fs::write(tex.join("Base.ktx2"), [])?;
    for i in 0..5 {
        let name = format!("Layer{i}");
        layers.push(json!({"Texture":format!("T_A.{name}"),"AlphaMap":"T_17_22.Height.Mask"}));
        fs::write(tex.join(format!("{name}.png")), [])?
    }
    let pkg = l2_ue2::Package {
        version: 123,
        flags: 0,
        names: vec![],
        imports: vec![],
        exports: vec![],
    };
    let mut warnings = vec![];
    let doc = build(
        &root,
        "17_22",
        &pkg,
        &json!({"layers":layers}),
        &[],
        &mut warnings,
        &textures::Registry::default(),
    )
    .unwrap();
    assert!(warnings.is_empty());
    assert_eq!(doc["layers"][4]["weight"], 1);
    assert_eq!(doc["layers"][4]["channel"], 0);
    assert_eq!(
        doc["layers"][0]["mask"],
        "/assets/Textures/T_17_22/height/Mask.png"
    );
    fs::remove_dir_all(root)?;
    Ok(())
}
