//! Keep one compressed WASM variant per encoding. Invalidate on rebuild.
use super::*;
use std::{
    io::{Read, Write},
    sync::OnceLock,
    time::SystemTime,
};
use tokio::sync::Mutex;
struct Entry {
    path: std::path::PathBuf,
    stamp: SystemTime,
    len: u64,
    data: Bytes,
}
static BR: OnceLock<Mutex<Option<Entry>>> = OnceLock::new();
static GZIP: OnceLock<Mutex<Option<Entry>>> = OnceLock::new();
pub fn accepted(h: &HeaderMap) -> Option<&'static str> {
    let value = h.get(ACCEPT_ENCODING)?.to_str().ok()?;
    ["br", "gzip"].into_iter().find(|name| {
        value.split(',').any(|part| {
            let mut fields = part.split(';').map(str::trim);
            fields.next().is_some_and(|s| s.eq_ignore_ascii_case(name))
                && fields.all(|f| {
                    f.strip_prefix("q=")
                        .is_none_or(|q| q.parse::<f32>().is_ok_and(|v| v > 0.))
                })
        })
    })
}
fn pack(file: std::fs::File, encoding: &str) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    if encoding == "br" {
        let mut encoder = brotli::CompressorReader::new(file, 65536, 4, 22);
        encoder.read_to_end(&mut out)?;
    } else {
        let mut encoder = flate2::write::GzEncoder::new(&mut out, flate2::Compression::fast());
        std::io::copy(&mut std::io::BufReader::new(file), &mut encoder)?;
        encoder.flush()?;
        encoder.finish()?;
    }
    Ok(out)
}
pub async fn response(
    path: &Path,
    data: &fs::File,
    meta: &std::fs::Metadata,
    encoding: &'static str,
    head: bool,
) -> Option<Reply> {
    let stamp = meta.modified().ok()?;
    let slot = if encoding == "br" { &BR } else { &GZIP };
    let mut cached = slot.get_or_init(Default::default).lock().await;
    if !cached
        .as_ref()
        .is_some_and(|e| e.path == path && e.stamp == stamp && e.len == meta.len())
    {
        let input = data.try_clone().await.ok()?.into_std().await;
        let bytes = tokio::task::spawn_blocking(move || pack(input, encoding))
            .await
            .ok()?
            .ok()?;
        let after = data.metadata().await.ok()?;
        if after.modified().ok()? != stamp || after.len() != meta.len() {
            return None;
        }
        *cached = Some(Entry {
            path: path.to_owned(),
            stamp,
            len: meta.len(),
            data: bytes.into(),
        })
    }
    let bytes = &cached.as_ref()?.data;
    let reply = Response::builder()
        .header(CONTENT_TYPE, "application/wasm")
        .header(CONTENT_LENGTH, bytes.len())
        .header(CONTENT_ENCODING, encoding)
        .header(VARY, "Accept-Encoding")
        .header(CACHE_CONTROL, "no-cache");
    reply
        .body(
            Full::new(if head { Bytes::new() } else { bytes.clone() })
                .map_err(|never| match never {})
                .boxed_unsync(),
        )
        .ok()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quality_zero_excludes_encoding() {
        let mut h = HeaderMap::new();
        for (value, expected) in [
            ("gzip, br", Some("br")),
            ("br;q=0, gzip", Some("gzip")),
            ("gzip;q=0", None),
        ] {
            h.insert(ACCEPT_ENCODING, value.parse().unwrap());
            assert_eq!(accepted(&h), expected);
        }
    }
}
