//! Validate all accepted material graphs before promoting the first staged texture.
use super::*;
use std::collections::HashSet;

pub(super) fn finish(q: &V) -> R<V> {
    let mut seen = HashSet::new();
    let mut used = Vec::new();
    let resources = &q[2];
    let mut models = HashSet::new();
    for m in list(&q[1])? {
        let id = text(&m[0])?;
        if !models.insert(id) {
            return Err(invalid());
        }
        for link in list(&m[1])? {
            if link["status"] == "null" && link["ref"] == 0 && link["targetId"].is_null() {
                continue;
            }
            let key = text(&link["targetId"])?;
            let a = &resources[key];
            if seen.insert(key) {
                used.push(key)
            }
            if a["kind"] == "material" {
                let input = text(&a["surface"]["texture"])
                    .map_err(|_| Error::other("Нет входа материала"))?;
                if resources[input]["kind"] != "texture" {
                    return Err(Error::other("Нет текстуры материала"));
                }
                if seen.insert(input) {
                    used.push(input)
                }
            }
        }
    }
    let mut promote = vec![];
    for id in used {
        let a = &resources[id];
        if a["cached"] == true {
            continue;
        }
        if a["staged"] != true || a["surface"].is_null() {
            return Err(Error::other("Неполный набор материалов"));
        }
        if a["kind"] == "texture"
            && (a["surface"]["type"] != "texture" || a["surface"]["format"] == "G16")
        {
            return Err(Error::other("Неверная цветовая текстура"));
        }
        promote.push(id)
    }
    Ok(json!(promote))
}
#[test]
fn shared_leaf_once_and_missing_input() {
    let mut q = json!([null,[["a",[{"targetId":"s"},{"targetId":"t"}]],["b",[{"targetId":"s"}]]],{
    "s":{"kind":"material","surface":{"texture":"t"},"cached":true},
    "t":{"kind":"texture","surface":{"type":"texture"},"staged":true}
    }]);
    assert_eq!(finish(&q).unwrap(), json!(["t"]));
    q[2]["t"]["staged"] = json!(false);
    assert!(finish(&q).is_err());
}
