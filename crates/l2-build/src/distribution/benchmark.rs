//! Model whole-pack vs per-blob requests for identical content sets.
use super::*;
use std::collections::BTreeSet;
type Set = BTreeSet<String>;
fn required(m: &V) -> R<Set> {
    ensure(stored_content(m)? == m["contentVersion"], "Invalid version")?;
    let mut required = Set::new();
    let mut paths = HashMap::new();
    for a in list(&m["assets"])? {
        let name = field(a, "path")?;
        let id = field(a, "sha256")?;
        paths.insert(name, id);
        if m["schema"] == 1
            && !(name.starts_with("world/prepared-v1/") || name.contains("/terrain/chunks/"))
        {
            required.insert(id.into());
        }
    }
    if m["schema"] == 2 {
        for p in list(&m["packages"])?
            .iter()
            .filter(|p| p["required"] == true)
        {
            for name in list(&p["paths"])? {
                required.insert(
                    paths
                        .get(name.as_str().ok_or("path")?)
                        .ok_or("unknown required path")?
                        .to_string(),
                );
            }
        }
    }
    Ok(required)
}
pub fn model(m: &V, index: &V, previous: Option<&V>) -> R<V> {
    let launch = required(m)?;
    packs::index(m, index)?;
    let mut sizes = HashMap::new();
    let mut all = Set::new();
    let mut mapping = HashMap::new();
    for a in list(&m["assets"])? {
        let id = field(a, "sha256")?;
        sizes.insert(id, integer(&a["bytes"])?);
        all.insert(id.to_owned());
    }
    for p in list(&index["packs"])? {
        let ids = list(&p["blobs"])?
            .iter()
            .map(|v| v.as_str().ok_or("invalid pack member"))
            .collect::<Result<Vec<_>, _>>()?;
        let install = ids.iter().all(|x| launch.contains(*x));
        for id in ids {
            mapping.insert(id, (field(p, "sha256")?, integer(&p["bytes"])?, install));
        }
    }
    let scenario = |name: &str, wanted: &Set, cached: &Set, install: bool| -> R<V> {
        let (mut blob, mut pack, mut client) = (0u128, 0u128, 0u128);
        let (mut count, mut packs, mut requests) = (0, 0, 0);
        let mut selected = HashSet::new();
        for id in wanted.difference(cached) {
            let size = *sizes.get(id.as_str()).ok_or("missing asset")? as u128;
            count += 1;
            blob += size;
            if let Some(&(key, len, eligible)) = mapping.get(id.as_str()) {
                let first = selected.insert(key);
                if first {
                    pack += len as u128;
                    packs += 1;
                }
                if install && eligible {
                    if first {
                        client += len as u128;
                        requests += 1
                    }
                    continue;
                }
            } else {
                pack += size;
                packs += 1
            }
            client += size;
            requests += 1;
        }
        ensure(
            pack >= blob && client >= blob && pack.max(client) <= 9_007_199_254_740_991,
            "invalid byte totals",
        )?;
        Ok(
            json!({"name":name,"missing":count,"blobRequests":count,"blobBytes":blob,"packRequests":packs,"packBytes":pack,"extraBytes":pack-blob,"clientRequests":requests,"clientBytes":client,"clientExtraBytes":client-blob}),
        )
    };
    let empty = Set::new();
    let sample = |s: &Set, n| s.iter().step_by(n).cloned().collect::<Set>();
    let mut scenarios = vec![
        scenario("cold-full", &all, &empty, false)?,
        scenario("cold-launcher", &launch, &empty, true)?,
        scenario("warm-full", &all, &all, false)?,
        scenario("half-cached", &all, &sample(&all, 2), false)?,
        scenario("sparse-streaming", &sample(&all, 10), &empty, false)?,
        scenario("partial-launcher", &launch, &sample(&launch, 2), true)?,
    ];
    if let Some(old) = previous.filter(|p| !p.is_null()) {
        scenarios.push(scenario(
            "release-update-launcher",
            &launch,
            &required(old)?,
            true,
        )?)
    }
    Ok(
        json!({"schema":1,"contentVersion":m["contentVersion"],"model":"whole-pack fetch, no eviction, no retries, per-scenario deduplication; client fields model sequential OPFS installation of required-only packs, lazy reads use blobs","scenarios":scenarios}),
    )
}
pub fn run(args: &[String]) -> R<()> {
    let data = if args == ["-"] {
        serde_json::from_reader(io::stdin().take(128 << 20))?
    } else {
        ensure(
            (2..=3).contains(&args.len()),
            "Expected manifest, transport and optional previous manifest",
        )?;
        V::Array(args.iter().map(|a| doc(Path::new(a))).collect::<R<_>>()?)
    };
    let result = model(&data[0], &data[1], data.get(2))?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
