//! Produce public test inputs with the real CLI. Only public bytes go to Chrome.
use super::*;
struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
pub fn fixture(id: &str) -> R<Bytes> {
    let root = env::temp_dir().join(format!("l2-release-{id}"));
    fs::create_dir(&root)?;
    let _cleanup = Temporary(root.clone());
    let dir = root.join("project");
    let web = dir.join("web");
    let terrain = dir.join("assets/world/regions/17_22/terrain");
    fs::create_dir_all(&terrain)?;
    fs::create_dir_all(&web)?;
    for file in fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web"))? {
        let file = file?;
        if file.file_type()?.is_file() {
            fs::write(web.join(file.file_name()), "fixture")?
        }
    }
    for pkg in [web.join("pkg"), dir.join("target/release-web/pkg")] {
        fs::create_dir_all(&pkg)?;
        fs::write(pkg.join("l2_bevy.js"), "export {};")?;
        fs::write(pkg.join("l2_bevy_bg.wasm"), b"\0asm\x01\0\0\0")?;
    }
    let command = |args: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_l2-build"));
        cmd.args(args)
            .current_dir(&dir)
            .env("PATH", dir.join("empty"));
        for k in [
            "L2_RELEASE_SIGNING_KEY",
            "L2_RELEASE_SEQUENCE",
            "L2_RELEASE_PUBLIC_KEY",
            "L2_PRODUCTION_STATE",
            "L2_PRODUCTION_STAGE",
            "L2_KTX_CLI",
        ] {
            cmd.env_remove(k);
        }
        cmd
    };
    let run = |cmd: &mut Command| -> R<()> {
        let result = cmd.output()?;
        if !result.status.success() {
            return Err(String::from_utf8_lossy(&result.stderr).into_owned().into());
        }
        Ok(())
    };
    let read = |p: PathBuf| -> R<Value> { Ok(serde_json::from_slice(&fs::read(p)?)?) };
    let mut history = vec![];
    for sample in ["A", "B", "B", "C"] {
        fs::write(terrain.join("height.bin"), sample)?;
        run(&mut command(&["publish", "release"]))?;
        history.push(read(dir.join("assets/distribution/release.json"))?);
    }
    let keys = root.join("keys");
    run(command(&["keygen"]).arg(&keys))?;
    run(command(&["publish", "production"])
        .env("L2_RELEASE_SEQUENCE", "1")
        .env("L2_RELEASE_SIGNING_KEY", keys.join("release-private.pem")))?;
    let signed = read(dir.join("target/release-web/distribution/release.signed.json"))?;
    let public = fs::read(keys.join("release-public.der"))?;
    Ok(
        serde_json::to_vec(
            &serde_json::json!({"history":history,"signed":signed,"public":public}),
        )?
        .into(),
    )
}
