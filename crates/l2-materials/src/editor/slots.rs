//! Decide automatic mesh slot bindings before applying user edits.
use super::*;

pub(super) fn slots(rows: &V) -> R<V> {
    let mut result = Vec::new();
    for row in list(rows)? {
        let bound = row["bound"] == true;
        let vertex = matches!(row["layer"].as_i64(), Some(-4 | -7 | -10 | -15 | -16 | -17));
        let channel = list(&row["channels"])?
            .iter()
            .map(|v| v.as_u64().unwrap_or(0))
            .max()
            .unwrap_or(0);
        let uv = channel >= row["uvSets"].as_u64().unwrap_or(1);
        let action = if bound && !uv && (!vertex || row["colors"] == true) {
            "graph"
        } else if row["existing"] == true {
            "keep"
        } else if row["fallback"] == true {
            if row["rgb"] == true { "rgb" } else { "surface" }
        } else {
            "missing"
        };
        let reason = if uv {
            json!("uv")
        } else if vertex {
            json!("vertex")
        } else {
            row["reason"].clone()
        };
        let mut decision = json!({"action":action});
        if uv {
            decision["channel"] = json!(channel)
        }
        if action == "missing" {
            decision["reason"] = reason.clone();
            let label = match reason.as_str().unwrap_or_default() {
                "uv" => "Нет подходящих UV",
                "vertex" => "Нет цвета вершин",
                "missing-package" => "Не найден пакет",
                "missing-object" => "Не найден объект",
                "class-mismatch" => "Не совпадает класс объекта",
                "budget" => "Превышен лимит карты",
                other => other,
            };
            decision["label"] = json!(row["message"].as_str().unwrap_or(label))
        }
        result.push(decision)
    }
    Ok(V::Array(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slot_priority_and_fallbacks() {
        let rows = json!([
        {"bound":true,"channels":[0,1,2],"uvSets":3,"layer":-4,"colors":true},
        {"bound":true,"channels":[0,1,2],"uvSets":2,"layer":-4},
        {"bound":true,"channels":[],"layer":-17},
        {"bound":true,"channels":[2],"existing":true,"fallback":true},
        {"channels":[],"fallback":true,"rgb":true},
        {"channels":[],"fallback":true},
        {"channels":[],"reason":"budget","message":"custom"}
        ]);
        let out = slots(&rows).unwrap();
        assert_eq!(out[0]["action"], "graph");
        assert_eq!(out[1]["reason"], "uv");
        assert_eq!(out[1]["channel"], 2);
        assert_eq!(out[2]["reason"], "vertex");
        assert_eq!(out[3]["action"], "keep");
        assert_eq!(out[4]["action"], "rgb");
        assert_eq!(out[5]["action"], "surface");
        assert_eq!(out[6]["label"], "custom");
    }
}

// The caller resolves identifiers in the immutable revision. Do not derive a
// material or a texture from a file name.
pub(super) fn bindings(rows: &V) -> R<V> {
    let mut out = vec![];
    for row in list(rows)? {
        let slot = row["slot"].as_u64().ok_or_else(invalid)?;
        if row["empty"] == true {
            out.push(json!({"slot":slot,"empty":true,"preview":"unassigned"}));
            continue;
        }
        if !hex(&row["digest"], 64) {
            return Err(Error::other("Нет сборки текстуры"));
        }
        let mut entry =
            json!({"slot":slot,"id":row["id"],"texture":row["texture"],"digest":row["digest"]});
        if row["shader"] == true {
            if row["type"] != "mask" && row.get("type").is_some() {
                entry["preview"] = row["type"].clone()
            }
            if entry["preview"] == "layerPreview" {
                if let Some(mode) = row.get("mode") {
                    entry["mode"] = mode.clone()
                }
            } else if row["outputBlending"] == 1 {
                entry["mode"] = json!("cutout")
            }
            if !hex(&row["material"], 64) {
                return Err(invalid());
            }
            entry["material"] = row["material"].clone();
        } else if row["alpha"] == true {
            let mode = if field(row, "bMasked")? == true && field(row, "bAlphaTexture")? != true {
                "cutout"
            } else {
                row["ir"]["direct"].as_str().unwrap_or("")
            };
            entry["preview"] = match mode {
                "blend" => json!("textureAlpha"),
                "rgb" => json!("textureRgb"),
                "cutout" => {
                    let threshold = field(row, "AlphaRef")?;
                    if !threshold.is_null() && !threshold.as_u64().is_some_and(|n| n <= 255) {
                        return Err(Error::other("Недопустимый AlphaRef"));
                    }
                    entry["alphaRef"] = threshold.clone();
                    json!("textureCutout")
                }
                _ => return Err(Error::other("Нет режима прямой текстуры")),
            };
        }
        out.push(entry)
    }
    Ok(V::Array(out))
}

#[test]
fn catalog_bindings_keep_alpha_and_layer_mode() {
    let digest = "a".repeat(64);
    let rows = json!([{"slot":0,"empty":true},{"slot":1,"digest":digest,"alpha":true,"ir":{"tags":[{"name":"bMasked","value":true},{"name":"AlphaRef","value":120}]}},{"slot":2,"digest":digest,"shader":true,"material":digest,"type":"layerPreview","mode":"rgb"}]);
    let out = bindings(&rows).unwrap();
    assert_eq!(out[0]["preview"], "unassigned");
    assert_eq!(out[1]["alphaRef"], 120);
    assert_eq!(out[1]["preview"], "textureCutout");
    assert_eq!(out[2]["mode"], "rgb");
    assert!(bindings(&json!([{"slot":0,"digest":digest,"alpha":true}])).is_err());
}
