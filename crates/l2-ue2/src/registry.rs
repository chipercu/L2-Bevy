//! Project asset identities and the dependency closure of the selected mesh sections.
//! A frame carries a relative filename, revision and mesh slots, then the same
//! in-memory package bytes used by the editor. This command never opens a path.
use super::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

type Key = (usize, i32);
type GraphResult<T> = std::result::Result<T, String>;
const FRAME_LIMIT: usize = 4 * 1024 * 1024;
const NODE_LIMIT: usize = 100_000;

// Stable FNV-1a over a versioned, case-folded package.object path. This is
// a compact logical key, never a content digest or integrity check.
pub fn asset_id(path: &str) -> u64 {
    b"l2:asset:1\0"
        .iter()
        .chain(path.to_lowercase().as_bytes())
        .fold(0xcbf29ce484222325u64, |a, &b| {
            (a ^ u64::from(b)).wrapping_mul(0x100000001b3)
        })
}

// Only repeated paths use an export-scoped key. Index alone is unstable
// across package revisions, so include the verified source digest as well.
pub fn qualified_id(path: &str, sha: &str, reference: i32) -> u64 {
    asset_id(&format!("{path}\0{sha}\0{reference}"))
}

struct Source {
    file: String,
    sha: String,
    stem: String,
    package: Package,
    bytes: Vec<u8>,
    roots: BTreeMap<i32, Vec<Option<i32>>>,
}
fn number(s: &str) -> GraphResult<i32> {
    s.parse().map_err(|_| "invalid signed reference".into())
}
impl Source {
    fn new(header: &str, bytes: Vec<u8>) -> GraphResult<Self> {
        let package = parse(&bytes)?;
        Self::from_package(header, package, bytes)
    }
    fn from_package(header: &str, package: Package, bytes: Vec<u8>) -> GraphResult<Self> {
        let mut parts = header.split('\t');
        let file = parts.next().unwrap();
        let sha = parts.next().ok_or("missing revision")?;
        let roots_text = parts.next().ok_or("missing root list")?;
        let stem = file
            .rsplit('/')
            .next()
            .unwrap()
            .rsplit_once('.')
            .ok_or("missing package extension")?
            .0;
        if parts.next().is_some()
            || file.len() > 1024
            || file.contains(['\\', ':'])
            || file.split('/').any(|s| matches!(s, "" | "." | ".."))
            || file.chars().any(char::is_control)
            || stem.is_empty()
            || stem.contains('.')
            || sha.len() != 64
            || !sha.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("invalid source metadata".into());
        }
        let mut roots = BTreeMap::new();
        for row in roots_text.split(';').filter(|s| !s.is_empty()) {
            let (id, list) = row.split_once(':').ok_or("invalid root")?;
            let id = number(id)?;
            let slots = if list == "@" {
                vec![]
            } else {
                list.split(',')
                    .map(|x| {
                        if x.is_empty() {
                            Ok(None)
                        } else {
                            number(x).map(Some)
                        }
                    })
                    .collect::<GraphResult<Vec<_>>>()?
            };
            if id < 1
                || id as usize > package.exports.len()
                || slots.len() > 1024
                || roots.insert(id, slots).is_some()
            {
                return Err("invalid mesh or duplicate mesh".into());
            }
        }
        Ok(Self {
            file: file.into(),
            sha: sha.into(),
            stem: stem.into(),
            package,
            bytes,
            roots,
        })
    }
    fn path(&self, id: i32) -> Result<String> {
        self.package.path(&self.stem, id)
    }
    fn class(&self, id: i32) -> Result<String> {
        let class = self.package.exports[id as usize - 1].class;
        if class == 0 {
            Ok("Core.Class".into())
        } else {
            self.path(class)
        }
    }
    fn inputs(
        &self,
        id: i32,
        class: &str,
        node: &mut material_ir::Node,
        mut read: impl FnMut(usize, usize) -> GraphResult<Vec<u8>>,
    ) -> GraphResult<(&'static str, Vec<Input>)> {
        if let Some(slots) = self.roots.get(&id)
            && (!slots.is_empty() || class == "Engine.StaticMesh")
        {
            if class != "Engine.StaticMesh" {
                return Err("unexpected mesh class".into());
            }
            return Ok((
                "mesh",
                slots
                    .iter()
                    .enumerate()
                    .map(|(slot, &reference)| Input {
                        name: slot.to_string(),
                        port: format!("\"slot\":{slot}"),
                        reference,
                    })
                    .collect(),
            ));
        }
        match class {
            _ if class == "Engine.Texture" || material_ir::is_material(class) => {
                let e = &self.package.exports[id as usize - 1];
                let start = e.offset as usize;
                let data = read(start, e.size as usize)?;
                if data.is_empty() && class == "Engine.Texture" {
                    return Ok(("texture", vec![]));
                }
                let (tags, links) = texture::node(&data, &self.package, class != "Engine.Texture")?;
                node.tags = tags;
                Ok((
                    if class == "Engine.Texture" {
                        "texture"
                    } else {
                        "material"
                    },
                    links
                        .into_iter()
                        .map(|(name, id)| Input {
                            name: name.clone(),
                            port: format!("\"property\":{}", quoted(&name)),
                            reference: Some(id),
                        })
                        .collect(),
                ))
            }
            _ => Ok(("unsupported", Vec::new())),
        }
    }
}

