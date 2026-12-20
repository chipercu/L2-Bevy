//! Versioned editor material nodes. Source tags are preserved independently of
//! the small, bounded set of operations that the preview compiler understands.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

const MAX_DEPTH: usize = 48;
const MAX_NODES: usize = 256;

pub(super) fn is_material(class: &str) -> bool {
    matches!(
        class.strip_prefix("Engine."),
        Some(
            "Shader"
                | "Combiner"
                | "FinalBlend"
                | "FadeColor"
                | "ConstantColor"
                | "ColorModifier"
                | "TexPanner"
                | "TexRotator"
                | "TexScaler"
                | "TexOscillator"
                | "TexEnvMap"
                | "TexCoordSource"
                | "TexMatrix"
                | "OpacityModifier"
                | "ColorMask"
                | "L2ColorModifier"
                | "GlowModifier"
                | "UserDefinableMaterial"
                | "ComplementModifier"
                | "MaterialSwitch"
                | "MaterialSequence"
                | "TexPannerTriggered"
                | "TexOscillatorTriggered"
                | "BumpShader"
                | "VertexColor"
                | "TexPlanningPanner"
                | "TexPlanning2Panner"
        )
    )
}

// Numeric bindings verified in both Salvation Engine.u packages. Keep the
// original ordinal even when a symbolic name is available.
fn symbol(class: &str, field: &str, value: u8) -> Option<&'static str> {
    let names: &[&str] = match (class, field) {
        ("Engine.Shader", "OutputBlending") => &[
            "OB_Normal",
            "OB_Masked",
            "OB_Modulate",
            "OB_Translucent",
            "OB_Invisible",
            "OB_Brighten",
            "OB_Darken",
        ],
        ("Engine.FinalBlend", "FrameBufferBlending") => &[
            "FB_Overwrite",
            "FB_Modulate",
            "FB_AlphaBlend",
            "FB_AlphaModulate_MightNotFogCorrectly",
            "FB_Translucent",
            "FB_Darken",
            "FB_Brighten",
            "FB_Invisible",
            "FB_Add",
            "FB_InWaterBlend",
            "FB_Capture",
            "FB_OverwriteAlpha",
            "FB_DarkenInv",
        ],
        ("Engine.Combiner", "CombineOperation") => &[
            "CO_Use_Color_From_Material1",
            "CO_Use_Color_From_Material2",
            "CO_Multiply",
            "CO_Add",
            "CO_Subtract",
            "CO_AlphaBlend_With_Mask",
            "CO_Add_With_Mask_Modulation",
            "CO_Use_Color_From_Mask",
        ],
        ("Engine.Combiner", "AlphaOperation") => &[
            "AO_Use_Mask",
            "AO_Multiply",
            "AO_Add",
            "AO_Use_Alpha_From_Material1",
            "AO_Use_Alpha_From_Material2",
        ],
        ("Engine.FadeColor", "ColorFadeType") => &["FC_Linear", "FC_Sinusoidal"],
        ("Engine.TexRotator", "TexRotationType") => &[
            "TR_FixedRotation",
            "TR_ConstantlyRotating",
            "TR_OscillatingRotation",
        ],
        ("Engine.TexOscillator", "UOscillationType" | "VOscillationType") => {
            &["OT_Pan", "OT_Stretch", "OT_StretchRepeat", "OT_Jitter"]
        }
        _ => return None,
    };
    names.get(value as usize).copied()
}

#[derive(Default)]
pub(super) struct Tags {
    values: Vec<(String, String, Option<u8>)>,
    pub(super) alpha: Option<bool>,
    pub(super) masked: Option<bool>,
    pub(super) cutoff: Option<u8>,
    pub(super) frame: Option<u8>,
    format: Option<u8>,
    pub(super) duplicate: bool,
    keys: BTreeSet<String>,
    params: BTreeMap<String, (u8, Vec<u8>)>,
    bytes: usize,
}

