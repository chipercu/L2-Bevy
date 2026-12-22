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
