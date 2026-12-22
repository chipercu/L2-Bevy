//! In-process adapter for the bounded UE2 range protocol.
//! Keep one verified package, an optional external palette and one decoded image.
use super::*;
use std::{
    cell::RefCell,
    io::{self, Cursor, Write},
};
pub(super) fn load(client: &Path, a: &V) -> R<Vec<u8>> {
    let name = text(&a["file"])?;
    let (dir, file) = name.split_once('/').ok_or("package path")?;
    if !matches!(dir, "Textures" | "SysTextures" | "StaticMeshes")
        || file.contains(['/', ':', '\\'])
        || file.chars().any(char::is_control)
        || !file.to_lowercase().ends_with(".utx") && !file.to_lowercase().ends_with(".usx")
    {
        return Err("invalid source file".into());
    }
    let (digest, bytes, _) = package(&client.join(name))
        .map_err(|e| format!("Проверьте исходный пакет {name} · {e}"))?;
    if a["packageHash"] != digest {
        return Err(format!("Изменился пакет {name}. Повторите экспорт GLB.").into());
    }
    Ok(bytes)
}
struct Pipe<'a, F> {
    input: &'a RefCell<Cursor<Vec<u8>>>,
    bytes: Vec<u8>,
    source: Vec<u8>,
    external: Option<Vec<u8>>,
    record: Option<V>,
    event: F,
}
impl<F: FnMut(V, &[u8]) -> R<Vec<u8>>> Pipe<'_, F> {
    fn respond(&self, v: Vec<u8>) {
        *self.input.borrow_mut() = Cursor::new(v)
    }
    fn handle(&mut self) -> R<()> {
        loop {
            if let Some(meta) = &self.record {
                let size = number(&meta["record"]["bytes"])?;
                if size > 24 << 20 {
                    return Err("image limit".into());
                }
                if self.bytes.len() < size {
                    return Ok(());
                }
                (self.event)(self.record.take().unwrap(), &self.bytes[..size])?;
                self.bytes.drain(..size);
                continue;
            }
            let Some(end) = self.bytes.iter().position(|&b| b == b'\n') else {
                if self.bytes.len() > 65536 {
                    return Err("header limit".into());
                }
                return Ok(());
            };
            let msg: V = serde_json::from_slice(&self.bytes[..end])?;
            self.bytes.drain(..=end);
            if msg["range"].is_array() {
                let offset = number(&msg["range"][0])?;
                let n = number(&msg["range"][1])?;
                let data = self.external.as_ref().unwrap_or(&self.source);
                self.respond(
                    data.get(offset..offset.checked_add(n).ok_or("range")?)
                        .ok_or("short range")?
                        .to_owned(),
                );
            } else if msg["resume"] == true {
                self.external = None
            } else if msg["record"].is_object() {
                self.record = Some(msg)
            } else {
                let palette = msg["palette"].is_string();
                let load = palette || msg["package"].is_string() || msg["file"].is_string();
                let sort = msg["sort"].is_number();
                if load && !palette {
                    self.source.clear();
                    self.source.shrink_to_fit()
                }
                let data = (self.event)(msg, &[])?;
                if sort {
                    let mut frame = (data.len() as u32).to_le_bytes().to_vec();
                    frame.extend(data);
                    self.respond(frame)
                } else if load {
                    self.respond((data.len() as u32).to_le_bytes().to_vec());
                    if palette {
                        self.external = Some(data)
                    } else {
                        self.source = data
                    }
                }
            }
        }
    }
}
impl<F: FnMut(V, &[u8]) -> R<Vec<u8>>> Write for Pipe<'_, F> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.bytes.extend_from_slice(data);
        self.handle().map_err(|e| Error::other(e.to_string()))?;
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
struct Input<'a>(&'a RefCell<Cursor<Vec<u8>>>);
impl Read for Input<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.0.borrow_mut().read(b)
    }
}
pub(super) fn run(plan: &str, event: impl FnMut(V, &[u8]) -> R<Vec<u8>>) -> R<()> {
    let mut start = (plan.len() as u32).to_le_bytes().to_vec();
    start.extend(plan.as_bytes());
    let input = RefCell::new(Cursor::new(start));
    let mut out = Pipe {
        input: &input,
        bytes: vec![],
        source: vec![],
        external: None,
        record: None,
        event,
    };
    l2_ue2::texture::batch::run(Input(&input), &mut out)?;
    if out.record.is_some() || !out.bytes.is_empty() || out.external.is_some() {
        return Err("incomplete batch".into());
    }
    Ok(())
}
pub(super) fn scan(
    root: &Path,
    revision: &str,
    event: impl FnMut(V, &[u8]) -> R<Vec<u8>>,
) -> R<()> {
    let input = RefCell::new(Cursor::new(vec![]));
    let mut out = Pipe {
        input: &input,
        bytes: vec![],
        source: vec![],
        external: None,
        record: None,
        event,
    };
    scan_animations(root, revision, Input(&input), &mut out)
}

#[test]
fn verified_ranges_and_changed_package() -> R<()> {
    let dir = std::env::temp_dir().join(format!("range-{}", std::process::id()));
    fs::create_dir(&dir)?;
    fs::create_dir(dir.join("Textures"))?;
    let path = dir.join("Textures/sample.utx");
    let block = 1 << 20;
    let mut data = vec![0; block * 2 + 33];
    data[..4].copy_from_slice(&0x9e2a83c1u32.to_le_bytes());
    data[block - 4..block + 7].fill(32);
    fs::write(&path, &data)?;
    let a = json!({"file":"Textures/sample.utx","packageHash":hash(&data)?});
    let input = RefCell::new(Cursor::new(vec![]));
    let mut pipe = Pipe {
        input: &input,
        bytes: vec![],
        source: load(&dir, &a)?,
        external: None,
        record: None,
        event: |_: V, _: &[u8]| -> R<Vec<u8>> { Ok(vec![]) },
    };
    writeln!(pipe, "{}", json!({"range":[block-7,16]}))?;
    assert_eq!(input.borrow().get_ref(), &data[block - 7..block + 9]);
    for start in [json!(-1), json!(data.len())] {
        pipe.bytes.clear();
        assert!(writeln!(pipe, "{}", json!({"range":[start,1]})).is_err());
    }
    data[block * 2] = 1;
    fs::write(&path, data)?;
    assert!(load(&dir, &a).is_err());
    fs::remove_dir_all(dir)?;
    Ok(())
}
