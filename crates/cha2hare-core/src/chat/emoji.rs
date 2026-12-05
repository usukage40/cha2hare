use crate::error::{Error, Result};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct EmojiPack {
    items: BTreeMap<String, String>,
    icons_dir: PathBuf,
}

impl EmojiPack {
    pub fn load(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path).map_err(|err| Error::io(path, err))?;
        let manifest: Manifest =
            serde_json::from_str(&text).map_err(|err| Error::json(path, err))?;
        let items = manifest
            .items
            .into_iter()
            .filter_map(|item| Some((item.key?, item.icon?)))
            .filter(|(key, icon)| !key.is_empty() && !icon.is_empty())
            .collect();
        let dir = path.parent().unwrap_or_else(|| Path::new("."));
        let icons_dir = if dir.join("emoji").is_dir() {
            dir.join("emoji")
        } else {
            dir.to_path_buf()
        };
        Ok(Self { items, icons_dir })
    }

    pub fn icon(&self, key: &str) -> Option<&str> {
        self.items.get(key).map(String::as_str)
    }

    pub fn icons_dir(&self) -> &Path {
        &self.icons_dir
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[derive(Debug, Deserialize)]
struct Manifest {
    #[serde(default)]
    items: Vec<Item>,
}

#[derive(Debug, Deserialize)]
struct Item {
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    icon: Option<String>,
}
