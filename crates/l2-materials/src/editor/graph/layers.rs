use super::*;
fn tint(p: &mut [f64; 28], n: &V) -> R<()> {
    if p[15] != 0. {
        return Err(Error::other("Допускается один FadeColor на поверхность"));
    }
    for j in 0..2 {
        let s = text(&n["values"][j])?;
        for k in 0..3 {
            p[12 + 4 * j + k] =
                u8::from_str_radix(s.get(1 + 2 * k..3 + 2 * k).ok_or_else(invalid)?, 16)
                    .map_err(|_| invalid())? as f64
                    / 255.
        }
    }
    p[15] = if kind(n) == "fadeLinear" { -1. } else { 1. } / val(n, 2);
    p[19] = val(n, 3);
    Ok(())
}
fn timed(n: &V) -> bool {
    matches!(kind(n), "animated" | "sequence" | "fire")
}
fn clock(nodes: &[V], sampled: &V) -> R<V> {
    let mut clip = sampled.clone();
    if nodes.iter().any(|n| kind(n) == "fire") {
        if !clip.is_null() {
            return Err(Error::other("Для FireTexture требуется отдельный цикл"));
        }
        clip = json!({"count":16,"fps":16,"loopStart":0});
    }
    for n in nodes {
        let next = match kind(n) {
            "sequence" => frame::sequence(&mut n.clone(), 0)?,
            "animated" => {
                json!({"count":list(&n["frames"])?.len(),"fps":n["values"][5],"loopStart":if val(n,6)!=0.{val(n,7)-1.}else{-1.}})
            }
            _ => continue,
        };
        if !clip.is_null()
            && ["count", "fps", "loopStart"]
                .iter()
                .any(|&k| clip[k].as_f64() != next[k].as_f64())
        {
            return Err(Error::other(
                "Синхронизируйте количество кадров, скорость и повтор",
            ));
        }
        clip = next;
    }
    Ok(clip)
}
impl Graph {
    pub(super) fn compile(&self) -> R<V> {
        let out = self.node(self.out);
        let (mut key, mut alpha) = (port(out, 0), port(out, 1));
        let mut p = [
            0., 0., 0., 0., 1., 1., 0., 0., 0., 0., 0., 0., 1., 1., 1., 0., 1., 1., 1., 0., 0.8,
            0., 0., 0., 0., 0., -1., 0.5,
        ];
        let (mut normal, mut second, mut mask, mut projected) = (0, 0, 0, 0);
        let mut layer = [0f64; 4];
        let mut reflection = None;
        let mut motion = None;
        let mut masked = false;
        let mut last = 13;
        while let Some(i) = stage(self.node(key)) {
            let n = self.node(key);
            let t = kind(n);
            let v = |k| val(n, k);
            if i >= last
                && !(motion.is_some()
                    && matches!(t, "environment" | "specular")
                    && p[3] == 0.
                    && layer[0] == 0.)
            {
                return Err(Error::other("Неверный порядок преобразований материала"));
            }
            last = last.min(i);
            match t {
                "wave" | "spin" => motion = Some(n),
                "scale" => p[4..8].copy_from_slice(&[v(0), v(1), v(2), v(3)]),
                "pan" => {
                    p[0] = v(0);
                    p[1] = v(1)
                }
                "rotate" => p[2] = v(0),
                "oscillate" => {
                    for j in 0..4 {
                        p[8 + j] = v(j)
                    }
                    p[24] = v(4);
                    p[25] = v(5)
                }
                "envOpacity" => {
                    let env = self.node(port(n, 1));
                    if layer[0] != 0. || kind(env) != "environment" || val(env, 0) != 1. {
                        return Err(Error::other("Для прозрачности нужен отдельный TexEnvMap"));
                    }
                    layer = [-11., 0., 2., 0.];
                    second = port(env, 0)
                }
                "environment" => p[3] = v(0),
                "specular" | "overlay" => {
                    if t == "specular" && layer[0] == -11. {
                        projected = second
                    } else if layer[0] != 0. {
                        if t != "overlay" || layer[0] != -1. {
                            return Err(Error::other("Недопустимая комбинация слоёв"));
                        }
                        reflection = Some((second, mask, layer[1]));
                    }
                    let src = self.node(port(n, 1));
                    layer = match (t, kind(src)) {
                        ("specular", "environment") => [-1., v(0), 3., 0.],
                        ("overlay", "pan") => [-2., val(src, 0), 3., val(src, 1)],
                        ("overlay", "environment") => [-3., 0., 3., 0.],
                        _ => return Err(Error::other("Проверьте вход TexEnvMap или TexPanner")),
                    };
                    if kind(src) == "environment" && val(src, 0) != 1. {
                        return Err(Error::other(
                            "Для отдельного слоя TexEnvMap установите отражение 1",
                        ));
                    }
                    second = port(src, 0);
                    mask = port(n, 2)
                }
                "fade" | "fadeLinear" => tint(&mut p, n)?,
                "normal" => {
                    normal = port(n, 1);
                    p[23] = v(0)
                }
                "shader" => {
                    p[20] = v(0);
                    p[21] = v(1)
                }
                "emissive" => p[22] = v(0),
                "blend" => {
                    p[26] = v(0);
                    p[27] = v(1)
                }
                _ => return Err(invalid()),
            }
            key = port(n, 0);
        }
        if let Some((_, _, strength)) = reflection {
            if p[3] != 0. {
                return Err(Error::other(
                    "Для двух слоёв нужны исходные UV основной карты",
                ));
            }
            p[3] = strength / 16.;
            layer = [
                if layer[0] == -2. { -5. } else { -6. },
                layer[1],
                5.,
                layer[3],
            ];
        }
        if projected != 0 {
            layer = [-19., layer[1], 4., 0.]
        }
        if let Some(n) = motion {
            if (layer[0] != 0. && layer[0] != -1.) || [0, 1, 2, 10, 11].iter().any(|&i| p[i] != 0.)
            {
                return Err(Error::other(
                    "Для движения по осям требуется отдельная развёртка",
                ));
            }
            let v = |i| val(n, i);
            let count = if layer[0] == 0. { 1. } else { 3. };
            for i in 0..4 {
                p[i + 8] = v(i + 2)
            }
            p[24] = v(6);
            if kind(n) == "wave" {
                layer = [-12., v(0) + 4. * v(1), count, layer[1]];
                p[25] = v(7)
            } else {
                layer = [-13., v(0), count, layer[1]];
                p[2] = v(1)
            }
            let len = list(&n["values"])?.len();
            p[0] = v(len.saturating_sub(2));
            p[1] = v(len.saturating_sub(1));
        }
        let ch = self.node(alpha);
        if kind(ch) == "channel" && val(ch, 0) == 3. && kind(self.node(port(ch, 0))) == "vertex" {
            if layer[0] != 0. {
                return Err(Error::other("Для альфы вершин требуется отдельный слой"));
            }
            layer = [-15., 0., 1., 0.];
            alpha = 0
        }
        let base = self.node(key);
        let t = kind(base);
        let (op, mode, gain, invert) = (val(base, 0), val(base, 1), val(base, 2), val(base, 3));
        let vertex = t == "vertexMix" && kind(self.node(port(base, 2))) == "vertex";
        let mut uv = self.required.first().copied().unwrap_or(0);
        let mut secondary = None;
        let mut mask_uv = None;
        let mut pair = None;
        if self.required.len() <= 1 {
            if vertex && layer[0] == -1. {
                pair = Some((-16., op))
            }
            if t == "combine" && (layer[0] == 0. || layer[0] == -1.) && mode == 3. && gain == 1. {
                let b = self.node(port(base, 1));
                if op == 5. && matches!(kind(b), "fade" | "fadeLinear") {
                    tint(&mut p, b)?;
                    masked = true;
                    if layer[0] != 0. {
                        reflection = Some((second, mask, layer[1]))
                    }
                    layer = [
                        -14.,
                        invert,
                        if reflection.is_some() { 5. } else { 3. },
                        layer[1],
                    ];
                    key = port(base, 0);
                    second = port(b, 0);
                    mask = port(base, 2);
                } else if (op == 2. || op == 3.) && kind(b) == "pan" {
                    if layer[0] != 0. {
                        if p[3] != 0. {
                            return Err(Error::other("Конфликт отражений"));
                        }
                        reflection = Some((second, mask, layer[1]));
                        p[3] = layer[1] / 16.;
                    }
                    layer = [
                        if op == 2. { -20. } else { -21. },
                        val(b, 0),
                        if reflection.is_some() { 4. } else { 2. },
                        val(b, 1),
                    ];
                    key = port(base, 0);
                    second = port(b, 0);
                    mask = 0
                }
            }
        } else {
            let src = self.original.get(&key).ok_or_else(invalid)?;
            let a = self.channel(port(src, 0))?;
            let b = self.channel(port(src, 1))?;
            let m = self.channel(port(src, 2))?;
            let ach = self.channel(port(out, 1))?;
            let same = port(out, 1) == 0 || ach == a;
            if layer[0] == -1. && self.required.len() == 2 && normal == 0 {
                let mc = self.channel(mask)?;
                if a.is_some()
                    && b.is_some()
                    && a != b
                    && same
                    && (mc == a || self.channels(mask)?.is_empty())
                {
                    if t == "combine" && op == 2. && mode == 3. {
                        pair = Some((-18., gain))
                    }
                    if vertex {
                        pair = Some((-17., op))
                    }
                    if pair.is_some() {
                        uv = a.unwrap_or(0);
                        secondary = b
                    }
                } else if t == "texture"
                    && mc.is_some()
                    && mc != self.channel(key)?
                    && (port(out, 1) == 0 || ach == self.channel(key)?)
                {
                    uv = self.channel(key)?.unwrap_or(0);
                    secondary = mc;
                    layer = [-22., layer[1], 3., 0.]
                }
            }
            if layer[0] == 0.
                && normal == 0
                && same
                && self.required.len() <= 3
                && a.is_some()
                && b.is_some()
            {
                if t == "combine" && mode == 3. && op == 2. && a != b {
                    layer = [-8., gain, 2., 0.]
                }
                if t == "combine" && mode == 3. && op == 5. && m.is_some() {
                    if m != a && m != b {
                        mask_uv = m
                    }
                    layer = [
                        -9.,
                        if gain == 1. {
                            invert
                        } else {
                            2. + gain + 5. * invert
                        },
                        3.,
                        if mask_uv.is_some() {
                            2.
                        } else if m == b {
                            1.
                        } else {
                            0.
                        },
                    ];
                    mask = port(base, 2);
                }
                if vertex {
                    layer = [-10., op, 2., 0.]
                }
                if layer[0] != 0. {
                    uv = a.unwrap_or(0);
                    secondary = b;
                    key = port(base, 0);
                    second = port(base, 1)
                }
            }
        }
        if let Some((code, k)) = pair {
            reflection = Some((second, mask, layer[1]));
            layer = [code, k, 4., layer[1]];
            key = port(base, 0);
            second = port(base, 1);
            mask = 0
        }
        if secondary.is_none() && layer[0] != -16. && matches!(t, "vertex" | "vertexMix") {
            if layer[0] != 0. {
                return Err(Error::other("VertexColor требует отдельного профиля"));
            }
            if t == "vertexMix" {
                if !vertex {
                    return Err(Error::other("Подключите VertexColor"));
                }
                layer = [-4., op, 2., 0.];
                key = port(base, 0);
                second = port(base, 1);
            } else {
                if port(out, 1) != 0 {
                    return Err(Error::other("VertexColor уже содержит альфу"));
                }
                layer = [-7., 0., 1., 0.];
            }
        }
        let mut sampled = V::Null;
        let mut color = self.bake(key, alpha, layer[0] == -7., Some(&mut sampled))?;
        let mut result = json!({"normal":null,"profile":null});
        if normal != 0 {
            let map = self.bake(normal, 0, false, None)?;
            if map.iter().any(timed) {
                return Err(Error::other("Для нормалей нужна статичная карта"));
            }
            result["normal"] = V::Array(map)
        }
        let mut animation = clock(&color, &sampled)?;
        if layer[0] == -12.
            && layer[2] == 1.
            && !animation.is_null()
            && color.len() == 2
            && kind(&color[0]) == "animated"
            && p[3] == 0.
        {
            let tex = &mut color[0];
            let mut sample = tex.clone();
            sample["transforms"] = json!([motion]);
            sample["fps"] = animation["fps"].clone();
            let frames = (0..list(&tex["frames"])?.len())
                .map(|i| frame::sample(&sample, i))
                .collect::<R<Vec<_>>>()?;
            tex["type"] = json!("waveFrames");
            tex["uvFrames"] = V::Array(frames);
            sampled = animation.clone();
            layer = [0.; 4];
            for i in [0, 1, 8, 9, 10, 11, 24, 25] {
                p[i] = 0.
            }
        }
        if layer[0] != 0. {
            let mut extra = vec![];
            if second != 0 {
                extra.push(self.bake(second, 0, false, None)?)
            }
            if mask != 0 {
                extra.push(self.bake(
                    mask,
                    if layer[0] == -9. || masked { 0 } else { mask },
                    false,
                    None,
                )?)
            }
            if projected != 0 {
                extra.push(self.bake(projected, 0, false, None)?)
            }
            if let Some((second, mask, _)) = reflection {
                extra.push(self.bake(second, 0, false, None)?);
                extra.push(self.bake(mask, mask, false, None)?)
            }
            let count = animation["count"].as_u64().unwrap_or_default() as usize;
            if animation["loopStart"].as_f64() == Some(0.)
                && count > 0
                && count <= 64
                && layer[0] == -1.
                && !extra.iter().flatten().any(timed)
            {
                layer = [
                    -23.,
                    animation["fps"].as_f64().ok_or_else(invalid)?,
                    (count + 2) as f64,
                    layer[1],
                ];
                let mut frames = Vec::new();
                for i in 0..count {
                    let mut nodes = color.clone();
                    for n in &mut nodes {
                        match kind(n) {
                            "fire" => n["phase"] = json!(i as f64 / count as f64),
                            "sequence" => {
                                n["clip"] = frame::sequence(n, i)?;
                            }
                            "animated" => {
                                n["type"] = json!("texture");
                                n["image"] = n["frames"][i].clone();
                                n["values"].as_array_mut().ok_or_else(invalid)?.truncate(5)
                            }
                            "sampleUV" => {
                                n["values"] = frame::sample(n, i)?;
                                n["type"] = json!("texture")
                            }
                            _ => {}
                        }
                    }
                    frames.push(nodes);
                }
                color = frames.remove(0);
                frames.append(&mut extra);
                extra = frames;
                animation = V::Null;
            }
            if !animation.is_null()
                || extra
                    .iter()
                    .flatten()
                    .any(|n| timed(n) && n["phase"].is_null())
            {
                return Err(Error::other(
                    "Второй слой и Animated Texture требуют разных массивов",
                ));
            }
            // Modes and layer counts are also read as integer keys by slot
            // selection and static export. Keep fractional shader parameters.
            result["layers"] = V::Array(
                layer
                    .into_iter()
                    .map(|n| {
                        if n.fract() == 0. && n.abs() <= 9_007_199_254_740_991. {
                            json!(n as i64)
                        } else {
                            json!(n)
                        }
                    })
                    .collect(),
            );
            result["extra"] = json!(extra);
        }
        result["color"] = V::Array(color);
        if !sampled.is_null() {
            result["sampled"] = sampled
        }
        if uv != 0 {
            result["uvChannel"] = json!(uv)
        }
        if secondary.is_some() {
            result["secondaryUV"] = json!(secondary)
        } else if self.required.len() > 1 {
            result["missingUV"] = json!(self.required)
        }
        if mask_uv.is_some() {
            result["maskUV"] = json!(mask_uv)
        }
        if last != 13 || !animation.is_null() || layer[0] != 0. {
            result["profile"] = json!(p)
        }
        if !animation.is_null() {
            result["animation"] = animation
        }
        Ok(result)
    }
}
