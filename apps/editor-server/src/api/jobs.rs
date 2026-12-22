//! One import per editor. The write permit outlives the initiating HTTP request.
use super::*;
use std::collections::HashSet;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    sync::{Mutex, OwnedMutexGuard},
};

#[derive(Default)]
pub(super) struct Jobs {
    pub(super) writer: Arc<Mutex<()>>,
    state: Mutex<Task>,
}
#[derive(Default)]
struct Task {
    kind: String,
    log: String,
    state: &'static str,
    exit: Option<i32>,
    source: String,
    plan: Option<Value>,
    trial: Option<Value>,
}
impl Task {
    fn status(&self) -> Value {
        if self.kind.is_empty() {
            return json!({"state":"idle","log":"","exit":null});
        }
        json!({"kind":self.kind,"state":self.state,"log":self.log,"exit":self.exit})
    }
    fn append(&mut self, s: &str) {
        self.log.push_str(s);
        if self.log.len() > 65536 {
            let offset = self.log.ceil_char_boundary(self.log.len() - 65536);
            self.log.drain(..offset);
        }
    }
    fn complete(&self) -> bool {
        matches!(self.state, "done" | "partial")
    }
}

pub(super) async fn active() -> Result<String, Error> {
    let roots = index(&["--roots"]).await?;
    let raw = roots.lines().next().unwrap_or("");
    if raw.is_empty() {
        return Ok(String::new());
    }
    for dir in Path::new(raw).ancestors() {
        if !fs::symlink_metadata(dir)
            .await
            .is_ok_and(|m| m.is_dir() && !m.is_symlink())
        {
            return Ok(String::new());
        }
    }
    Ok(raw.to_owned())
}
fn source_matches(header: Option<&HeaderValue>, source: &str) -> bool {
    let Some(header) = header else { return false };
    percent_encoding::percent_decode(header.as_bytes()).eq(source.bytes())
}
fn selection(kind: &str, h: &HeaderMap) -> Result<Vec<String>, &'static str> {
    let field = |key: &str| h.get(key).and_then(|v| v.to_str().ok()).unwrap_or("");
    let revision = field("x-l2-revision");
    match kind {
        "trial" => {
            let ids = field("x-l2-selection");
            if ids.is_empty() {
                return Ok(vec![]);
            }
            let ids: Vec<_> = ids.split(',').collect();
            if ids.len() > 16 || !ids.iter().all(|id| hex(id, 64)) {
                return Err("Выберите не более 16 пакетов USX");
            }
            if ids.iter().collect::<HashSet<_>>().len() != ids.len() {
                return Err("Повтор пакета");
            }
            Ok(ids.into_iter().map(String::from).collect())
        }
        "surfaces" => {
            let id = field("x-l2-mesh");
            if !hex(id, 16) || !hex(revision, 64) {
                return Err("Выберите модель текущей версии");
            }
            Ok(vec!["--model-materials".into(), revision.into(), id.into()])
        }
        "attributes" | "animations" | "batch" | "textures" | "placements" => {
            if !hex(revision, 64) {
                return Err("Выберите текущую версию библиотеки");
            }
            if matches!(kind, "attributes" | "animations") {
                Ok(vec![revision.into()])
            } else {
                Ok(vec![format!("--{kind}"), revision.into()])
            }
        }
        "rebuild" => Ok(vec!["--restore-library".into()]),
        _ => Ok(vec![]),
    }
}