impl Tags {
    pub(super) fn boolean(&mut self, name: &str, value: bool) -> Result<()> {
        self.params
            .insert(name.to_owned(), (3, vec![u8::from(value)]));
        match name {
            "bAlphaTexture" => self.alpha = Some(value),
            "bMasked" => self.masked = Some(value),
            _ => {}
        }
        self.push(name, 3, "bool", value.to_string(), None)
    }
    fn push(
        &mut self,
        name: &str,
        ty: u8,
        kind: &str,
        value: String,
        raw: Option<&[u8]>,
    ) -> Result<()> {
        if !self.keys.insert(name.to_owned()) {
            self.duplicate = true;
        }
        let ordinal = if kind == "byte" {
            value.parse().ok()
        } else {
            None
        };
        let mut text = format!(
            r#"{{"name":{},"tag":{},"kind":"{}","value":{}"#,
            quoted(name),
            ty,
            kind,
            value
        );
        if let Some(data) = raw {
            text.push_str(",\"hex\":\"");
            for v in data {
                write!(text, "{v:02x}").unwrap();
            }
            text.push('"');
        }
        text.push('}');
        self.bytes += text.len();
        if self.bytes > 262144 {
            return Err("material tag limit");
        }
        self.values.push((name.into(), text, ordinal));
        Ok(())
    }
    pub(super) fn field(
        &mut self,
        name: &str,
        ty: u8,
        struct_name: Option<&str>,
        data: &[u8],
        indexed: bool,
    ) -> Result<()> {
        if data.len() > 65536 {
            return Err("material field limit");
        }
        if indexed {
            return self.push(name, ty, "indexed", "null".into(), Some(data));
        }
        if data.len() <= 12 {
            self.params.insert(name.to_owned(), (ty, data.to_vec()));
        }
        let (kind, value) = match (ty, data.len()) {
            (1, 1) => {
                if name == "Format" {
                    self.format = Some(data[0]);
                }
                if name == "AlphaRef" {
                    self.cutoff = Some(data[0]);
                }
                if name == "FrameBufferBlending" {
                    self.frame = Some(data[0]);
                }
                ("byte", data[0].to_string())
            }
            (2, 4) => (
                "int",
                i32::from_le_bytes(data.try_into().unwrap()).to_string(),
            ),
            (4, 4) => {
                let v = f32::from_le_bytes(data.try_into().unwrap());
                if !v.is_finite() {
                    return Err("nonfinite material parameter");
                }
                ("float", v.to_string())
            }
            (10, 12) if struct_name == Some("Rotator") => {
                let a: Vec<_> = data
                    .chunks_exact(4)
                    .map(|b| i32::from_le_bytes(b.try_into().unwrap()))
                    .collect();
                ("Rotator", format!("{a:?}"))
            }
            (10, 4) if struct_name == Some("Color") => ("ColorBGRA", format!("{data:?}")),
            _ => {
                return self.push(
                    name,
                    ty,
                    struct_name
                        .filter(|s| matches!(*s, "Matrix" | "Plane"))
                        .unwrap_or("raw"),
                    "null".into(),
                    Some(data),
                );
            }
        };
        self.push(name, ty, kind, value, None)
    }

    fn get<const N: usize>(&self, key: &str, ty: u8) -> Option<[u8; N]> {
        let (actual, b) = self.params.get(key)?;
        if *actual != ty {
            return None;
        }
        b.as_slice().try_into().ok()
    }
    pub(super) fn byte(&self, k: &str) -> Option<u8> {
        self.get::<1>(k, 1).map(|v| v[0])
    }
    pub(super) fn flag(&self, k: &str) -> bool {
        self.get(k, 3) == Some([1])
    }
    pub(super) fn float(&self, k: &str) -> Option<f32> {
        self.get(k, 4).map(f32::from_le_bytes)
    }
    pub(super) fn color(&self, k: &str) -> Option<[f32; 4]> {
        let [b, g, r, a] = self.get(k, 10)?;
        Some([r, g, b, a].map(|v| f32::from(v) / 255.))
    }
    pub(super) fn yaw(&self, k: &str) -> Option<i32> {
        let data = self.get::<12>(k, 10)?;
        Some(i32::from_le_bytes(data[4..8].try_into().ok()?))
    }
    pub(super) fn direct(&self) -> &'static str {
        match (self.duplicate, self.alpha, self.masked, self.cutoff) {
            (false, Some(true), None | Some(false), None) => "blend",
            (false, None | Some(false), Some(true), Some(_)) => "mask",
            (false, None | Some(false), None | Some(false), None) if self.format == Some(7) => {
                "rgb"
            }
            _ => "unresolved",
        }
    }
    pub(super) fn json(&self, class: &str) -> String {
        let values = self
            .values
            .iter()
            .map(|(name, text, ordinal)| {
                let mut s = text.clone();
                if let Some(v) = ordinal.and_then(|v| symbol(class, name, v)) {
                    s.pop();
                    write!(s, ",\"symbol\":\"{v}\"}}").unwrap();
                }
                s
            })
            .collect::<Vec<_>>();
        format!("[{}]", values.join(","))
    }
}

#[derive(Default)]
pub(super) struct Node {
    pub(super) class: String,
    pub(super) tags: Tags,
    pub(super) inputs: Vec<(String, Option<u64>)>,
    pub(super) missing: bool,
}
pub(super) type Graph = BTreeMap<u64, Node>;

