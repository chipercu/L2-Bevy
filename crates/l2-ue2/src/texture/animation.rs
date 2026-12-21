//! Read animation links without loading mip payloads. Signed references are
//! kept for local identity and the qualified path resolves cross-package links.
use super::*;

#[derive(Default)]
pub(super) struct Animation {
    next: Option<i32>,
    min: Option<f32>,
    max: Option<f32>,
    prime: Option<u8>,
}
impl Animation {
    pub(super) fn field(&mut self, name: &str, ty: u8, data: &[u8], indexed: bool) -> Result<()> {
        let duplicate = match (name, ty, data.len()) {
            ("AnimNext", 5, _) => {
                let mut value = Reader { data };
                let id = value.compact()?;
                if !value.data.is_empty() {
                    return Err("invalid AnimNext reference");
                }
                self.next.replace(id).is_some()
            }
            ("MinFrameRate" | "MaxFrameRate", 4, 4) => {
                let rate = f32::from_le_bytes(data.try_into().unwrap());
                if !rate.is_finite() {
                    return Err("nonfinite frame rate");
                }
                if name == "MinFrameRate" {
                    self.min.replace(rate).is_some()
                } else {
                    self.max.replace(rate).is_some()
                }
            }
            ("PrimeCount", 1, 1) => self.prime.replace(data[0]).is_some(),
            ("AnimNext" | "MinFrameRate" | "MaxFrameRate" | "PrimeCount", _, _) => {
                return Err("invalid animation property");
            }
            _ => return Ok(()),
        };
        if duplicate || indexed {
            return Err("duplicate or indexed animation property");
        }
        Ok(())
    }
}

fn scan(stem: &str, input: &mut impl Read, out: &mut impl Write, n: usize) -> Result<String> {
    let p = streamed(input, out, n)?;
    let mut rows = Vec::new();
    let mut bytes = 0;
    if p.names.iter().any(|s| s == "AnimNext") {
        for (i, e) in p.exports.iter().enumerate() {
            if e.class == 0 || e.size <= 0 || p.path(stem, e.class)? != "Engine.Texture" {
                continue;
            }
            let read = |d: &[u8]| properties(&mut Reader { data: d }, &p, false);
            let len = e.size as usize;
            let prefix = request(input, out, e.offset as usize, len.min(4096))?;
            let props = match read(&prefix) {
                Err(_) if len > prefix.len() => read(&request(
                    input,
                    out,
                    e.offset as usize,
                    len.min(4 * 1024 * 1024),
                )?)?,
                result => result?,
            };
            let Animation {
                next,
                min,
                max,
                prime,
            } = props.animation;
            if next.is_none() && min.is_none() && max.is_none() && prime.is_none() {
                continue;
            }
            let mut s = format!(
                r#"{{"ref":{},"path":{}"#,
                i + 1,
                quoted(&p.path(stem, i as i32 + 1)?)
            );
            if let Some(id) = next {
                write!(s, r#","next":{id}"#).unwrap();
                if id != 0 {
                    if let Ok(path) = p.path(stem, id) {
                        write!(s, r#","target":{}"#, quoted(&path)).unwrap();
                    }
                }
            }
            if let Some(v) = min {
                write!(s, r#","min":{v}"#).unwrap();
            }
            if let Some(v) = max {
                write!(s, r#","max":{v}"#).unwrap();
            }
            if let Some(v) = prime {
                write!(s, r#","prime":{v}"#).unwrap();
            }
            s.push('}');
            bytes += s.len() + 1;
            if bytes > OUTPUT_LIMIT {
                return Err("animation metadata limit");
            }
            rows.push(s);
        }
    }
    Ok(format!(r#"{{"objects":[{}]}}"#, rows.join(",")))
}
pub fn inspect(stem: &str, size: &str) -> io::Result<()> {
    let n = size.parse().map_err(|_| io::Error::other("invalid size"))?;
    let mut out = io::stdout().lock();
    let result = scan(stem, &mut io::stdin().lock(), &mut out, n).map_err(io::Error::other)?;
    writeln!(out, "{result}")
}
#[test]
fn signed_links_and_explicit_zero_rates() {
    let mut a = Animation::default();
    a.field("AnimNext", 5, &[0x83], false).unwrap();
    assert_eq!(a.next, Some(-3));
    a.field("MinFrameRate", 4, &0f32.to_le_bytes(), false)
        .unwrap();
    assert_eq!(a.min, Some(0.));
    assert_eq!(a.max, None);
    assert!(a.field("MinFrameRate", 4, &[0; 4], false).is_err());
    assert!(
        a.field("MaxFrameRate", 4, &f32::NAN.to_le_bytes(), false)
            .is_err()
    );
    assert!(a.field("AnimNext", 5, &[1, 0], false).is_err());
}
