//! Bounded CPU swatch compiler for the local editor. This is a diagnostic
//! projection of explicit properties, never a replacement for a game shader.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
const SIDE: usize = 160;
type Pixel = [f32; 4];
enum Step {
    Image(usize, usize, Vec<u8>),
    Color(Pixel),
    Uv(usize, [f32; 6]),
    Combine(usize, usize, u8, Option<u8>, f32),
    Surface(usize, Option<usize>, Option<u8>),
    Tint(usize, Pixel),
}
fn combine(a: Pixel, b: Pixel, op: u8, alpha: Option<u8>, gain: f32) -> Pixel {
    let mut out = std::array::from_fn(|i| {
        gain * match op {
            0 => a[i],
            1 => b[i],
            2 => a[i] * b[i],
            3 => a[i] + b[i],
            4 => a[i] - b[i],
            _ => unreachable!(),
        }
    });
    out[3] = match alpha {
        Some(1) => a[3] * b[3],
        Some(2) => a[3] + b[3],
        Some(4) => b[3],
        _ => a[3],
    };
    out
}
fn sample(code: &[Step], i: usize, x: f32, y: f32) -> Pixel {
    match &code[i] {
        Step::Image(w, h, p) => {
            let a = ((x.rem_euclid(1.) * *w as f32) as usize).min(*w - 1);
            let b = ((y.rem_euclid(1.) * *h as f32) as usize).min(*h - 1);
            std::array::from_fn(|c| p[(b * w + a) * 4 + c] as f32 / 255.)
        }
        Step::Color(c) => *c,
        Step::Uv(j, [a, b, c, d, u, v]) => sample(code, *j, a * x + b * y + u, c * x + d * y + v),
        Step::Combine(a, b, op, alpha, k) => combine(
            sample(code, *a, x, y),
            sample(code, *b, x, y),
            *op,
            *alpha,
            *k,
        ),
        Step::Tint(source, tint) => {
            let p = sample(code, *source, x, y);
            std::array::from_fn(|c| p[c] * tint[c])
        }
        Step::Surface(color, opacity, cutoff) => {
            let mut out = sample(code, *color, x, y);
            out[3] = opacity.map_or(1., |i| sample(code, i, x, y)[3]);
            if let Some(n) = cutoff {
                out[3] = if out[3] * 255. >= *n as f32 { 1. } else { 0. };
            }
            out
        }
    }
}
struct Compiler<'a> {
    pkg: &'a Package,
    data: &'a [u8],
    stem: &'a str,
    seconds: f32,
    code: Vec<Step>,
    memo: BTreeMap<i32, (usize, usize)>,
    active: BTreeSet<i32>,
    budget: usize,
}
impl Compiler<'_> {
    fn emit(&mut self, id: i32) -> Result<(usize, usize)> {
        if let Some(&part) = self.memo.get(&id) {
            return Ok(part);
        }
        if id <= 0 {
            return Err("external input");
        }
        if self.active.len() >= 24 || self.active.len() + self.code.len() >= 64 {
            return Err("graph limit");
        }
        if !self.active.insert(id) {
            return Err("cycle");
        }
        let e = self
            .pkg
            .exports
            .get(id as usize - 1)
            .ok_or("unknown node")?;
        let class = self.pkg.path(self.stem, e.class)?;
        let end = e.offset as usize + e.size as usize;
        let mut r = Reader {
            data: &self.data[e.offset as usize..end],
        };
        let p = properties(&mut r, self.pkg, class != "Engine.Texture")?;
        if p.tags.duplicate {
            return Err("duplicate field");
        }
        let mut count = 1;
        let step = if class == "Engine.Texture" {
            let fmt = texture_format(&p)?;
            let table = palette(fmt, self.pkg, self.stem, |start, n| {
                Ok(Cow::Borrowed(&self.data[start..start + n]))
            })?;
            let levels = mips(r, self.pkg.version, end, p, fmt)?;
            let mip = levels
                .iter()
                .find(|m| m.w.max(m.h) <= 512)
                .unwrap_or(&levels[0]);
            self.budget = self
                .budget
                .checked_sub(mip.w * mip.h * 4)
                .ok_or("swatch memory")?;
            Step::Image(mip.w, mip.h, mip.rgba(fmt, table.as_ref())?)
        } else {
            let t = self.seconds;
            let input = |key: &str| {
                p.links
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|v| v.1)
                    .filter(|v| *v != 0)
            };
            let mut resolve = |name: &str| -> Result<usize> {
                let (j, cost) = self.emit(input(name).ok_or("missing input")?)?;
                count += cost;
                Ok(j)
            };
            let tags = &p.tags;
            let param = |key: &str, default: f32| tags.float(key).unwrap_or(default);
            match class.as_str() {
                "Engine.ColorModifier" => {
                    let tint = tags.color("Color").ok_or("missing color")?;
                    Step::Tint(resolve("Material")?, tint)
                }
                "Engine.Shader" => {
                    let diffuse = resolve("Diffuse")?;
                    let opacity = if input("Opacity").is_some() {
                        Some(resolve("Opacity")?)
                    } else {
                        None
                    };
                    Step::Surface(diffuse, opacity, p.alpha_ref)
                }
                "Engine.FinalBlend" => {
                    let child = resolve("Material")?;
                    match tags.frame {
                        Some(0) => Step::Surface(child, None, None),
                        Some(2 | 8) => Step::Uv(child, [1., 0., 0., 1., 0., 0.]),
                        _ => return Err("frame operation"),
                    }
                }
                "Engine.Combiner" => {
                    let op = tags.byte("CombineOperation").ok_or("missing operation")?;
                    let alpha = tags.byte("AlphaOperation");
                    if op > 4 || matches!(alpha, Some(0 | 5..)) || input("Mask").is_some() {
                        return Err("mask operation");
                    }
                    let a = resolve("Material1")?;
                    let b = resolve("Material2")?;
                    let gain = if tags.flag("Modulate4X") {
                        4.
                    } else if tags.flag("Modulate2X") {
                        2.
                    } else {
                        1.
                    };
                    Step::Combine(a, b, op, alpha, gain)
                }
                "Engine.ConstantColor" | "Engine.FadeColor" => {
                    let fixed = class == "Engine.ConstantColor";
                    let a = tags
                        .color(if fixed { "Color" } else { "Color1" })
                        .ok_or("color")?;
                    if fixed {
                        Step::Color(a)
                    } else {
                        let b = tags.color("Color2").ok_or("second color")?;
                        let period = tags
                            .float("FadePeriod")
                            .filter(|n| *n > 0.)
                            .ok_or("period")?;
                        let phase = (t / period + param("FadePhase", 0.)).rem_euclid(1.);
                        let f = match tags.byte("ColorFadeType") {
                            Some(1) => 0.5 - 0.5 * (std::f32::consts::TAU * phase).cos(),
                            Some(0) => 1. - (2. * phase - 1.).abs(),
                            _ => return Err("fade mode"),
                        };
                        Step::Color(std::array::from_fn(|i| a[i] * (1. - f) + b[i] * f))
                    }
                }
                "Engine.TexScaler"
                | "Engine.TexPanner"
                | "Engine.TexRotator"
                | "Engine.TexOscillator" => {
                    let child = resolve("Material")?;
                    let tau = std::f32::consts::TAU;
                    let turn = |k: &str| tags.yaw(k).map(|y| y as f32 * tau / 65536.);
                    let uv = match class.as_str() {
                        "Engine.TexScaler" => [
                            param("UScale", 1.),
                            0.,
                            0.,
                            param("VScale", 1.),
                            param("UOffset", 0.),
                            param("VOffset", 0.),
                        ],
                        "Engine.TexPanner" => {
                            let [u, v] = tags.pan().ok_or("pan direction or rate")?;
                            [1., 0., 0., 1., u * t, v * t]
                        }
                        "Engine.TexRotator" => {
                            let (s, c) = turn("Rotation").ok_or("rotation")?.sin_cos();
                            [c, -s, s, c, 0.5 * (1. - c + s), 0.5 * (1. - s - c)]
                        }
                        _ => {
                            let motion = tags.oscillation().ok_or("oscillator parameters")?;
                            let wave = |i: usize| {
                                motion[4 + i] * ((motion[i] * t + motion[i + 2]) * tau).sin()
                            };
                            [1., 0., 0., 1., wave(0), wave(1)]
                        }
                    };
                    if !uv.iter().all(|v| v.is_finite() && v.abs() <= 65536.) {
                        return Err("uv range");
                    }
                    Step::Uv(child, uv)
                }
                _ => return Err("unsupported node"),
            }
        };
        if count > 128 {
            return Err("evaluation budget");
        }
        self.active.remove(&id);
        let part = (self.code.len(), count);
        self.code.push(step);
        self.memo.insert(id, part);
        Ok(part)
    }
}
pub fn export(stem: &str, id: &str, millis: &str) -> io::Result<()> {
    let bytes = read_input()?;
    let id = id.parse::<i32>().map_err(io::Error::other)?;
    let time = millis.parse::<u16>().map_err(io::Error::other)?;
    let p = parse(&bytes).map_err(io::Error::other)?;
    let mut c = Compiler {
        pkg: &p,
        data: &bytes,
        stem,
        seconds: f32::from(time) / 1000.,
        code: vec![],
        memo: BTreeMap::new(),
        active: BTreeSet::new(),
        budget: 16 * 1024 * 1024,
    };
    let (root, _) = c.emit(id).map_err(io::Error::other)?;
    let name = quoted(&p.path(stem, id).map_err(io::Error::other)?);
    let mut out = io::stdout().lock();
    writeln!(
        out,
        r#"{{"path":{name},"width":{SIDE},"height":{SIDE},"steps":{},"time":{time}}}"#,
        c.code.len()
    )?;
    let mut row = [0u8; SIDE * 4];
    for y in 0..SIDE {
        for x in 0..SIDE {
            let v = sample(
                &c.code,
                root,
                (x as f32 + 0.5) / SIDE as f32,
                (y as f32 + 0.5) / SIDE as f32,
            );
            for i in 0..4 {
                row[4 * x + i] = (v[i].clamp(0., 1.) * 255.).round() as u8;
            }
        }
        out.write_all(&row)?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tint_preserves_the_texture_mask() {
        let code = [
            Step::Color([1., 0.5, 0.25, 0.125]),
            Step::Surface(0, Some(0), None),
            Step::Tint(1, [0.5, 0.5, 1., 1.]),
        ];
        assert_eq!(sample(&code, 2, 0., 0.), [0.5, 0.25, 0.25, 0.125]);
    }
    #[test]
    fn independent_color_alpha_and_repeated_uv() {
        let a = [0.5, 0.25, 0., 0.5];
        let b = [0.5, 1., 1., 0.25];
        assert_eq!(combine(a, b, 2, Some(1), 2.), [0.5, 0.5, 0., 0.125]);
        let code = [
            Step::Image(2, 1, vec![255, 0, 0, 255, 0, 255, 0, 255]),
            Step::Uv(0, [1., 0., 0., 1., -0.5, 0.]),
        ];
        assert_eq!(sample(&code, 1, 0.1, 0.), [0., 1., 0., 1.]);
    }
}