impl Jobs {
    pub(super) async fn reset_source(&self) {
        let mut t = self.state.lock().await;
        if matches!(t.kind.as_str(), "plan" | "trial") {
            *t = Task::default()
        }
    }
    pub(super) async fn status(&self, token: &str) -> Reply {
        let mut status = self.state.lock().await.status();
        status["token"] = json!(token);
        json_reply(200, status)
    }
    pub(super) async fn report(&self) -> Reply {
        let state = self.state.lock().await;
        if !state.complete()
            || state.plan.is_none()
            || state.kind == "trial" && state.trial.is_none()
        {
            return empty(404);
        }
        if active().await.as_deref().ok() != Some(&state.source) {
            return empty(409);
        }
        let mut report = state.plan.clone().unwrap();
        if let Some(trial) = &state.trial {
            report["trial"] = trial.clone()
        }
        json_reply(200, report)
    }
    pub(super) async fn start(&self, kind: &str, h: &HeaderMap, editor: Arc<Editor>) -> Reply {
        let Ok(permit) = self.writer.clone().try_lock_owned() else {
            return empty(409);
        };
        let mut source = String::new();
        if !matches!(kind, "terrain" | "rebuild") {
            let Ok(root) = active().await else {
                return empty(503);
            };
            if root.is_empty() {
                return error(422, "Выберите источник в настройках редактора");
            }
            if !source_matches(h.get("x-l2-source"), &root) {
                return error(409, "Источник изменился. Проверьте папку перед экспортом.");
            }
            source = root;
        }
        let args = match selection(kind, h) {
            Ok(a) => a,
            Err(e) => return error(400, e),
        };
        let mut state = self.state.lock().await;
        let plan = if kind == "trial" {
            if state.plan.is_none() || state.source != source || !state.complete() {
                return error(409, "Повторите расчёт для активного источника");
            }
            state.plan.take()
        } else {
            None
        };
        *state = Task {
            kind: kind.into(),
            source: source.clone(),
            plan,
            state: "running",
            ..Default::default()
        };
        let result = json_reply(202, state.status());
        tokio::spawn(run(editor, permit, kind.into(), source, args));
        result
    }
}

fn command(kind: &str) -> Command {
    let (program, arguments): (&str, &[&str]) = match kind {
        "terrain" => (".local/editor-tools/prepare-chunks.exe", &[]),
        "batch" | "surfaces" | "textures" | "rebuild" => {
            (".local/editor-tools/asset-index.exe", &[])
        }
        "glb" => (".local/editor-tools/asset-index.exe", &["--import-usx"]),
        "trial" => (".local/editor-tools/asset-index.exe", &["--trial"]),
        "plan" => (".local/editor-tools/asset-index.exe", &["--plan-source"]),
        "animations" => (".local/editor-tools/asset-index.exe", &["--animations"]),
        "attributes" => (".local/editor-tools/asset-index.exe", &["--attributes"]),
        _ => ("node", &["scripts/asset-batch.mjs"]),
    };
    let mut cmd = Command::new(program);
    cmd.args(arguments).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd
}

async fn log(mut pipe: impl AsyncRead + Unpin, jobs: &Jobs) -> Result<(), Error> {
    let mut chunk = [0u8; 8192];
    let mut pending = vec![];
    loop {
        let count = pipe.read(&mut chunk).await?;
        pending.extend_from_slice(&chunk[..count]);
        let mut end = pending.len();
        if count != 0
            && let Err(err) = std::str::from_utf8(&pending)
            && err.error_len().is_none()
        {
            end = err.valid_up_to()
        }
        jobs.state
            .lock()
            .await
            .append(&String::from_utf8_lossy(&pending[..end]));
        pending.drain(..end);
        if count == 0 {
            return Ok(());
        }
    }
}

