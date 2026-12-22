//! Select bounded trial batches. Indices refer to the original plan.
use super::*;
fn bad() -> Error {
    Error::other("Проверьте состав и целостность плана")
}
fn valid(p: &V) -> bool {
    let file = s(&p["file"]).to_ascii_lowercase();
    let Some((dir, name)) = file.split_once('/') else {
        return false;
    };
    let hash = s(&p["hash"]);
    matches!(dir, "staticmeshes" | "systextures" | "textures")
        && name.len() > 4
        && (name.ends_with(".usx") || name.ends_with(".utx"))
        && !name
            .chars()
            .any(|c| c < ' ' || matches!(c, '/' | '\\' | ':'))
        && hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        && (36..=256 * 1024 * 1024).contains(&n(&p["bytes"]))
        && s(&p["error"]).is_empty()
}
pub(super) fn groups(q: &V) -> io::Result<Vec<Vec<usize>>> {
    let rows = q["packages"].as_array().ok_or_else(bad)?;
    let mut index = HashMap::new();
    let mut candidates = vec![];
    for (i, p) in rows.iter().enumerate() {
        let file = s(&p["file"]);
        if index.insert(file, i).is_some() {
            return Err(Error::other("Повтор пакета в плане"));
        }
        if n(&p["mesh"]) > 0 && file.to_ascii_lowercase().ends_with(".usx") {
            candidates.push(i)
        }
    }
    // The caller supplies English collation ranks for equal sizes.
    candidates.sort_by_key(|&i| (n(&rows[i]["bytes"]), n(&rows[i]["rank"])));
    let closure = |root: usize| -> io::Result<Vec<usize>> {
        let mut group = vec![root];
        let mut seen = HashSet::from([root]);
        let mut k = 0;
        while k < group.len() {
            let p = &rows[group[k]];
            if !valid(p) {
                return Err(bad());
            }
            for file in p["dependencies"].as_array().ok_or_else(bad)? {
                let &j = index.get(s(file)).ok_or_else(bad)?;
                if seen.insert(j) {
                    group.push(j)
                }
            }
            k += 1;
        }
        Ok(group)
    };
    let selection = q["selection"].as_array().ok_or_else(bad)?;
    if selection.len() > 16 || selection.iter().collect::<HashSet<_>>().len() != selection.len() {
        return Err(Error::other("Выберите до 16 разных пакетов"));
    }
    if !selection.is_empty() {
        return selection
            .iter()
            .map(|key| {
                let mut found = candidates.iter().filter(|&&i| rows[i]["hash"] == *key);
                match (found.next(), found.next()) {
                    (Some(&i), None) => closure(i),
                    _ => Err(Error::other("Выбранный пакет отсутствует или неоднозначен")),
                }
            })
            .collect();
    }
    let len = candidates.len();
    if len == 0 {
        return Err(Error::other("В плане нет моделей USX"));
    }
    let mut sample = vec![];
    for i in 0..4 {
        let part = &candidates[i * len / 4..(i + 1) * len / 4];
        if part.is_empty() {
            continue;
        }
        let widest = part
            .iter()
            .rev()
            .max_by_key(|&&j| list(&rows[j]["dependencies"]).len())
            .unwrap();
        sample.extend([part[part.len() / 2], part[part.len() - 1], *widest]);
    }
    let mut max = 0;
    let mut largest = candidates[0];
    for &i in &candidates {
        let size = closure(i)?
            .iter()
            .map(|&j| n(&rows[j]["bytes"]))
            .sum::<u64>();
        if size > max {
            max = size;
            largest = i
        }
    }
    sample.push(largest);
    for key in ["qualified", "review", "dependencies"] {
        if let Some(&i) = candidates.iter().find(|&&i| match key {
            "dependencies" => list(&rows[i][key]).is_empty(),
            "review" => rows[i][key] == true,
            _ => n(&rows[i][key]) > 0,
        }) {
            sample.push(i)
        }
    }
    let mut seen = HashSet::new();
    sample
        .into_iter()
        .filter(|i| seen.insert(*i))
        .map(closure)
        .collect()
}
#[test]
fn reject_missing_dependency() {
    let q = json!({"selection":[],"packages":[{"file":"StaticMeshes/A.usx","hash":"a".repeat(64),"bytes":100,"mesh":1,"dependencies":["Textures/B.utx"]}]});
    assert!(groups(&q).is_err())
}
