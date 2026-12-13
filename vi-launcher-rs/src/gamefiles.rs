//! A saved list of the files in the game folder, so a later check can name the files that went
//! missing. The launcher never downloads game files: it only says which one is not there.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GameFile {
    /// Path inside the game folder, with `/` separators.
    pub path: String,
    pub size: u64,
}

/// Where the saved list lives, beside the launcher's own settings.
pub fn list_file() -> PathBuf {
    config::root().join("game-files.json")
}

/// Every file under `root`, named relative to it and sorted by path.
pub fn scan(root: &Path) -> Vec<GameFile> {
    let mut files = Vec::new();
    walk(root, root, &mut files);
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files
}

fn walk(root: &Path, dir: &Path, files: &mut Vec<GameFile>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let meta = match entry.metadata() {
            Ok(meta) => meta,
            Err(_) => continue,
        };

        if meta.is_dir() {
            walk(root, &path, files);
        } else if meta.is_file() {
            let relative = path.strip_prefix(root).unwrap_or(&path);
            files.push(GameFile {
                path: relative.to_string_lossy().replace('\\', "/"),
                size: meta.len(),
            });
        }
    }
}

pub fn save(files: &[GameFile]) -> Result<(), String> {
    config::ensure_root();
    let text = serde_json::to_string_pretty(files).map_err(|err| err.to_string())?;
    std::fs::write(list_file(), text)
        .map_err(|err| format!("Could not write {}: {err}", list_file().display()))
}

pub fn load() -> Option<Vec<GameFile>> {
    let text = std::fs::read_to_string(list_file()).ok()?;
    serde_json::from_str(&text).ok()
}

/// What a check found against the saved list.
pub struct Check {
    /// Saved files that are not in the folder now.
    pub missing: Vec<String>,
    /// Saved files that are there with a different size.
    pub changed: Vec<String>,
    /// Files in the folder that the saved list does not know.
    pub extra: usize,
}

pub fn compare(saved: &[GameFile], root: &Path) -> Check {
    let current: HashMap<String, u64> = scan(root)
        .into_iter()
        .map(|file| (file.path, file.size))
        .collect();

    let mut missing = Vec::new();
    let mut changed = Vec::new();
    for file in saved {
        match current.get(&file.path) {
            None => missing.push(file.path.clone()),
            Some(size) if *size != file.size => changed.push(file.path.clone()),
            Some(_) => {}
        }
    }

    let known: HashSet<&str> = saved.iter().map(|file| file.path.as_str()).collect();
    let extra = current
        .keys()
        .filter(|path| !known.contains(path.as_str()))
        .count();

    Check {
        missing,
        changed,
        extra,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_names_a_deleted_file_and_a_resized_one() {
        let dir = std::env::temp_dir().join(format!("vi-game-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("data")).expect("temp dir");
        std::fs::write(dir.join("game.exe"), vec![0u8; 10]).expect("stub file");
        std::fs::write(dir.join("data").join("pack.bin"), vec![0u8; 20]).expect("stub file");

        let saved = scan(&dir);
        assert_eq!(saved.len(), 2);

        std::fs::remove_file(dir.join("data").join("pack.bin")).expect("delete a file");
        std::fs::write(dir.join("game.exe"), vec![0u8; 11]).expect("resize a file");

        let check = compare(&saved, &dir);
        assert_eq!(check.missing, vec!["data/pack.bin".to_string()]);
        assert_eq!(check.changed, vec!["game.exe".to_string()]);
        assert_eq!(check.extra, 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