struct Input {
    name: String,
    port: String,
    reference: Option<i32>,
}
struct Registry<'a> {
    sources: &'a [Source],
    objects: BTreeMap<String, Vec<Key>>,
    packages: BTreeSet<String>,
}
impl<'a> Registry<'a> {
    fn new(sources: &'a [Source]) -> GraphResult<Self> {
        let mut objects: BTreeMap<String, Vec<Key>> = BTreeMap::new();
        let mut files = BTreeSet::new();
        let mut packages = BTreeSet::new();
        let mut path_bytes = 0usize;
        for (i, s) in sources.iter().enumerate() {
            packages.insert(s.stem.to_lowercase());
            if !files.insert(s.file.to_lowercase()) {
                return Err(format!("ambiguous package {}", s.stem));
            }
            for n in 1..=s.package.exports.len() as i32 {
                let path = s.path(n)?.to_lowercase();
                path_bytes += path.len();
                if path_bytes > OUTPUT_LIMIT || objects.len() >= 1_000_000 {
                    return Err("object index limit".into());
                }
                objects.entry(path).or_default().push((i, n));
            }
        }
        Ok(Self {
            sources,
            objects,
            packages,
        })
    }
    fn resolve(&self, i: usize, id: i32, path: &str) -> Result<Key> {
        // Positive references already identify the exact local export.
        if id > 0 {
            return Ok((i, id));
        }
        let lower = path.to_lowercase();
        let candidates = self.objects.get(&lower).ok_or(
            if self.packages.contains(lower.split('.').next().unwrap()) {
                "missing-object"
            } else {
                "missing-package"
            },
        )?;
        let p = &self.sources[i].package;
        let imp = &p.imports[id.unsigned_abs() as usize - 1];
        let expected = format!("{}.{}", p.names[imp.package], p.names[imp.class]).to_lowercase();
        let mut found = None;
        for &(j, r) in candidates {
            if self.sources[j].class(r)?.to_lowercase() == expected
                && found.replace((j, r)).is_some()
            {
                return Err("ambiguous-object");
            }
        }
        found.ok_or("class-mismatch")
    }
    fn identity(&self, (i, id): Key, path: &str) -> u64 {
        if self.objects[&path.to_lowercase()].len() == 1 {
            asset_id(path)
        } else {
            qualified_id(path, &self.sources[i].sha, id)
        }
    }

