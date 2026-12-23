//! CDP over private, inherited Windows pipes. No DevTools listener.
use super::*;
use std::{
    io::{self, BufRead, BufReader, Read},
    os::windows::io::AsRawHandle,
    process::{Child, Command},
    sync::mpsc,
};
#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetHandleInformation(h: *mut std::ffi::c_void, mask: u32, flags: u32) -> i32;
    fn ProcessIdToSessionId(pid: u32, id: *mut u32) -> i32;
}
pub(super) fn interactive() -> R<()> {
    let mut session = 0;
    // SAFETY: the output pointer is valid for this system call.
    if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) } == 0 || session == 0 {
        return Err("Для видимого Chrome запустите команду из сеанса рабочего стола".into());
    }
    Ok(())
}
fn inherit(h: &impl AsRawHandle) -> R<usize> {
    let raw = h.as_raw_handle();
    // SAFETY: only a newly-created pipe end, exclusively held until spawn.
    if unsafe { SetHandleInformation(raw, 1, 1) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(raw as usize)
}
pub(super) struct Chrome {
    child: Child,
    input: io::PipeWriter,
    messages: mpsc::Receiver<V>,
    seq: u64,
    session: Option<String>,
}
impl Chrome {
    pub(super) fn open(cmd: &mut Command) -> R<Self> {
        let (read, input) = io::pipe()?;
        let (output, write) = io::pipe()?;
        let handles = format!("{},{}", inherit(&read)?, inherit(&write)?);
        #[cfg(test)]
        cmd.env("L2_TEST_CDP", &handles);
        #[cfg(not(test))]
        cmd.arg("--remote-debugging-pipe")
            .arg(format!("--remote-debugging-io-pipes={handles}"))
            .arg("about:blank");
        let child = cmd.spawn()?;
        drop((read, write));
        let (tx, messages) = mpsc::sync_channel(8);
        std::thread::spawn(move || {
            let mut pipe = BufReader::new(output);
            loop {
                let mut msg = vec![];
                if (&mut pipe).take(16 << 20).read_until(0, &mut msg).is_err()
                    || msg.pop() != Some(0)
                {
                    break;
                }
                let Ok(v) = serde_json::from_slice::<V>(&msg) else {
                    break;
                };
                if v["id"].is_u64() && tx.send(v).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            input,
            messages,
            seq: 0,
            session: None,
        })
    }
    pub(super) fn send(&mut self, method: &str, params: V) -> R<V> {
        self.seq += 1;
        let mut msg = json!({"id":self.seq,"method":method,"params":params});
        if !matches!(
            method,
            "SystemInfo.getProcessInfo" | "Browser.close" | "Browser.getVersion"
        ) && let Some(s) = &self.session
        {
            msg["sessionId"] = json!(s)
        }
        let mut bytes = serde_json::to_vec(&msg)?;
        bytes.push(0);
        self.input.write_all(&bytes)?;
        let v = self
            .messages
            .recv_timeout(Duration::from_secs(30))
            .map_err(|e| format!("{method}: {e}"))?;
        if v["id"] != self.seq || !v["error"].is_null() {
            return Err(format!("{method}: {}", v["error"]).into());
        }
        Ok(v["result"].clone())
    }
    pub(super) fn attach(&mut self, url: &str, script: &str) -> R<()> {
        let targets = self.send("Target.getTargets", json!({}))?;
        let page = targets["targetInfos"]
            .as_array()
            .ok_or("targets")?
            .iter()
            .find(|t| t["type"] == "page" && t["url"] == "about:blank")
            .ok_or("Chrome blank tab")?;
        let s = self.send(
            "Target.attachToTarget",
            json!({"targetId":page["targetId"],"flatten":true}),
        )?;
        self.session = Some(s["sessionId"].as_str().ok_or("CDP session")?.to_owned());
        self.send("Page.enable", json!({}))?;
        self.send(
            "Page.addScriptToEvaluateOnNewDocument",
            json!({"source":script}),
        )?;
        self.send("Page.navigate", json!({"url":url}))?;
        Ok(())
    }
    pub(super) fn eval(&mut self, expr: &str) -> R<V> {
        let res = self.send(
            "Runtime.evaluate",
            json!({"expression":expr,"returnByValue":true,"awaitPromise":true}),
        )?;
        if !res["exceptionDetails"].is_null() {
            return Err(format!("Chrome: {}", res["exceptionDetails"]).into());
        }
        Ok(res["result"]["value"].clone())
    }
    pub(super) fn ready(&mut self, release: bool, expr: &str) -> R<()> {
        for _ in 0..120 {
            wait(1000);
            if release {
                self.eval("{const install=document.querySelector('[data-transfer]:enabled:not([hidden])');if(install&&!window.l2Started){window.l2Started=true;install.click()}document.querySelector('[data-play]:enabled:not([hidden])')?.click()}")?;
            }
            if self.eval(expr)? == true {
                return Ok(());
            }
        }
        Err("Сцена WebGPU не запустилась за 120 с".into())
    }
}
impl Drop for Chrome {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.send("Browser.close", json!({}));
            for _ in 0..30 {
                if matches!(self.child.try_wait(), Ok(Some(_))) {
                    return;
                }
                wait(100)
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
#[test]
fn private_pipe_ignores_notifications_and_checks_replies() -> R<()> {
    let mut cmd = super::shell();
    cmd.arg(r#"
$ErrorActionPreference='Stop'
$a,$b=$env:L2_TEST_CDP.Split(',')
$rx=[IO.Pipes.AnonymousPipeClientStream]::new('In',$a)
$tx=[IO.Pipes.AnonymousPipeClientStream]::new('Out',$b)
foreach ($id in 1,2) {
    $s=''
    while (($n=$rx.ReadByte()) -gt 0) { $s+=[char]$n }
    $q=$s | ConvertFrom-Json
    if ($q.id -ne $id) {throw 'wrong sequence'}
    $data=[Text.Encoding]::UTF8.GetBytes(('{"method":"event"}'+[char]0+'{"id":'+$id+',"result":{"result":{"value":42}}}'+[char]0))
    $tx.Write($data,0,$data.Length)
}
"#);
    let mut chrome = Chrome::open(&mut cmd)?;
    assert_eq!(chrome.eval("6*7")?, 42);
    Ok(())
}
