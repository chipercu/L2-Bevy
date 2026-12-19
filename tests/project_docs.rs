//! Check repository-local Markdown links after moving guides or reports.
use std::{fs, path::Path};

fn check_file(file: &Path, broken: &mut Vec<String>) {
    let source = fs::read_to_string(file).unwrap();
    let mut fenced = false;
    for (line, text) in source.lines().enumerate() {
        if text.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        for link in text.split("](").skip(1) {
            let Some((target, _)) = link.split_once(')') else {
                continue;
            };
            let relative = target.split(['#', '?']).next().unwrap().trim();
            if relative.is_empty() || relative.contains(':') || relative.starts_with('/') {
                continue;
            }
            let path = file.parent().unwrap().join(relative.replace("%20", " "));
            if !path.exists() {
                broken.push(format!("{}:{} -> {}", file.display(), line + 1, relative));
            }
        }
    }
}

fn check_tree(dir: &Path, broken: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            check_tree(&path, broken);
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "md") {
            check_file(&path, broken);
        }
    }
}

#[test]
fn local_document_links_resolve() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut broken = Vec::new();
    for guide in ["README.md", "tools/l2-world-extractor/README.md"] {
        check_file(&root.join(guide), &mut broken);
    }
    check_tree(&root.join("docs"), &mut broken);
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
