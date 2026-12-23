//! Windows desktop profilers. Only GPU and DOM hooks execute inside Chrome.
use super::*;
use std::{os::windows::process::CommandExt, process::Command, time::Duration};
mod chrome;
mod lighting;
mod memory;
use chrome::Chrome;
fn wait(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms))
}
fn shell() -> Command {
    let mut cmd = Command::new("powershell.exe");
    cmd.creation_flags(0x08000000)
        .args(["-NoProfile", "-NonInteractive", "-Command"]);
    cmd
}
fn number(s: Option<&String>, default: u16, max: u16) -> R<u16> {
    let n = s.map(|v| v.parse::<u16>()).transpose()?.unwrap_or(default);
    if !(1..=max).contains(&n) {
        return Err("parameter out of range".into());
    }
    Ok(n)
}
pub(super) fn run(args: &[String]) -> R<()> {
    let (mode, options, size, script) = match args {
        [c, rest @ ..] if c == "profile-lighting" => {
            ("editor", rest, "1920,1080", include_str!("lighting.js"))
        }
        [c, m, rest @ ..]
            if c == "profile-memory" && matches!(m.as_str(), "editor" | "release") =>
        {
            (m.as_str(), rest, "1280,800", include_str!("memory.js"))
        }
        _ => return Err(
            "profile-memory editor|release [port] [rounds] or profile-lighting [port] [seconds]"
                .into(),
        ),
    };
    if options.len() > 2 {
        return Err("unexpected parameters".into());
    }
    let port = number(
        options.first(),
        if mode == "editor" { 8030 } else { 8033 },
        65535,
    )?;
    let light = args[0] == "profile-lighting";
    let n = if light {
        number(options.get(1), 4, 120)?
    } else {
        number(options.get(1), 5, 150)?
    };
    chrome::interactive()?;
    let url = format!("http://127.0.0.1:{port}/");
    let policy = shell()
        .arg(format!(
            r#"
$ErrorActionPreference='Stop'
$r=[Net.HttpWebRequest]::Create('{url}release-trust.mjs')
$r.AllowAutoRedirect=$false
$r.Timeout=5000
$r.Proxy=$null
$p=$r.GetResponse()
if([int]$p.StatusCode -ne 200){{exit 1}}
[IO.StreamReader]::new($p.GetResponseStream()).ReadToEnd()
"#
        ))
        .output()?;
    if !policy.status.success()
        || !String::from_utf8_lossy(&policy.stdout).contains(&format!("localMode='{mode}'"))
    {
        return Err(format!("Запустите локальный клиент в режиме {mode}").into());
    }
    let exe = Path::new(&env::var_os("ProgramFiles").ok_or("ProgramFiles")?)
        .join("Google/Chrome/Application/chrome.exe");
    let dir = env::current_dir()?.join(format!("target/memory-chrome-{mode}"));
    l2_assets::safe(&dir)?;
    let mut cmd = Command::new(exe);
    cmd.arg(format!("--user-data-dir={}", dir.display()))
        .args(["--no-first-run", "--disable-background-networking"])
        .arg(format!("--window-size={size}"));
    let mut chrome = Chrome::open(&mut cmd)?;
    chrome.attach(&url, script)?;
    if light {
        lighting::run(&mut chrome, n)
    } else {
        memory::run(&mut chrome, mode == "release", n)
    }
}
#[test]
fn bounds() {
    for s in ["0", "-1", "151", "3.5", "x"] {
        assert!(number(Some(&s.into()), 5, 150).is_err())
    }
    assert_eq!(number(None, 5, 150).unwrap(), 5)
}