    fn build(&self) -> GraphResult<String> {
        self.build_with(|i, start, n| Ok(self.sources[i].bytes[start..start + n].to_vec()))
    }
    fn build_with(
        &self,
        mut read: impl FnMut(usize, usize, usize) -> GraphResult<Vec<u8>>,
    ) -> GraphResult<String> {
        let mut queue = VecDeque::new();
        let mut seen = BTreeSet::new();
        for (i, s) in self.sources.iter().enumerate() {
            for &root in s.roots.keys() {
                self.resolve(i, root, &s.path(root)?)?;
                queue.push_back((i, root));
                seen.insert((i, root));
            }
        }
        let mut records = BTreeMap::new();
        let mut graph = material_ir::Graph::new();
        let mut issues = 0;
        let mut size = 0;
        while let Some((i, id)) = queue.pop_front() {
            if seen.len() > NODE_LIMIT {
                return Err("asset count limit".into());
            }
            let source = &self.sources[i];
            let path = source.path(id)?;
            let class = source.class(id)?;
            let mut node = material_ir::Node {
                class: class.clone(),
                ..Default::default()
            };
            let (kind, inputs) = source
                .inputs(id, &class, &mut node, |start, n| read(i, start, n))
                .map_err(|e| format!("{path}: {e}"))?;
            if kind == "unsupported" {
                issues += 1;
            }
            let mut deps = BTreeSet::new();
            let mut links = Vec::new();
            for Input {
                port,
                reference,
                name,
            } in inputs
            {
                let mut link = format!("{{{port}");
                let status = match reference {
                    None => "absent",
                    Some(0) => {
                        node.inputs.push((name.clone(), None));
                        link.push_str(",\"ref\":0");
                        "null"
                    }
                    Some(r) => {
                        let target = source.path(r)?;
                        write!(link, ",\"ref\":{r},\"path\":{}", quoted(&target)).unwrap();
                        match self.resolve(i, r, &target) {
                            Ok(key) => {
                                let dep = self.identity(key, &target);
                                if seen.insert(key) {
                                    queue.push_back(key);
                                }
                                deps.insert(dep);
                                node.inputs.push((name.clone(), Some(dep)));
                                write!(link, ",\"targetId\":\"{dep:016x}\"").unwrap();
                                if r > 0 { "local" } else { "external" }
                            }
                            Err(reason) => {
                                node.missing = true;
                                issues += 1;
                                reason
                            }
                        }
                    }
                };
                write!(link, ",\"status\":{}}}", quoted(status)).unwrap();
                size += link.len();
                if size > OUTPUT_LIMIT {
                    return Err("asset report limit".into());
                }
                links.push(link);
            }
            let deps = deps
                .into_iter()
                .map(|x| format!("\"{x:016x}\""))
                .collect::<Vec<_>>()
                .join(",");
            let key = self.identity((i, id), &path);
            if kind != "mesh" {
                graph.insert(key, node);
            }
            let mut record = format!(
                concat!(
                    r#"{{"id":"{:016x}","kind":"{}","path":{},"classPath":{},"file":{},"packageHash":"{}","ref":{},"#,
                    r#""dependencies":[{}],"links":[{}]}}"#
                ),
                key,
                kind,
                quoted(&path),
                quoted(&class),
                quoted(&source.file),
                source.sha,
                id,
                deps,
                links.join(",")
            );
            if kind == "mesh" {
                // Only USX files that name this property can contain a true tag.
                let billboard = if source
                    .package
                    .names
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case("bUseBillBoard"))
                {
                    let e = &source.package.exports[id as usize - 1];
                    let bytes = read(i, e.offset as usize, e.size as usize)?;
                    texture::billboard(&bytes, &source.package)?
                } else {
                    false
                };
                record.pop();
                write!(record, ",\"billboard\":{billboard}}}").unwrap();
            }
            if key != asset_id(&path) {
                record.pop();
                record.push_str(",\"qualified\":true}");
            }
            size += record.len() - links.iter().map(String::len).sum::<usize>();
            if size > OUTPUT_LIMIT {
                return Err("asset report limit".into());
            }
            if records.insert(key, record).is_some() {
                return Err(format!("AssetId collision at {path}"));
            }
        }
        for (key, record) in &mut records {
            if graph.contains_key(key) {
                let ir = material_ir::compile(*key, &graph);
                size += ir.len() + 6;
                if size > OUTPUT_LIMIT {
                    return Err("material report limit".into());
                }
                record.pop();
                write!(record, ",\"ir\":{ir}}}").unwrap();
            }
        }
        Ok(format!(
            r#"{{"schema":1,"issues":{issues},"assets":[{}]}}"#,
            records.into_values().collect::<Vec<_>>().join(",")
        ))
    }
}

