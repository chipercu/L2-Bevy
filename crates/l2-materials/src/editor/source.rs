//! Build editable nodes from the typed material records of a single root.
use super::*;
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
type Id = usize;
fn tag<'a>(a: &'a V, k: &str) -> &'a V {
    a["ir"]["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|v| v["name"] == k)
        .unwrap_or(&V::Null)
}
fn get<'a>(a: &'a V, k: &str) -> &'a V {
    &tag(a, k)["value"]
}
fn num(v: &V, d: f64) -> f64 {
    v.as_f64().unwrap_or(d)
}
fn rgb(v: &V) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        v[2].as_u64().unwrap_or(0),
        v[1].as_u64().unwrap_or(0),
        v[0].as_u64().unwrap_or(0)
    )
}
fn label(a: &V) -> &str {
    a["path"]
        .as_str()
        .unwrap_or("")
        .rsplit('.')
        .next()
        .unwrap_or("")
}
fn child<'a>(assets: &'a V, n: &V, k: &str) -> &'a V {
    edge(n, k)["targetId"]
        .as_str()
        .and_then(|id| assets.get(id))
        .unwrap_or(&V::Null)
}
fn pivot(assets: &V, n: &V, image: &V) -> R<[f64; 2]> {
    let mut seen = HashSet::new();
    let mut a = image;
    while !a.is_null() && seen.insert(a["id"].clone()) && a["kind"] != "texture" {
        a = child(
            assets,
            a,
            match a["classPath"].as_str() {
                Some("Engine.Cubemap") => "Face0",
                Some("Engine.Shader") => "Diffuse",
                Some("Engine.Combiner") => "Material1",
                _ => "Material",
            },
        );
    }
    let mut result = [0.5; 2];
    for (i, k) in ["U", "V"].iter().enumerate() {
        if let Some(px) = get(n, &format!("{k}Offset")).as_f64() {
            let size = num(
                &a["surface"][if i == 0 { "width" } else { "height" }],
                num(get(a, &format!("{k}Size")), 0.),
            );
            if px != 0. && size == 0. {
                return Err(Error::other(format!("Для оси {k} нужны размеры текстуры")));
            }
            result[i] = px / size.max(1.)
        }
    }
    Ok(result)
}
#[derive(Default)]
struct Builder {
    nodes: Vec<V>,
    notes: Vec<String>,
    visited: HashSet<String>,
    cache: HashMap<String, Id>,
    blend: Option<V>,
    shader: Option<V>,
    emission: Option<V>,
    opacity: Id,
    env: Id,
    small: bool,
    applied: Vec<V>,
    images: Vec<V>,
}
impl Builder {
    fn add(&mut self, t: &str, args: &[Id], values: V) -> R<Id> {
        if self.nodes.len() >= 48 {
            return Err(Error::other("Граф больше 48 узлов"));
        }
        let id = self.nodes.len() + 1;
        let inputs: Vec<_> = args
            .iter()
            .map(|&i| if i == 0 { V::Null } else { json!(i) })
            .collect();
        self.nodes
            .push(json!({"id":id,"type":t,"inputs":inputs,"values":values,"x":0,"y":0}));
        Ok(id)
    }
    fn note(&mut self, n: &V, s: &str) {
        let item = format!("{} · {s}", label(n));
        if !self.notes.contains(&item) {
            self.notes.push(item)
        }
    }
    fn threshold(&mut self, n: &V) -> f64 {
        if let Some(v) = get(n, "AlphaRef").as_u64().filter(|&v| v <= 255) {
            v as f64 / 255.
        } else {
            self.note(n, "нет AlphaRef, временный порог 0,5 для редактирования");
            0.5
        }
    }
    fn inline(&mut self, rows: &[V], edit: bool) -> R<Id> {
        let mut ids = HashMap::new();
        let out = rows.last().ok_or_else(invalid)?;
        let mut root = &out["inputs"][0];
        if edit {
            for node in rows.iter().rev() {
                if &node["id"] != root {
                    continue;
                }
                match text(&node["type"])? {
                    "blend" => {
                        self.blend.get_or_insert(node["values"].clone());
                    }
                    "shader" => self.shader = Some(node["values"].clone()),
                    "emissive" => self.emission = Some(node["values"].clone()),
                    _ => break,
                }
                root = &node["inputs"][0];
            }
        }
        for node in rows {
            let t = text(&node["type"])?;
            if t == "output" || edit && matches!(t, "shader" | "blend" | "emissive") {
                continue;
            }
            let ports: Vec<_> = list(&node["inputs"])?
                .iter()
                .map(|v| ids.get(v).copied().unwrap_or(0))
                .collect();
            let id = self.add(t, &ports, node["values"].clone())?;
            for k in ["image", "frames", "label", "ramp"] {
                if let Some(v) = node.get(k) {
                    self.nodes[id - 1][k] = v.clone()
                }
            }
            ids.insert(node["id"].clone(), id);
        }
        if !out["inputs"][1].is_null() {
            if !edit || self.opacity != 0 {
                return Err(Error::other("Конфликт вложенных масок"));
            }
            self.opacity = *ids.get(&out["inputs"][1]).ok_or_else(invalid)?;
        }
        ids.get(root).copied().ok_or_else(invalid)
    }
    fn walk(&mut self, assets: &V, n: &V, root: bool, manual: bool) -> R<Id> {
        let id = n["id"]
            .as_str()
            .ok_or_else(|| Error::other("Не найден вход материала"))?;
        if let Some(v) = self.cache.get(id) {
            return Ok(*v);
        }
        if self.visited.len() >= 48 || !self.visited.insert(id.to_string()) {
            return Err(Error::other("Проверьте циклы и глубину графа"));
        }
        if !root && let Some(rows) = n["edited"].as_array() {
            let index = self.inline(rows, true)?;
            self.visited.remove(id);
            self.cache.insert(id.into(), index);
            self.applied.push(json!(id));
            self.note(n, "использована правка Content");
            return Ok(index);
        }
        let class = if n["kind"] == "texture" {
            "Engine.Texture"
        } else {
            text(&n["classPath"])?
        };
        let ir = &n["ir"];
        let links = list(&n["links"])?;
        let link = |k: &str| child(assets, n, k);
        let read = |k: &str| get(n, k);
        let mut used = HashSet::new();
        let mut take = |k: &str| {
            used.insert(k.to_owned());
            link(k)
        };
        if ir["status"] == "unsupported" && n["kind"] != "texture" {
            let mut names = HashSet::new();
            let mut tags = HashSet::new();
            if links.iter().any(|l| {
                !names.insert(&l["property"])
                    || link(l["property"].as_str().unwrap_or("")).is_null()
            }) || ir["tags"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|t| !tags.insert(&t["name"]))
            {
                return Err(Error::other(format!(
                    "Повреждён вход материала {}",
                    text(&n["path"])?
                )));
            }
        }
        if n["kind"] == "material"
            && let Some(status) = ir["status"].as_str()
            && !matches!(status, "linked" | "unsupported" | "")
            && !(status == "input"
                && ir["op"] == "shader"
                && link("Diffuse").is_null()
                && link("SelfIllumination")["kind"] == "texture")
        {
            return Err(Error::other(format!(
                "Проверьте исходные связи {} · {status}",
                text(&n["path"])?
            )));
        }
        let op = if n["kind"] == "texture" {
            "image"
        } else {
            match class {
                "Fire.FireTexture" => "fire",
                "Fire.WetTexture" => "wet",
                "Engine.TexPannerTriggered" => "pan",
                "Engine.TexOscillatorTriggered" => "oscillate",
                "Engine.UserDefinableMaterial" => "user",
                "Engine.TexEnvMap" => "environment",
                "Engine.VertexColor" => "vertex",
                "Engine.Cubemap" => "cube",
                "Engine.GlowModifier" => "glow",
                "Engine.MaterialSequence" => "sequence",
                _ => ir["op"].as_str().unwrap_or(""),
            }
        };
        macro_rules! walk {
            ($k:expr) => {
                self.walk(assets, take($k), false, manual)?
            };
        }
        let mut result = match op {
            "image" => {
                let sample = &n["sample"];
                let index = if let Some(frames) = sample["frames"].as_array() {
                    let i = self.add(
                        "animated",
                        &[],
                        json!([
                            1,
                            1,
                            0,
                            0,
                            0,
                            sample["fps"],
                            u8::from(sample["loop"] == true),
                            sample["loopStart"].as_u64().unwrap_or(0) + 1
                        ]),
                    )?;
                    self.nodes[i - 1]["frames"] = json!(frames);
                    self.images.extend(frames.iter().cloned());
                    i
                } else {
                    if !sample["image"].is_string() {
                        return Err(Error::other("Нет цветовой текстуры"));
                    }
                    let i = self.add("texture", &[], json!([1, 1, 0, 0, 0]))?;
                    self.nodes[i - 1]["image"] = sample["image"].clone();
                    self.images.push(sample["image"].clone());
                    i
                };
                self.nodes[index - 1]["label"] = n["path"].clone();
                index
            }
            "fire" => {
                let fx = &n["procedural"];
                let p = &fx["params"];
                if !fx["ramp"].is_string() {
                    return Err(Error::other("FireTexture · импортируйте палитру из пакета"));
                }
                let i = self.add(
                    "fire",
                    &[],
                    json!([
                        num(&p["RenderHeat"], num(&p["FX_Heat"], 230.)) / 255.,
                        num(&p["FX_Area"], 64.) / 255.,
                        num(&p["FX_Frequency"], 51.) / 255.,
                        num(&p["FX_Phase"], 0.) / 255.
                    ]),
                )?;
                self.nodes[i - 1]["ramp"] = fx["ramp"].clone();
                self.small = true;
                self.note(n,"приближённое движение огня, 16 кадров. Палитра взята из пакета, симуляция искр отличается");
                i
            }
            "wet" => {
                let a = walk!("SourceTexture");
                self.note(n,"исходная карта воды с небольшим сдвигом UV для просмотра. Капли не моделируются");
                self.add(
                    "oscillate",
                    &[a],
                    json!([0.32, 0.48, 0.006, 0.009, 0, 0.25]),
                )?
            }
            "user" => {
                let a = walk!("BackGroundTexture");
                let mut ports = vec![a];
                for k in ["OnlyTestTexture", "FallbackMaterial"] {
                    let b = take(k);
                    ports.push(if b.is_null() {
                        0
                    } else {
                        self.walk(assets, b, false, manual)?
                    })
                }
                self.note(n,"показан фон, тестовую или запасную текстуру можно выбрать в узле. Подстановка эмблемы сервером не выполняется");
                self.add("userTexture", &ports, json!([0]))?
            }
            "sequence" => {
                if links.is_empty() || links.len() > 4 {
                    return Err(Error::other(
                        "MaterialSequence · проверьте импорт атрибутов и ссылки шагов",
                    ));
                }
                let paused = read("Paused") == true || links.iter().all(|s| s["seconds"] == 0);
                let mut ports = [0; 4];
                let mut v = json!([u8::from(read("Loop") != false), 1, 0, 1, 0, 0, 0, 0, 0]);
                for (i, step) in links.iter().enumerate() {
                    let item = take(&format!("Step{i}"));
                    if paused {
                        if !root || manual || item.is_null() || item["id"] == id {
                            return Err(Error::other("MaterialSequence · вложенный ручной шаг"));
                        }
                        let mut sub = Builder::default();
                        sub.build(assets, item, true)?;
                        let rows = sub.active()?;
                        super::graph::lower(&V::Array(rows.clone()))?;
                        ports[i] = self.inline(&rows, false)?;
                        self.images.extend(sub.images);
                        for msg in sub.notes {
                            if !self.notes.contains(&msg) {
                                self.notes.push(msg)
                            }
                        }
                    } else {
                        ports[i] = self.walk(assets, item, false, manual)?;
                        v[2 * i + 1] = step["seconds"].clone();
                        v[2 * i + 2] = step["action"].clone()
                    }
                }
                if paused {
                    self.note(n,"нет автоматического запуска, выберите шаг в узле. События игрового мира не подключены");
                    self.add("step", &ports, json!([0]))?
                } else {
                    self.small = true;
                    self.note(
                        n,
                        "переходы запечены в кадры, игровые триггеры не воспроизводятся",
                    );
                    self.add("sequence", &ports, v)?
                }
            }
            "constant" | "color" => {
                let modifier = op == "color";
                let c = read("Color");
                let alpha = num(&c[3], if modifier { 255. } else { 0. }) / 255.;
                let color = if modifier && c.is_null() {
                    "#ffffff".into()
                } else {
                    rgb(c)
                };
                let i = self.add("color", &[], json!([color, alpha]))?;
                if modifier {
                    let a = walk!("Material");
                    if read("AlphaBlend") != false && alpha < 1. {
                        self.blend.get_or_insert(json!([2, 0.5]));
                    }
                    self.add("multiply", &[a, i], json!([1]))?
                } else {
                    i
                }
            }
            "opacity" => {
                let a = walk!("Material");
                let b = take("Opacity");
                if !b.is_null() {
                    let i = self.walk(assets, b, false, manual)?;
                    self.opacity = self.add("channel", &[i], json!([3]))?;
                    self.blend.get_or_insert(json!([2, 0.5]));
                } else {
                    self.note(n, "нет отдельной карты прозрачности")
                }
                a
            }
            "glow" => {
                let a = walk!("Material");
                let c = read("GlowColor");
                if c.is_null() {
                    self.note(
                        n,
                        "GlowColor отсутствует. Сохранён вход без дополнительного свечения",
                    );
                    a
                } else {
                    let tint = self.add("color", &[], json!([rgb(c), 1]))?;
                    let mul = self.add("multiply", &[a, tint], json!([1]))?;
                    self.note(n, "приближение GlowColor через добавочный цвет, без ореола");
                    self.add("add", &[a, mul], json!([1]))?
                }
            }
            "fade" => {
                let period = num(read("FadePeriod"), 0.);
                if period <= 0. {
                    return Err(Error::other("FadeColor · не задан период"));
                }
                let a = self.add("color", &[], json!(["#ffffff", 1]))?;
                if read("ColorFadeType").is_null() {
                    self.note(
                        n,
                        "тип кривой не задан, в редакторе используется плавный переход",
                    )
                }
                self.note(n, "плавная смена RGB, проверьте фазу, кривую и альфа-канал");
                self.add(
                    if read("ColorFadeType") == 0 {
                        "fadeLinear"
                    } else {
                        "fade"
                    },
                    &[a],
                    json!([
                        rgb(read("Color1")),
                        rgb(read("Color2")),
                        period,
                        num(read("FadePhase"), 0.) % 1.
                    ]),
                )?
            }

            "scale" | "rotate" | "oscillate" | "coordinates" | "pan" => {
                let image = take("Material");
                let a = self.walk(assets, image, false, manual)?;
                match op {
                    "scale" => {
                        let mut v = [0.; 4];
                        for (i, k) in ["U", "V"].iter().enumerate() {
                            let scale = 1. / num(read(&format!("{k}Scale")), 1.);
                            let px = num(read(&format!("{k}Offset")), 0.);
                            let size = num(
                                &image["surface"][if i == 0 { "width" } else { "height" }],
                                0.,
                            );
                            if px != 0. && size == 0. {
                                return Err(Error::other("TexScaler · нужны размеры изображения"));
                            }
                            v[i] = scale;
                            v[i + 2] = (1. - scale) * -0.5 - px * scale / size.max(1.);
                        }
                        if v[2] != 0. || v[3] != 0. {
                            self.note(n, "проверьте начало отсчёта и смещение UV")
                        }
                        self.add("scale", &[a], json!(v))?
                    }
                    "rotate" => {
                        let rot = |i: usize| num(&read("Rotation")[i], 0.);
                        let mode = num(read("TexRotationType"), 0.);
                        let flat = rot(0) == 0. && rot(2) == 0.;
                        let tex = self.nodes[a - 1].clone();
                        let kind = text(&tex["type"])?;
                        self.note(n,"проверьте центр и направление. На плоской карте используется Yaw, для отражений учитываются Pitch и Roll. Колебания по Yaw");
                        if mode == 0. && flat && matches!(kind, "texture" | "animated") {
                            let angle = rot(1) % 65536. * 2. * PI / 65536.;
                            let [x, y] = pivot(assets, n, image)?.map(|x| x - 0.5);
                            let mut v = tex["values"].clone();
                            v[2] = json!(x * (1. - angle.cos()) + y * angle.sin());
                            v[3] = json!(y * (1. - angle.cos()) - x * angle.sin());
                            v[4] = json!(angle * 180. / PI);
                            let i = self.add(kind, &[], v)?;
                            for k in ["frames", "image", "label"] {
                                if let Some(v) = tex.get(k) {
                                    self.nodes[i - 1][k] = v.clone()
                                }
                            }
                            i
                        } else if mode == 1.
                            && flat
                            && read("UOffset").is_null()
                            && read("VOffset").is_null()
                            && kind != "environment"
                        {
                            self.add("rotate", &[a], json!([rot(1) / 65536.]))?
                        } else {
                            let yaw =
                                |k: &str| num(&read(&format!("Oscillation{k}"))[1], 0.) / 65536.;
                            let [x, y] = pivot(assets, n, image)?;
                            self.add(
                                "spin",
                                &[a],
                                json!([
                                    mode,
                                    rot(1) / 65536.,
                                    rot(0) / 65536.,
                                    rot(2) / 65536.,
                                    yaw("Rate"),
                                    yaw("Amplitude"),
                                    yaw("Phase"),
                                    x,
                                    y
                                ]),
                            )?
                        }
                    }
                    "oscillate" => {
                        let triggered = class == "Engine.TexOscillatorTriggered";
                        let pair = |k: &str, d: f64, b: f64| {
                            [
                                num(
                                    read(&format!("UOscillation{k}")),
                                    if triggered { 0. } else { d },
                                ),
                                num(
                                    read(&format!("VOscillation{k}")),
                                    if triggered { b } else { d },
                                ),
                            ]
                        };
                        let modes = pair("Type", 0., 0.);
                        let mut v = Vec::new();
                        v.extend(pair("Rate", 1., 0.5));
                        v.extend(pair("Amplitude", 0.1, 0.5));
                        v.extend(pair("Phase", 0., 0.25));
                        if modes != [0., 0.] {
                            let mut values = modes.to_vec();
                            values.extend(v);
                            values.extend(pivot(assets, n, image)?);
                            self.note(n,"проверьте центр и фазу растяжения. Дрожание воспроизводится детерминированно");
                            self.add("wave", &[a], json!(values))?
                        } else {
                            self.add("oscillate", &[a], json!(v))?
                        }
                    }
                    "coordinates" => {
                        let c = num(read("SourceChannel"), num(read("TexCoordSource"), 0.));
                        if c != num(read("TexCoordSource"), c) {
                            return Err(Error::other("Конфликт UV"));
                        }
                        if c == 0. && read("SourceChannel").is_null() {
                            self.note(n, "канал не задан, выбран UV0")
                        }
                        self.add("coordinates", &[a], json!([c]))?
                    }
                    _ => {
                        if let (Some(angle), Some(rate)) =
                            (read("PanDirection")[1].as_f64(), read("PanRate").as_f64())
                            && rate.abs() <= 64.
                        {
                            let angle = angle * PI / 32768.;
                            self.note(n, "проекция Yaw на UV требует сверки");
                            let mut dir = [angle.cos(), angle.sin()];
                            // Accept only rounding differences from the preview's math library.
                            for (i, x) in dir.iter_mut().enumerate() {
                                if let Some(v) = n["direction"][i].as_f64()
                                    && (*x - v).abs() <= f64::EPSILON
                                {
                                    *x = v;
                                }
                            }
                            self.add("pan", &[a], json!([dir[0] * rate, dir[1] * rate]))?
                        } else {
                            self.note(
                                n,
                                "направление или скорость вне профиля, движение выключено",
                            );
                            self.add("pan", &[a], json!([0, 0]))?
                        }
                    }
                }
            }
            "vertex" => {
                self.note(
                    n,
                    "на образце показан градиент, на модели используется цвет вершин",
                );
                self.add("vertex", &[], json!([]))?
            }
            "cube" => {
                let mut faces = vec![];
                for i in 0..6 {
                    let f = take(&format!("Face{i}"));
                    if f["kind"] != "texture" {
                        return Err(Error::other(format!(
                            "Нет грани Cubemap {i} · проверьте импорт"
                        )));
                    }
                    faces.push(self.walk(assets, f, false, manual)?)
                }
                self.note(n, "проверьте ориентацию граней ±X, ±Y, ±Z");
                let cube = self.add("cube", &faces, json!([]))?;
                if root {
                    self.add("environment", &[cube], json!([1]))?
                } else {
                    cube
                }
            }
            "environment" => {
                let image = take("Material");
                if image["kind"] != "texture"
                    && !matches!(
                        image["classPath"].as_str(),
                        Some(
                            "Engine.Cubemap"
                                | "Engine.TexEnvMap"
                                | "Engine.ColorModifier"
                                | "Engine.TexScaler"
                                | "Engine.TexPanner"
                                | "Engine.TexRotator"
                                | "Engine.TexOscillator"
                                | "Engine.Combiner"
                                | "Engine.MaterialSequence"
                        )
                    )
                {
                    return Err(Error::other(
                        "TexEnvMap требует плоскую текстуру или карту окружения",
                    ));
                }
                let a = self.walk(assets, image, false, manual)?;
                let res = if self.nodes[a - 1]["type"] == "environment" {
                    self.note(
                        n,
                        "вложенные проекции отражения используют одно направление",
                    );
                    a
                } else {
                    self.add("environment", &[a], json!([1]))?
                };
                self.note(
                    n,
                    "сферическая проекция 2D, проверьте TexCoordSource и EnvMapType",
                );
                res
            }
            "shader" => {
                let mut diffuse = take("Diffuse");
                if diffuse.is_null() && link("SelfIllumination")["kind"] == "texture" {
                    diffuse = take("SelfIllumination");
                    self.emission = Some(json!([1]));
                    self.note(
                        n,
                        "нет Diffuse, используется карта самосвечения. Проверьте яркость",
                    )
                }
                let mut a = self.walk(assets, diffuse, false, manual)?;
                self.shader.get_or_insert(json!([0.8, 0]));
                let spec = take("Specular");
                let weight = take("SpecularityMask");
                let map = child(assets, spec, "Material");
                if spec["ir"]["status"] == "unsupported"
                    && spec["classPath"] == "Engine.TexEnvMap"
                    && !tag(spec, "TexCoordSource").is_null()
                    && ((map.is_null() && list(&spec["links"])?.is_empty())
                        || (map["classPath"] == "Engine.Cubemap"
                            && list(&map["links"])?.is_empty()))
                {
                    self.note(
                        n,
                        &format!(
                            "нет карты отражения {} · сохранены цвет и прозрачность",
                            text(&spec["path"])?
                        ),
                    )
                } else if spec["classPath"] == "Engine.TexEnvMap"
                    || spec["ir"]["op"] == "environment"
                {
                    let env = self.walk(assets, spec, false, manual)?;
                    let amount = if weight.is_null() {
                        self.add("color", &[], json!(["#ffffff", 1]))?
                    } else {
                        let w = self.walk(assets, weight, false, manual)?;
                        self.add("channel", &[w], json!([3]))?
                    };
                    a = self.add(
                        "specular",
                        &[a, env, amount],
                        json!([num(read("SpecularScale"), 1.)]),
                    )?;
                    self.note(n, "проверьте силу отражения и канал маски (A)")
                } else if !spec.is_null() || !weight.is_null() {
                    self.note(n, "Specular без TexEnvMap не перенесён")
                }
                let mask = take("Opacity");
                if mask["classPath"] == "Engine.TexEnvMap" {
                    if self.env != 0 || self.opacity != 0 {
                        return Err(Error::other("Конфликт проекций прозрачности"));
                    }
                    self.env = self.walk(assets, mask, false, manual)?;
                } else if !mask.is_null() && mask["id"] != diffuse["id"] {
                    let m = self.walk(assets, mask, false, manual)?;
                    self.opacity = self.add("channel", &[m], json!([3]))?
                }
                let output = &tag(n, "OutputBlending")["symbol"];
                if read("AlphaTest") == true || output == "OB_Masked" {
                    let r = self.threshold(n);
                    if self.blend.is_none() {
                        self.blend = Some(json!([1, r]))
                    } else if self.blend.as_ref().is_some_and(|b| b[0] == 2) {
                        self.blend = Some(json!([4, r]))
                    }
                } else if !mask.is_null() || output == "OB_Translucent" {
                    self.blend.get_or_insert(json!([2, 0.5]));
                } else if spec["classPath"] == "Engine.TexEnvMap"
                    && read("OutputBlending").is_null()
                {
                    self.blend.get_or_insert(json!([0, 0.5]));
                }
                if read("TwoSided") == false || read("TreatAsTwoSided") == false {
                    self.note(n, "поверхность редактора двусторонняя")
                }
                if !read("OutputBlending").is_null()
                    && output != "OB_Normal"
                    && output != "OB_Masked"
                {
                    self.note(n, "OutputBlending · проверьте режим вручную")
                }
                a
            }
            "blend" => {
                let f = read("FrameBufferBlending");
                let mode = match f.as_u64() {
                    Some(0) => Some(0),
                    Some(2) => Some(2),
                    Some(8) => Some(3),
                    _ => None,
                };
                let test = read("AlphaTest") == true;
                if mode.is_none() && (!test || !f.is_null()) {
                    self.note(n, "нет подтверждённого режима FinalBlend")
                }
                if test {
                    if mode == Some(3) {
                        return Err(Error::other(
                            "Сложение FinalBlend с AlphaTest пока недоступно",
                        ));
                    }
                    if self.blend.is_none() {
                        self.blend = Some(json!([
                            if mode == Some(2) { 4 } else { 1 },
                            self.threshold(n)
                        ]))
                    }
                } else if let Some(m) = mode {
                    self.blend.get_or_insert(json!([m, 0.5]));
                }
                if read("ZWrite") == false || read("ZTest") == false {
                    self.note(n, "проверьте режим глубины")
                }
                walk!("Material")
            }

            "combine" => {
                let rgb = [
                    "CO_Use_Color_From_Material1",
                    "CO_Use_Color_From_Material2",
                    "CO_Multiply",
                    "CO_Add",
                    "CO_Subtract",
                    "CO_AlphaBlend_With_Mask",
                    "CO_Add_With_Mask_Modulation",
                    "CO_Use_Color_From_Mask",
                ]
                .iter()
                .position(|&s| tag(n, "CombineOperation")["symbol"] == s);
                let alpha = [
                    "AO_Use_Mask",
                    "AO_Multiply",
                    "AO_Add",
                    "AO_Use_Alpha_From_Material1",
                    "AO_Use_Alpha_From_Material2",
                ]
                .iter()
                .position(|&s| tag(n, "AlphaOperation")["symbol"] == s);
                if rgb.is_none() || alpha.is_none() && !read("AlphaOperation").is_null() {
                    return Err(Error::other("Неизвестная операция Combiner"));
                }
                let op = rgb.ok_or_else(invalid)?;
                let a = walk!("Material1");
                let b = take("Material2");
                let mask = take("Mask");
                let gain = if read("Modulate4X") == true {
                    4
                } else if read("Modulate2X") == true {
                    2
                } else {
                    1
                };
                let invert = u8::from(read("InvertMask") == true);
                let fade = b["ir"]["op"] == "fade";
                let second = self.walk(assets, b, false, manual)?;
                if op == 2
                    && mask.is_null()
                    && (fade
                        || matches!(
                            self.nodes[a - 1]["type"].as_str(),
                            Some("fade" | "fadeLinear")
                        ))
                    && (alpha.is_none() || alpha == Some(3) && fade)
                {
                    let first = if fade { a } else { second };
                    let tint = self.nodes[if first == a { second } else { a } - 1].clone();
                    let base = if gain == 1 {
                        first
                    } else {
                        let c = self.add("color", &[], json!(["#ffffff", 1]))?;
                        self.add("combiner", &[first, c, 0], json!([0, gain]))?
                    };
                    self.note(n, "для умножения оставлена альфа изображения");
                    self.add(text(&tint["type"])?, &[base], tint["values"].clone())?
                } else {
                    let m = if mask.is_null() {
                        0
                    } else {
                        self.walk(assets, mask, false, manual)?
                    };
                    let i = if op == 5 && mask["classPath"] == "Engine.VertexColor" {
                        if gain != 1 || alpha.unwrap_or(3) != 3 {
                            return Err(Error::other("Особый режим VertexColor"));
                        }
                        self.add("vertexMix", &[a, second, m], json!([invert]))?
                    } else if op == 5
                        && m != 0
                        && matches!(
                            self.nodes[second - 1]["type"].as_str(),
                            Some("pan" | "environment")
                        )
                    {
                        if invert != 0 || gain != 1 || alpha.unwrap_or(3) != 3 {
                            return Err(Error::other("Особый режим динамического Combiner"));
                        }
                        let c = self.add("channel", &[m], json!([3]))?;
                        self.add("overlay", &[a, second, c], json!([]))?
                    } else {
                        self.add(
                            "combine",
                            &[a, second, m],
                            json!([op, alpha.unwrap_or(3), gain, invert]),
                        )?
                    };
                    if op >= 5 {
                        self.note(n, "проверьте направление смешивания и маску A")
                    }
                    if alpha.is_none() {
                        self.note(n, "нет AlphaOperation, для редактирования взята альфа A")
                    }
                    i
                }
            }
            _ => {
                return Err(Error::other(format!(
                    "Для {class} нет подтверждённого преобразования"
                )));
            }
        };
        if matches!(
            class,
            "Engine.TexPannerTriggered" | "Engine.TexOscillatorTriggered"
        ) {
            let a = self.walk(assets, link("Material"), false, manual)?;
            result = self.add("trigger", &[a, result], json!([0]))?;
            self.note(n,&format!("ручной запуск движения. StopAfterPeriod {} с, повтор и остановка от акторов пока не подключены",num(read("StopAfterPeriod"),0.5)))
        }
        for l in links {
            if let Some(k) = l["property"].as_str()
                && !used.contains(k)
            {
                self.note(n, &format!("пропущен вход {k}"))
            }
        }
        self.visited.remove(id);
        self.cache.insert(id.to_owned(), result);
        Ok(result)
    }
    fn build(&mut self, assets: &V, root: &V, manual: bool) -> R<()> {
        let mut key = self.walk(assets, root, true, manual)?;
        if self.env != 0 {
            key = self.add("envOpacity", &[key, self.env], json!([]))?
        }
        for (t, values) in [
            ("shader", self.shader.take()),
            ("emissive", self.emission.take()),
            ("blend", self.blend.take()),
        ] {
            if let Some(v) = values {
                key = self.add(t, &[key], v)?
            }
        }
        self.add("output", &[key, self.opacity], json!([]))?;
        Ok(())
    }
    fn active(&self) -> R<Vec<V>> {
        fn visit(rows: &[V], key: usize, seen: &mut HashSet<usize>, out: &mut Vec<V>) -> R<()> {
            if !seen.insert(key) {
                return Ok(());
            }
            let n = rows
                .get(key.checked_sub(1).ok_or_else(invalid)?)
                .ok_or_else(invalid)?;
            for v in list(&n["inputs"])? {
                if let Some(i) = v.as_u64() {
                    visit(rows, i as usize, seen, out)?
                }
            }
            out.push(n.clone());
            Ok(())
        }
        let mut result = vec![];
        visit(
            &self.nodes,
            self.nodes.len(),
            &mut HashSet::new(),
            &mut result,
        )?;
        Ok(result)
    }
}
pub(super) fn build(q: &V) -> R<V> {
    let assets = &q[1];
    let root = &assets[text(&q[2])?];
    let mut builder = Builder::default();
    builder.build(assets, root, false)?;
    Ok(
        json!({"schema":1,"name":label(root).chars().take(80).collect::<String>(),"nodes":builder.nodes,"size":if builder.small{256}else{512},"applied":builder.applied,"notes":builder.notes,"images":builder.images}),
    )
}
#[test]
fn reject_cycle() {
    let a = json!({"id":"s","classPath":"Engine.Shader","ir":{"op":"shader"},"links":[{"property":"Diffuse","targetId":"s"}]});
    assert!(build(&json!([null,{"s":a},"s"])).is_err())
}
