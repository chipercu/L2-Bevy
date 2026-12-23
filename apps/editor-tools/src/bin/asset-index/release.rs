//! Offline Khronos CLI adapter. No intermediate files in Content.
use std::{
    env,
    io::{self, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn run(exe: &Path, args: &[&str], data: &[u8]) -> R<Vec<u8>> {
    const MAX: u64 = 40 << 20;
    let mut child = Command::new(exe)
        .args(args)
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let error = child.stderr.take().unwrap();
    thread::scope(|s| -> R<_> {
        let writer = s.spawn(move || input.write_all(data));
        let collect = |pipe: &mut dyn Read| {
            let mut b = vec![];
            pipe.take(MAX + 1).read_to_end(&mut b).map(|_| b)
        };
        let out = s.spawn(move || collect(&mut { output }));
        let err = s.spawn(move || collect(&mut { error }));
        let start = Instant::now();
        let status = loop {
            if let Some(done) = child.try_wait()? {
                break done;
            }
            if start.elapsed() > Duration::from_secs(180) {
                let _ = child.kill();
                child.wait()?;
                return Err("KTX timeout".into());
            }
            thread::sleep(Duration::from_millis(5))
        };
        let mut bytes = out.join().unwrap()?;
        let log = err.join().unwrap()?;
        if !status.success() {
            return Err(format!(
                "KTX: {}",
                String::from_utf8_lossy(&log[log.len().saturating_sub(600)..])
            )
            .into());
        }
        writer.join().unwrap()?;
        if bytes.len() as u64 > MAX {
            return Err("KTX size".into());
        }
        if args == ["--version"] {
            bytes.extend(log)
        }
        Ok(bytes)
    })
}
pub fn serve(mode: &str) -> R<()> {
    let custom = env::var_os("L2_KTX_CLI").filter(|p| !p.is_empty());
    let exe = match custom {
        Some(p) => PathBuf::from(p),
        None => {
            let path = env::current_dir()?.join(".local/editor-tools/ktx-4.4.2/bin/ktx.exe");
            if !path.try_exists()? && mode == "--ktx-version" {
                return Ok(());
            }
            path
        }
    };
    if !exe.is_absolute() {
        return Err("L2_KTX_CLI должен быть абсолютным путём".into());
    }
    if mode == "--ktx-version" {
        let version = run(&exe, &["--version"], &[])?;
        let s = String::from_utf8_lossy(&version);
        if !s.split_once("ktx version: ").is_some_and(|(_, v)| {
            v.trim_start_matches('v').split_whitespace().next() == Some("4.4.2")
        }) {
            return Err("Требуется ktx 4.4.2".into());
        }
        print!("{}", exe.display());
        return Ok(());
    }
    let mut data = vec![];
    io::stdin().take((160 << 20) + 1).read_to_end(&mut data)?;
    if data.len() > 160 << 20 {
        return Err("source size".into());
    }
    encode(&exe, mode, &data, &mut io::stdout().lock())
}
fn encode(exe: &Path, mode: &str, data: &[u8], out: &mut impl Write) -> R<()> {
    let src = l2_textures::release::Source::parse(data)?;
    let profiles = src.profiles(mode.strip_prefix("--gpu-").ok_or("GPU usage")?)?;
    if profiles.is_empty() {
        return Ok(());
    }
    let uastc = run(
        exe,
        &[
            "encode",
            "--codec",
            "uastc",
            "--uastc-quality",
            "1",
            "-",
            "-",
        ],
        data,
    )?;

    for p in profiles {
        let bytes = run(
            exe,
            &["transcode", "--target", p.target(), "-", "-"],
            &uastc,
        )?;
        src.verify(&bytes, p)?;
        writeln!(out, "{} {}", p.path(), bytes.len())?;
        out.write_all(&bytes)?;
    }
    Ok(())
}

#[test]
fn khronos_profiles_preserve_mips_layers_and_format() -> R<()> {
    use l2_textures::ktx2;
    let installed = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.local/editor-tools/ktx-4.4.2/bin/ktx.exe");
    let exe = env::var_os("L2_KTX_CLI")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .unwrap_or(installed);
    if !exe.try_exists()? && env::var_os("L2_KTX_CLI").is_none() {
        return Ok(());
    }
    for (usage, alpha, bc, frames) in [
        ("color", 255, 132, 1),
        ("color", 93, 146, 1),
        ("normal", 255, 141, 1),
        ("color", 12, 146, 3),
    ] {
        let src = ktx2::encode(8, &vec![vec![alpha; ktx2::chain_size(8)?]; frames], true)?;
        let convert = || -> R<Vec<u8>> {
            let mut out = Vec::new();
            encode(&exe, &format!("--gpu-{usage}"), &src, &mut out)?;
            Ok(out)
        };
        let bytes = convert()?;
        assert_eq!(bytes, convert()?);
        let mut left = bytes.as_slice();
        for expected in [bc, 158, 152] {
            let end = left.iter().position(|&b| b == b'\n').unwrap();
            let (_, n) = std::str::from_utf8(&left[..end])?.split_once(' ').unwrap();
            let (file, rest) = left[end + 1..].split_at(n.parse()?);
            let word = |i: usize| u32::from_le_bytes(file[i..i + 4].try_into().unwrap());
            assert_eq!(word(12), expected);
            assert_eq!(word(32), if frames == 1 { 0 } else { 3 });
            assert_eq!(word(40), 4);
            assert_eq!(word(44), 0);
            left = rest;
        }
        assert!(left.is_empty());
    }
    Ok(())
}