fn load(mut input: impl Read) -> io::Result<Vec<Source>> {
    let mut sources = Vec::new();
    let mut total = 0;
    loop {
        let mut word = [0; 4];
        input.read_exact(&mut word)?;
        let n = u32::from_le_bytes(word) as usize;
        if n == 0 {
            break;
        }
        if n > FRAME_LIMIT || sources.len() >= 1024 {
            return Err(io::Error::other("frame limit"));
        }
        let mut header = vec![0; n];
        input.read_exact(&mut header)?;
        input.read_exact(&mut word)?;
        let len = u32::from_le_bytes(word) as usize;
        total += len + n;
        if total > LIMIT {
            return Err(io::Error::other("asset batch size limit"));
        }
        let mut bytes = vec![0; len];
        input.read_exact(&mut bytes)?;
        let header = std::str::from_utf8(&header).map_err(io::Error::other)?;
        sources.push(Source::new(header, bytes).map_err(io::Error::other)?);
    }
    Ok(sources)
}

// Size-prefixed manifest followed by bounded range replies. Only source
// indices from this manifest may be requested. The host retains file handles.
fn stream_graph(mut input: impl Read, mut out: impl Write) -> io::Result<()> {
    let mut word = [0; 4];
    input.read_exact(&mut word)?;
    let n = u32::from_le_bytes(word) as usize;
    if !(1..=FRAME_LIMIT).contains(&n) {
        return Err(io::Error::other("graph header limit"));
    }
    let mut bytes = vec![0; n];
    input.read_exact(&mut bytes)?;
    let text = std::str::from_utf8(&bytes).map_err(io::Error::other)?;
    let mut sources = Vec::new();
    let mut objects = 0usize;
    let mut names = 0usize;
    for (index, line) in text.lines().enumerate() {
        let (size, header) = line
            .split_once('\t')
            .ok_or_else(|| io::Error::other("missing package size"))?;
        let size = size.parse::<usize>().map_err(io::Error::other)?;
        if index >= 128 || !(HEADER..=LIMIT).contains(&size) {
            return Err(io::Error::other("graph package limit"));
        }
        writeln!(out, r#"{{"source":{index}}}"#)?;
        let pkg = streamed(&mut input, &mut out, size).map_err(io::Error::other)?;
        objects += pkg.exports.len() + pkg.imports.len() + pkg.names.len();
        names += pkg.names.iter().map(String::len).sum::<usize>();
        if objects > 2_000_000 || names > OUTPUT_LIMIT {
            return Err(io::Error::other("graph table limit"));
        }
        sources.push(Source::from_package(header, pkg, Vec::new()).map_err(io::Error::other)?);
    }
    if !sources.iter().any(|s| !s.roots.is_empty()) {
        return Err(io::Error::other("no graph roots"));
    }
    let mut active = None;
    let report = Registry::new(&sources)
        .and_then(|registry| {
            registry.build_with(|index, start, n| {
                if active != Some(index) {
                    writeln!(out, r#"{{"source":{index}}}"#).map_err(|_| "graph write failed")?;
                    active = Some(index);
                }
                request(&mut input, &mut out, start, n).map_err(String::from)
            })
        })
        .map_err(io::Error::other)?;
    writeln!(out, "{report}")
}

pub fn export_stream() -> io::Result<()> {
    stream_graph(io::stdin().lock(), io::stdout().lock())
}

#[test]
fn invalid_graph_manifest_never_requests_ranges() {
    for text in ["", "0\tx", "268435457\tx", "garbage"] {
        let mut bytes = (text.len() as u32).to_le_bytes().to_vec();
        bytes.extend(text.as_bytes());
        let mut out = Vec::new();
        assert!(stream_graph(&bytes[..], &mut out).is_err());
        assert!(out.is_empty());
    }
}

/// Build a trial graph from the declared closure without retaining every
/// decoded texture package. Reloads are checked by the caller against its plan.
pub fn file_graph(
    headers: &[String],
    mut load: impl FnMut(usize) -> io::Result<Vec<u8>>,
) -> io::Result<String> {
    if headers.is_empty() || headers.len() > 128 {
        return Err(io::Error::other("graph package limit"));
    }
    let mut sources = Vec::new();
    let mut objects = 0;
    let mut names = 0;
    for (i, header) in headers.iter().enumerate() {
        let data = load(i)?;
        let pkg = parse(&data).map_err(io::Error::other)?;
        objects += pkg.exports.len() + pkg.imports.len() + pkg.names.len();
        names += pkg.names.iter().map(String::len).sum::<usize>();
        if objects > 2_000_000 || names > OUTPUT_LIMIT {
            return Err(io::Error::other("graph table limit"));
        }
        sources.push(Source::from_package(header, pkg, Vec::new()).map_err(io::Error::other)?);
    }
    let mut cache = None;
    Registry::new(&sources)
        .and_then(|r| {
            r.build_with(|i, start, len| {
                if !matches!(&cache,Some((id,_)) if *id==i) {
                    cache = Some((i, load(i).map_err(|e| e.to_string())?));
                }
                cache
                    .as_ref()
                    .unwrap()
                    .1
                    .get(start..start + len)
                    .map(Vec::from)
                    .ok_or_else(|| "graph range".to_owned())
            })
        })
        .map_err(io::Error::other)
}
pub fn graph(input: impl Read) -> io::Result<String> {
    let sources = load(input)?;
    let graph = Registry::new(&sources)
        .and_then(|r| r.build())
        .map_err(io::Error::other)?;
    Ok(graph)
}
pub fn export() -> io::Result<()> {
    io::stdout()
        .lock()
        .write_all(graph(io::stdin().lock())?.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Source {
        let package = Package {
            version: 123,
            flags: 0,
            names: [
                "Engine.StaticMesh",
                "Engine.Texture",
                "Tree",
                "Bark",
                "Absent.Texture",
            ]
            .map(str::to_owned)
            .to_vec(),
            imports: [0, 1, 4]
                .into_iter()
                .map(|name| Import {
                    object: Object { name, outer: 0 },
                    package: 0,
                    class: 1,
                })
                .collect(),
            exports: [(2, -1), (3, -2)]
                .into_iter()
                .map(|(name, class)| Export {
                    object: Object { name, outer: 0 },
                    class,
                    base: 0,
                    flags: 0,
                    size: 0,
                    offset: 0,
                })
                .collect(),
        };
        Source {
            file: "StaticMeshes/Forest.usx".into(),
            sha: "1".repeat(64),
            stem: "Forest".into(),
            package,
            bytes: vec![],
            roots: BTreeMap::from([(1, vec![Some(2), Some(2), Some(0), None, Some(-3)])]),
        }
    }
    #[test]
    fn camera_facing_requires_an_explicit_boolean_on_the_mesh() {
        let mut s = fixture();
        s.package
            .names
            .extend(["None".into(), "bUseBillBoard".into()]);
        s.roots.insert(1, vec![]);
        s.package.exports[0].size = 3;
        for (tag, expected) in [(0x83, "true"), (3, "false")] {
            s.bytes = vec![6, tag, 5];
            let sources = std::slice::from_ref(&s);
            let json = Registry::new(sources).unwrap().build().unwrap();
            assert!(json.contains(&format!("\"billboard\":{expected}")));
        }
        assert!(!texture::billboard(&[5], &s.package).unwrap());
        for bytes in [&[6, 0x83, 6, 3, 5][..], &[6, 1, 1, 5], &[6, 0x83]] {
            assert!(texture::billboard(bytes, &s.package).is_err());
        }
    }
    #[test]
    fn identity_is_independent_of_case_revision_and_export_index() {
        assert_eq!(
            asset_id("gludio_tree_S.General.Gludio_ge_tree05"),
            0xf04817b727bee340
        );
        assert_eq!(asset_id("FOREST.Bark"), asset_id("forest.bark"));
        assert_ne!(asset_id("forest.bark"), asset_id("OTHER.bark"));
        let mut source = fixture();
        let tree = asset_id(&source.path(1).unwrap());
        let bark = asset_id(&source.path(2).unwrap());
        source.sha = "2".repeat(64);
        source.package.exports.swap(0, 1);
        source.roots = BTreeMap::from([(2, vec![Some(1)])]);
        let json = Registry::new(&[source]).unwrap().build().unwrap();
        assert!(json.contains(&format!("\"id\":\"{tree:016x}\"")));
        assert!(json.contains(&format!("\"targetId\":\"{bark:016x}\"")));
    }
    #[test]
    fn distinct_slots_share_one_dependency_and_keep_non_targets() {
        let json = Registry::new(&[fixture()]).unwrap().build().unwrap();
        assert_eq!(json.matches("\"targetId\"").count(), 2);
        assert_eq!(json.matches("\"kind\":\"texture\"").count(), 1);
        assert!(json.contains(&format!(
            "\"dependencies\":[\"{:016x}\"]",
            asset_id("forest.bark")
        )));
        for status in ["absent", "null", "missing-package"] {
            assert!(json.contains(&format!("\"status\":\"{status}\"")));
        }
    }
    #[test]
    fn cycles_are_finite_and_incompatible_imports_are_not_bound() {
        let mut source = fixture();
        source.roots.insert(1, vec![Some(1), Some(-3)]);
        source.package.names[4] = "Forest.Bark".into();
        let json = Registry::new(&[source]).unwrap().build().unwrap();
        assert_eq!(json.matches("\"kind\":\"mesh\"").count(), 1);
        assert!(json.contains("class-mismatch"));
        assert_eq!(json.matches("\"targetId\"").count(), 1);
    }
    #[test]
    fn typed_imports_require_a_unique_class_even_when_stems_match() {
        let a = fixture();
        let mut b = fixture();
        b.file = "Textures/Forest.utx".into();
        b.package.names[3] = "Tree".into();
        let mut c = fixture();
        c.package.names[0] = "Engine".into();
        c.package.names[1] = "Texture".into();
        c.package.names[4] = "Forest.Tree".into();
        c.file = "StaticMeshes/Other.usx".into();
        c.stem = "Other".into();
        let mut inputs = [a, b, c];
        assert_eq!(
            Registry::new(&inputs)
                .unwrap()
                .resolve(2, -3, "Forest.Tree"),
            Ok((1, 2))
        );
        inputs[0].package.names[3] = "Tree".into();
        assert_eq!(
            Registry::new(&inputs)
                .unwrap()
                .resolve(2, -3, "Forest.Tree"),
            Err("ambiguous-object")
        );
    }
    #[test]
    fn conflicts_and_truncated_frames_fail_closed() {
        let mut other = fixture();
        other.stem = "FOREST".into();
        assert!(Registry::new(&[fixture(), other]).is_err());
        let mut duplicate = fixture();
        duplicate.package.names[3] = "tree".into();
        let report = Registry::new(&[duplicate]).unwrap().build().unwrap();
        assert!(report.contains(&format!(
            "{:016x}",
            qualified_id("Forest.Tree", &"1".repeat(64), 1)
        )));
        assert!(report.contains(&format!(
            "{:016x}",
            qualified_id("Forest.Tree", &"1".repeat(64), 2)
        )));
        assert_ne!(
            qualified_id("Forest.Tree", &"1".repeat(64), 1),
            qualified_id("Forest.Tree", &"2".repeat(64), 1)
        );
        assert!(load(&[1, 0, 0, 0, 0, 3, 0, 0, 0, 1][..]).is_err());
    }
}
