//! Synthetic, externally staged releases for the Docker isolation and rollover tests.
use super::*;
use ring::{rand::SystemRandom, signature::Ed25519KeyPair};

fn put(path: &Path, b: &[u8]) -> R<()> {
    fs::create_dir_all(path.parent().ok_or("missing parent")?)?;
    fs::File::create_new(path)?.write_all(b)?;
    Ok(())
}
fn record(name: &str, b: &[u8]) -> R<V> {
    Ok(json!({"name":name,"bytes":b.len(),"sha256":hash(b)?}))
}
pub(super) fn create(base: &Path) -> R<()> {
    safe(base)?;
    let base = base.canonicalize()?;
    ensure(
        !inside(&env::current_dir()?.canonicalize()?, &base)
            && fs::read_dir(&base)?.next().is_none(),
        "Expected an empty external test directory",
    )?;
    let der = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(|_| "fixture key")?;
    let key = Ed25519KeyPair::from_pkcs8(der.as_ref()).map_err(|_| "fixture key")?;
    let public = signature::public(&key);
    put(&base.join("trust/public.der"), &public)?;
    fs::create_dir(base.join("state"))?;
    let asset = b"terrain";
    let digest = hash(asset)?;
    let assets = json!([{"path":"world/height.bin","bytes":asset.len(),"sha256":digest}]);
    let content = version(assets.clone())?;
    let manifest = json!({"schema":1,"contentVersion":content,"assets":assets});
    let engine = [
        ("l2_bevy.js", b"export default 0".as_slice()),
        ("l2_bevy_bg.wasm", b"\0asm".as_slice()),
    ];
    let files = engine
        .iter()
        .map(|(name, b)| record(name, b))
        .collect::<R<Vec<_>>>()?;
    let release = version(json!({"contentVersion":content,"files":files}))?;
    let issued = now()?;
    for sequence in 1..=2 {
        let root = base.join(format!("releases/release-{sequence:04}"));
        let dist = root.join(stage::PREFIX);
        put(&blob(&dist, &digest)?, asset)?;
        for (name, b) in engine {
            put(&dist.join("releases").join(&release).join(name), b)?;
        }
        let packed = sequence == 1;
        let mut bootstrap = vec![];
        for name in stage::bootstrap(packed) {
            let data = match name {
                "release-trust.mjs" => stage::trust(&public),
                "index.html" => {
                    br#"production<script type="module" src="./bootstrap.mjs"></script>"#.to_vec()
                }
                _ => format!("fixture {name}").into_bytes(),
            };
            put(&root.join(name), &data)?;
            bootstrap.push(record(name, &data)?);
        }
        let mut metadata = json!({"bootstrap":bootstrap,"schema":2,"manifest":manifest,"contentVersion":content,"files":files,"releaseVersion":release,"sequence":sequence,"issuedAt":issued,"expiresAt":issued+3600000});
        if packed {
            let index = packs::compile(
                &dist,
                &dist.join("packs"),
                &manifest,
                16 << 20,
                256 << 10,
                false,
            )?;
            put(
                &base.join("pack-hash"),
                field(&index["packs"][0], "sha256")?.as_bytes(),
            )?;
            metadata["transport"] = index;
        }
        put(
            &root.join(stage::SIGNED),
            &serde_json::to_vec(&signature::sign(&metadata, &key)?)?,
        )?;
        put(
            &root.join(".production-ready"),
            &serde_json::to_vec(&json!({"schema":1,"releaseVersion":release}))?,
        )?;
        stage::load(&root, &public)?;
    }
    Ok(())
}
