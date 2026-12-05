use std::collections::HashSet;
use std::path::{Path, PathBuf};

const SKIPPED_DIRS: [&str; 4] = ["target", ".git", "node_modules", ".cargo-home"];

pub fn sources(roots: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut seen = HashSet::new();
    let mut collected = Vec::new();

    for root in roots {
        if root.is_file() {
            if root.extension().is_some_and(|ext| ext == "rs") && seen.insert(root.clone()) {
                collected.push(root.clone());
            }
            continue;
        }
        if !root.is_dir() {
            return Err(format!("路径不存在: {}", root.display()));
        }
        let mut found = Vec::new();
        walk(root, &mut found)?;
        found.sort();
        for path in found {
            if seen.insert(path.clone()) {
                collected.push(path);
            }
        }
    }

    Ok(collected)
}

fn walk(directory: &Path, found: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(directory)
        .map_err(|error| format!("无法读取 {}: {error}", directory.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("无法读取 {}: {error}", directory.display()))?;
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            if SKIPPED_DIRS.iter().any(|skipped| name == *skipped) {
                continue;
            }
            walk(&path, found)?;
            continue;
        }
        if path.extension().is_some_and(|ext| ext == "rs") {
            found.push(path);
        }
    }
    Ok(())
}