async fn execute(
    jobs: &Jobs,
    kind: &str,
    source: &str,
    args: Vec<String>,
) -> Result<Option<i32>, Error> {
    let reporting = matches!(kind, "plan" | "trial");
    let mut cmd = command(kind);
    if reporting {
        cmd.env("L2_EDITOR_REPORT", "stdio");
    }
    let mut child = cmd
        .args(args)
        .env("L2_EDITOR_IMPORT_ROOT", source)
        .stdin(if kind == "trial" {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let input = child.stdin.take();
    let send = async {
        if let Some(mut pipe) = input {
            let bytes = serde_json::to_vec(&jobs.state.lock().await.plan)?;
            pipe.write_all(&bytes).await?;
            pipe.shutdown().await?;
        }
        Ok::<_, Error>(())
    };
    let receive = async {
        if !reporting {
            return log(stdout, jobs).await;
        }
        const MAX: u64 = 128 * 1024 * 1024;
        let mut bytes = Vec::new();
        stdout.take(MAX + 1).read_to_end(&mut bytes).await?;
        if bytes.len() > MAX as usize {
            return Err("Слишком большой отчёт".into());
        }
        if !bytes.is_empty() {
            let doc: Value = serde_json::from_slice(&bytes)?;
            if !doc.is_object() {
                return Err("Ошибка формата отчёта".into());
            }
            let mut state = jobs.state.lock().await;
            if kind == "plan" {
                state.plan = Some(doc)
            } else {
                state.trial = Some(doc)
            }
        }
        Ok(())
    };
    tokio::try_join!(send, receive, log(stderr, jobs))?;
    Ok(child.wait().await?.code())
}

async fn run(
    editor: Arc<Editor>,
    _permit: OwnedMutexGuard<()>,
    kind: String,
    source: String,
    args: Vec<String>,
) {
    let jobs = &editor.session.jobs;
    let code = match execute(jobs, &kind, &source, args).await {
        Ok(code) => code,
        Err(e) => {
            jobs.state.lock().await.append(&e.to_string());
            None
        }
    };
    let mut outcome = match code {
        Some(0) => "done",
        Some(2) if kind != "terrain" => "partial",
        _ => "failed",
    };
    if !matches!(kind.as_str(), "terrain" | "trial" | "plan") {
        let startup = matches!(kind.as_str(), "textures" | "animations") && code == Some(0);
        let path = if startup {
            "/asset-compiler/internal/reload"
        } else {
            "/asset-compiler/internal/sync"
        };
        if !notify(&editor, path).await {
            jobs.state
                .lock()
                .await
                .append("\nContent · Не удалось обновить каталог");
            if outcome == "done" {
                outcome = "partial"
            }
        }
    }
    let mut state = jobs.state.lock().await;
    if kind == "plan" && state.plan.is_none() || kind == "trial" && state.trial.is_none() {
        outcome = "failed"
    }
    state.exit = code;
    state.state = outcome;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_checks_ids_and_argument_order() {
        let mut h = HeaderMap::new();
        assert!(selection("placements", &h).is_err());
        let id = "a".repeat(64);
        h.insert("x-l2-selection", format!("{id},{id}").parse().unwrap());
        assert!(selection("trial", &h).is_err());
        h.insert("x-l2-revision", id.parse().unwrap());
        assert_eq!(selection("placements", &h).unwrap(), ["--placements", &id]);
        assert_eq!(selection("animations", &h).unwrap(), [id.as_str()]);
    }
    #[test]
    fn rebuild_and_terrain_use_installed_native_tools() {
        assert_eq!(
            selection("rebuild", &HeaderMap::new()).unwrap(),
            ["--restore-library"]
        );
        for (kind, name) in [("rebuild", "asset-index"), ("terrain", "prepare-chunks")] {
            assert_eq!(
                command(kind).as_std().get_program(),
                std::ffi::OsStr::new(&format!(".local/editor-tools/{name}.exe"))
            );
        }
    }
    #[test]
    fn bounded_log_keeps_utf8() {
        let mut t = Task::default();
        t.append(&"я".repeat(40000));
        t.append("!");
        assert!(t.log.len() <= 65536 && t.log.ends_with("я!"));
    }
    #[tokio::test]
    async fn switching_source_discards_reports() {
        let jobs = Jobs::default();
        *jobs.state.lock().await = Task {
            kind: "trial".into(),
            state: "partial",
            plan: Some(json!({})),
            ..Default::default()
        };
        jobs.reset_source().await;
        assert_eq!(jobs.state.lock().await.status()["state"], "idle");
        assert_eq!(jobs.report().await.status(), 404);
    }
}
