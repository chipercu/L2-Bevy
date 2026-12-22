//! Private editor pipe. Serialize mutable operations and keep the scene warm.
use super::*;
use crate::{editor::Job, terrain::Cache};
use l2_assets::{safe, store};
use std::{env, fs, path::PathBuf};
#[derive(Default)]
struct Worker {
    scene: Option<project::Scene>,
    terrain: Cache,
}
impl Worker {
    fn request(&mut self, q: &V, data: &[u8]) -> R<(u32, Vec<u8>)> {
        let root = env::current_dir()?;
        let op = materials::text(&q["op"])?;
        let args = &q["args"];
        if op == "terrain" {
            return self.terrain.live(&root, args, data);
        }
        if op == "control" {
            return Ok((200, serde_json::to_vec(&model::lights("17_23", V::Null)?)?));
        }
        let dir = env::var_os("L2_BSP_PROJECT_DIR")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("content/.registry"));
        let stage = root
            .join("temp")
            .join(format!("bsp-{}", project::version()?));
        safe(&stage)?;
        fs::create_dir_all(stage.parent().unwrap())?;
        fs::create_dir(&stage)?;
        let result = (|| -> R<_> {
            let job = Job::new(&root, &stage, &dir);
            if self.scene.is_none() {
                self.scene = Some(project::Scene::open(&root, &job)?)
            }
            let scene = self.scene.as_ref().ok_or("BSP unavailable")?;
            if op == "install" {
                let (_, bytes) = scene.execute(&job, "release", args)?;
                store(
                    &stage,
                    &root.join("assets/world/regions/17_22/bsp/scene.l2b"),
                    &bytes,
                    true,
                )?;
                return Ok((200, format!("BSP {} bytes\n", bytes.len()).into_bytes()));
            }
            scene.execute(&job, op, args)
        })();
        let _ = fs::remove_file(stage.join("write.tmp"));
        let _ = fs::remove_dir(stage);
        result
    }
}
pub fn serve(mode: &str) -> R<()> {
    let mut worker = Worker::default();
    let mut input = io::stdin().lock();
    let mut output = io::BufWriter::new(io::stdout().lock());
    if mode != "--editor-operations" {
        let q = if mode == "--build-scene" {
            json!({"op":"install"})
        } else {
            serde_json::from_reader(input.take(32 << 20))?
        };
        let (code, data) = worker.request(&q, &[])?;
        if code != 200 {
            return Err("unknown BSP operation".into());
        }
        output.write_all(&data)?;
        output.flush()?;
        return Ok(());
    }
    for legacy in [
        "registry.json",
        "world/regions/17_22/bsp",
        "material-editor",
        "meshes",
    ] {
        if std::path::Path::new("content").join(legacy).try_exists()? {
            return Err("Старая структура Content. Закройте редактор и выполните .local/editor-tools/asset-index.exe --migrate-content".into());
        }
    }
    output.write_all(b"L2OP")?;
    output.flush()?;
    loop {
        let mut size = [0; 4];
        if input.read(&mut size[..1])? == 0 {
            return Ok(());
        }
        input.read_exact(&mut size[1..])?;
        let n = u32::from_le_bytes(size) as usize;
        if n > 32 << 20 {
            return Err("operation size".into());
        }
        let mut header = vec![0; n];
        input.read_exact(&mut header)?;
        let q: V = serde_json::from_slice(&header)?;
        let n = int(&q["length"])? as usize;
        if n > 17 << 20 {
            return Err("payload size".into());
        }
        let mut data = vec![0; n];
        input.read_exact(&mut data)?;
        let (status, bytes) = match worker.request(&q, &data) {
            Ok(result) => result,
            Err(e) if q["op"] == "terrain" => (422, e.to_string().into_bytes()),
            Err(e) => (400, serde_json::to_vec(&json!({"error":e.to_string()}))?),
        };
        if bytes.len() > 512 << 20 {
            return Err("editor response size".into());
        }
        output.write_all(&status.to_le_bytes())?;
        output.write_all(&(bytes.len() as u32).to_le_bytes())?;
        output.write_all(&bytes)?;
        output.flush()?
    }
}
