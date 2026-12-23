//! Read the shared editor source configuration without changing it.
use std::{fs, io, path::Path};
pub fn local_path(value: &str) -> io::Result<&Path> {
    let path = Path::new(value);
    if !path.is_absolute()
        || path.parent().is_none()
        || value.chars().any(char::is_control)
        || value.len() > 4096
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(io::Error::other("Expected an absolute local directory"));
    }
    #[cfg(windows)]
    if !matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
        || value[2..].contains(':')
    {
        return Err(io::Error::other("Expected a local drive"));
    }
    Ok(path)
}

// Keep other editor settings intact when changing the source list.
pub fn settings(config: &Path) -> io::Result<(Vec<String>, String)> {
    let content = match fs::read_to_string(config) {
        Ok(value) => value,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Default::default()),
        Err(e) => return Err(e),
    };
    let mut roots = vec![];
    let mut other = String::new();
    let mut sources = false;
    for line in content.trim_start_matches('\u{feff}').lines() {
        let entry = line.trim();
        if entry.starts_with('[') && entry.ends_with(']') {
            sources = entry == "[sources]";
            if sources {
                continue;
            }
        }
        if !sources {
            other.push_str(line);
            other.push('\n');
        } else if !entry.is_empty() && !entry.starts_with(['#', ';']) {
            let value = entry
                .strip_prefix("root=")
                .ok_or_else(|| io::Error::other("Invalid source entry"))?;
            local_path(value)?;
            roots.push(value.to_owned());
        }
    }
    Ok((roots, other))
}

pub fn saved_roots(config: &Path) -> io::Result<Vec<String>> {
    Ok(settings(config)?.0)
}
