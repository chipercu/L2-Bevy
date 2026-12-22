use super::*;

pub(super) fn select(client: &Path, warnings: &mut Vec<String>) -> R<(Vec<Source>, usize)> {
    let mut actors = vec![];
    for map in ["17_22.unr", "17_23.unr"] {
        match package(&client.join("Maps").join(map))
            .and_then(|(_, data, _)| Ok(inventory::actors(&data)?))
        {
            Ok(mut a) => actors.append(&mut a),
            Err(e) => warnings.push(format!("{map} · {e}")),
        }
    }
    let wanted: HashSet<_> = actors
        .iter()
        .filter_map(|a| a.target.as_ref()?.split('.').next())
        .collect();
    let mut sources = vec![];
    let dir = client.join("StaticMeshes");
    for file in names(&dir, ".usx")? {
        let stem = &file[..file.len() - 4];
        if !wanted.contains(stem.to_lowercase().as_str()) {
            continue;
        }
        let scan = || -> R<Source> {
            let (hash, data, bytes) = package(&dir.join(&file))?;
            Ok(Source {
                file: file.clone(),
                hash,
                bytes,
                decoded: data.len(),
                models: inventory::meshes(&data, stem)?,
            })
        };
        match scan() {
            Ok(s) => sources.push(s),
            Err(e) => warnings.push(format!("{file} · {e}")),
        }
    }
    let mut lookup = HashMap::new();
    for (i, s) in sources.iter().enumerate() {
        for (k, (_, name)) in s.models.iter().enumerate() {
            lookup
                .entry(name.to_lowercase())
                .and_modify(|x| *x = None)
                .or_insert(Some((i, k)));
        }
    }
    let mut input = vec![];
    word(&mut input, sources.len());
    word(&mut input, actors.len());
    let mut unlinked = 0;
    let mut rows = vec![];
    for a in actors {
        let found = a.target.and_then(|p| lookup.get(&p).copied().flatten());
        if !a.in_level || (!a.resolved_local && found.is_none()) {
            unlinked += 1
        }
        if let Some((i, k)) = found {
            word(&mut input, i + 1);
            word(&mut input, sources[i].models[k].0 as usize);
        } else {
            input.extend([0; 8])
        }
        rows.push(found);
    }
    let mut out = vec![];
    mesh_plan::export(&input[..], &mut out)?;
    let mut r = &out[..];
    for s in &mut sources {
        let mut selected = vec![];
        for _ in 0..take(&mut r)? {
            let (_, k) = rows[take(&mut r)?].ok_or("invalid plan")?;
            selected.push(s.models[k].clone())
        }
        s.models = selected;
    }
    sources.retain(|s| !s.models.is_empty());
    if sources.is_empty() {
        return Err(format!("Нет моделей USX. {}", warnings.join(", ")).into());
    }
    Ok((sources, unlinked))
}
pub(super) fn boundaries(sources: &[Source]) -> R<Vec<u8>> {
    let mut input = vec![];
    word(&mut input, sources.len());
    for s in sources {
        word(&mut input, s.bytes);
        word(&mut input, s.decoded)
    }
    let mut out = vec![];
    mesh_plan::batches(&input[..], &mut out)?;
    Ok(out)
}
