use super::*;
use std::collections::{HashSet, VecDeque};
#[derive(Default)]
pub struct Logs {
    last: u64,
    size: usize,
    events: VecDeque<(usize, V)>,
}
impl Logs {
    pub fn add(&mut self, source: &str, text: &str, phase: &str) {
        let at = std::time::UNIX_EPOCH
            .elapsed()
            .unwrap_or_default()
            .as_millis() as u64;
        let mut rest = text;
        while !rest.is_empty() {
            let n = rest.floor_char_boundary(rest.len().min(8192));
            let (chunk, next) = rest.split_at(n);
            rest = next;
            self.last += 1;
            self.size += n;
            self.events.push_back((
                n,
                json!({"id":self.last,"at":at,"source":source,"phase":phase,"text":chunk}),
            ));
            while self.size > 240000 {
                self.size -= self.events.pop_front().unwrap().0
            }
        }
    }
    pub fn read(&self, after: u64) -> V {
        let first = self.last + 1 - self.events.len() as u64;
        let mut entries = vec![];
        let mut size = 0;
        for (n, v) in &self.events {
            if v["id"].as_u64().unwrap() <= after {
                continue;
            }
            size += n;
            if size > 64000 {
                break;
            }
            entries.push(v)
        }
        json!({"entries":entries,"firstId":first,"lastId":self.last,"truncated":after>0&&after<first-1})
    }
}
fn array(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub fn analyze(result: &V) -> V {
    let mut errors = vec![];
    let mut reports = vec![];
    let mut seen = HashSet::new();
    let mut types: Vec<(&str, usize)> = vec![];
    let rows = if result["reports"].is_array() {
        array(&result["reports"])
    } else {
        std::slice::from_ref(result)
    };
    for row in rows {
        let textures = &row["textures"];
        let mut r = json!({"map":row["map"],"output":row["output"],"warnings":array(&row["warnings"]).iter().take(20).collect::<Vec<_>>()});
        if !textures.is_null() {
            r["total"] = textures["total"].clone();
            r["success"] = textures["success"].clone();
            r["failed"] = json!(array(&textures["errors"]).len())
        }
        reports.push(r);
        for e in array(&textures["errors"]) {
            let id = e["ref"].as_str().unwrap_or_default();
            let reason = e["error"].as_str().unwrap_or("Unknown");
            if seen.insert((id, reason)) {
                errors.push(json!({"ref":id,"error":reason,"package":id.split('.').next()}));
                if let Some(item) = types.iter_mut().find(|(key, _)| *key == reason) {
                    item.1 += 1
                } else {
                    types.push((reason, 1))
                }
            }
        }
    }
    types.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    json!({"errors":errors,"types":types,"reports":reports})
}
pub fn page(index: &V, q: &str) -> V {
    let filter = query(q, "q")
        .to_lowercase()
        .chars()
        .take(200)
        .collect::<String>();
    let kind = query(q, "type");
    let offset = query(q, "offset").parse().unwrap_or(0usize);
    let rows = array(&index["errors"])
        .iter()
        .filter(|e| {
            (kind.is_empty() || e["error"] == kind)
                && (filter.is_empty()
                    || format!(
                        "{} {}",
                        e["ref"].as_str().unwrap_or_default(),
                        e["error"].as_str().unwrap_or_default()
                    )
                    .to_lowercase()
                    .contains(&filter))
        })
        .collect::<Vec<_>>();
    json!({"total":rows.len(),"offset":offset,"rows":rows.iter().skip(offset).take(50).collect::<Vec<_>>(),"types":array(&index["types"]).iter().take(100).collect::<Vec<_>>(),"reports":array(&index["reports"])})
}
#[test]
fn cursor_and_retention() {
    let mut log = Logs::default();
    log.add("BSP", "first", "compile");
    log.add("EXPORT", "second", "done");
    assert_eq!(log.read(1)["entries"][0]["text"], "second");
    log.add("BSP", &"я".repeat(180000), "compile");
    let mut cursor = 1;
    assert_eq!(log.read(cursor)["truncated"], true);
    loop {
        let page = log.read(cursor);
        let entries = array(&page["entries"]);
        if entries.is_empty() {
            break;
        }
        for e in entries {
            let id = e["id"].as_u64().unwrap();
            assert!(id > cursor);
            cursor = id
        }
    }
    assert_eq!(cursor, log.last)
}
#[test]
fn filter_duplicate_errors() {
    let row = json!({"map":"A","textures":{"errors":[{"ref":"T.A","error":"Bad data"}]}});
    let v = analyze(&json!({"reports":[row,row]}));
    assert_eq!(page(&v, "q=t.a&type=Bad+data")["total"], 1);
    assert_eq!(page(&v, "q=missing")["total"], 0);
}