impl Node {
    fn op(&self) -> &'static str {
        match self.class.as_str() {
            "Engine.Texture" => "sample",
            "Engine.Shader" => "shader",
            "Engine.Combiner" => "combine",
            "Engine.FinalBlend" => "blend",
            "Engine.TexEnvMap" => "environment",
            "Engine.TexPanner" => "pan",
            "Engine.TexScaler" => "scale",
            "Engine.TexRotator" => "rotate",
            "Engine.TexOscillator" => "oscillate",
            "Engine.FadeColor" => "fade",
            "Engine.ConstantColor" => "constant",
            "Engine.TexCoordSource" => "coordinates",
            "Engine.ColorModifier" => "color",
            "Engine.OpacityModifier" => "opacity",
            _ => "unsupported",
        }
    }
    fn validate(&self) -> Result<()> {
        if self.missing {
            return Err("unresolved");
        }
        if self.tags.duplicate {
            return Err("duplicate");
        }
        let ports: &[&str] = match self.op() {
            "combine" => &["Material1", "Material2"],
            "environment" | "pan" | "scale" | "rotate" | "oscillate" | "coordinates" | "blend"
            | "color" | "opacity" => &["Material"],
            "shader" => &["Diffuse"],
            "unsupported" => return Err("unsupported"),
            _ => &[],
        };
        let mut seen = BTreeSet::new();
        for (port, _) in &self.inputs {
            if !seen.insert(port) {
                return Err("duplicate");
            }
        }
        if ports.iter().any(|p| {
            !self
                .inputs
                .iter()
                .any(|(field, id)| field == p && id.is_some())
        }) {
            return Err("input");
        }
        Ok(())
    }
}

// Emit a bounded one-sampler profile. The source graph remains intact, including
// branches that cannot yet be represented in this renderer.
impl Node {
    fn child<'a>(&self, graph: &'a Graph, key: &str, op: &str) -> Option<(u64, &'a Node)> {
        let id = self.inputs.iter().find(|(name, _)| name == key)?.1?;
        let child = graph.get(&id)?;
        (child.op() == op && child.validate().is_ok()).then_some((id, child))
    }
    fn profile(&self, graph: &Graph) -> Option<String> {
        self.validate().ok()?;
        match self.op() {
            "shader" if self.inputs.len() == 2 => {
                let (_, blend) = self.child(graph, "Diffuse", "combine")?;
                let (opacity, _) = self.child(graph, "Opacity", "sample")?;
                if blend.tags.byte("CombineOperation") != Some(6)
                    || blend.tags.byte("AlphaOperation") != Some(1)
                    || blend.inputs.len() != 2
                {
                    return None;
                }
                let (_, wave) = blend.child(graph, "Material1", "oscillate")?;
                let (image, _) = wave.child(graph, "Material", "sample")?;
                if wave.inputs.len() != 1 {
                    return None;
                }
                let params = wave.tags.oscillation()?;
                Some(format!(
                    r#"{{"kind":"wavePreview","image":"{image:016x}","opacity":"{opacity:016x}","motion":{params:?}}}"#
                ))
            }
            "color" if self.inputs.len() == 1 => {
                let (_, shader) = self.child(graph, "Material", "shader")?;
                if shader.inputs.len() != 2 || !shader.tags.values.is_empty() {
                    return None;
                }
                let (source, image, kind, motion) =
                    if let Some((id, _)) = shader.child(graph, "Diffuse", "sample") {
                        (id, id, "tintAlpha", [0.; 6])
                    } else {
                        let (id, pan) = shader.child(graph, "Diffuse", "pan")?;
                        if pan.inputs.len() != 1 {
                            return None;
                        }
                        let (image, _) = pan.child(graph, "Material", "sample")?;
                        if let Some([u, v]) = pan.tags.pan() {
                            (id, image, "panAlpha", [u, v, 0., 0., 0., 0.])
                        } else if pan.tags.float("PanRate").is_some()
                            && !pan.tags.keys.contains("PanDirection")
                        {
                            (id, image, "staticPanPreview", [0.; 6])
                        } else {
                            return None;
                        }
                    };
                if !shader
                    .inputs
                    .iter()
                    .any(|(name, id)| name == "Opacity" && *id == Some(source))
                {
                    return None;
                }
                let tint = self.tags.color("Color")?;
                Some(format!(
                    r#"{{"kind":"{kind}","image":"{image:016x}","tint":{tint:?},"motion":{motion:?}}}"#
                ))
            }
            _ => None,
        }
    }
}

impl Tags {
    pub(super) fn pan(&self) -> Option<[f32; 2]> {
        let a = self.yaw("PanDirection")? as f32 * std::f32::consts::TAU / 65536.;
        let rate = self.float("PanRate")?;
        (rate.abs() <= 64.).then_some([a.cos() * rate, a.sin() * rate])
    }
    pub(super) fn oscillation(&self) -> Option<[f32; 6]> {
        let mut params = [0.; 6];
        for (i, axis) in ["U", "V"].iter().enumerate() {
            let key = |suffix: &str| format!("{axis}Oscillation{suffix}");
            if self.keys.contains(&key("Type")) && self.byte(&key("Type")) != Some(0) {
                return None;
            }
            params[i] = self.float(&key("Rate"))?;
            params[i + 2] = self.float(&key("Phase")).unwrap_or(0.);
            params[i + 4] = self.float(&key("Amplitude"))?;
        }
        params.iter().all(|v| v.abs() <= 64.).then_some(params)
    }
}

fn visit(id: u64, graph: &Graph, stack: &mut BTreeSet<u64>, order: &mut Vec<u64>) -> Result<()> {
    if order.contains(&id) {
        return Ok(());
    }
    if stack.len() >= MAX_DEPTH || stack.len() + order.len() >= MAX_NODES {
        return Err("limit");
    }
    if !stack.insert(id) {
        return Err("cycle");
    }
    let n = graph.get(&id).ok_or("unresolved")?;
    n.validate()?;
    for (_, child) in &n.inputs {
        if let Some(key) = child {
            visit(*key, graph, stack, order)?;
        }
    }
    stack.remove(&id);
    order.push(id);
    Ok(())
}

pub(super) fn compile(root: u64, graph: &Graph) -> String {
    let n = &graph[&root];
    let mut order = Vec::new();
    let result = visit(root, graph, &mut BTreeSet::new(), &mut order);
    let status = if let Err(reason) = result {
        order.clear();
        reason
    } else {
        "linked"
    };
    let list = order
        .iter()
        .map(|k| format!("\"{k:016x}\""))
        .collect::<Vec<_>>()
        .join(",");
    let profile = n
        .profile(graph)
        .map(|p| format!(r#","profile":{p}"#))
        .unwrap_or_default();
    let direct = if n.op() == "sample" {
        format!(",\"direct\":\"{}\"", n.tags.direct())
    } else {
        String::new()
    };
    format!(
        r#"{{"schema":1,"op":"{}","status":"{}","tags":{},"order":[{}]{}{profile}}}"#,
        n.op(),
        status,
        n.tags.json(&n.class),
        list,
        direct
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn node(class: &str, inputs: &[(&str, u64)]) -> Node {
        Node {
            class: format!("Engine.{class}"),
            inputs: inputs
                .iter()
                .map(|(s, id)| (s.to_string(), Some(*id)))
                .collect(),
            ..Default::default()
        }
    }
    #[test]
    fn compiler_reuses_shared_inputs_and_blocks_cycles() {
        let mut g = Graph::from([
            (1, node("Texture", &[])),
            (2, node("TexPanner", &[("Material", 1)])),
            (3, node("Combiner", &[("Material1", 1), ("Material2", 2)])),
        ]);
        let mut order = vec![];
        visit(3, &g, &mut BTreeSet::new(), &mut order).unwrap();
        assert_eq!(order, [1, 2, 3]);
        g.insert(2, node("TexEnvMap", &[("Material", 1)]));
        assert!(compile(3, &g).contains("\"linked\""));
        g.insert(2, node("TexEnvMap", &[]));
        assert!(compile(3, &g).contains("\"input\""));
        g.insert(2, node("TexScaler", &[("Material", 3)]));
        assert!(compile(3, &g).contains("\"cycle\""));
        g.insert(2, node("TexRotator", &[("Other", 1)]));
        assert!(compile(3, &g).contains("\"input\""));
    }
    #[test]
    fn flags_and_unknown_data_are_not_defaults() {
        let mut t = Tags::default();
        t.boolean("bMasked", true).unwrap();
        assert_eq!(t.direct(), "unresolved");
        t.field("AlphaRef", 1, None, &[8], false).unwrap();
        assert_eq!(t.direct(), "mask");
        t.field("Unknown", 10, None, &[255, 1], false).unwrap();
        assert!(t.json("Engine.Texture").contains("ff01"));
        assert!(
            t.field("PanRate", 4, None, &f32::NAN.to_le_bytes(), false)
                .is_err()
        );
        assert_eq!(
            symbol("Engine.FinalBlend", "FrameBufferBlending", 2),
            Some("FB_AlphaBlend")
        );
        assert_eq!(
            symbol("Engine.Shader", "OutputBlending", 2),
            Some("OB_Modulate")
        );
    }
}
