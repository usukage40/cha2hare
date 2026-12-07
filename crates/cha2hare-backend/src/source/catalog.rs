use crate::error::{Error, Result};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// why: 表情清单只登记id到文件名的映射，图标目录由调用方按清单所在目录推出。
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    items: BTreeMap<String, String>,
    icons_dir: PathBuf,
}

impl Catalog {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|err| Error::io(path, err))?;
        let manifest: Manifest = serde_json::from_str(&text)
            .map_err(|err| Error::io(path, std::io::Error::other(err)))?;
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

    pub fn icon(&self, id: &str) -> Option<&str> {
        self.items.get(id).map(String::as_str)
    }

    pub fn icons_dir(&self) -> &Path {
        &self.icons_dir
    }

    /// why: 清单把id翻译成文件名，但抓取结果里的id本身常就是图标文件名，直接命中时优先用它。
    pub fn resolve(&self, id: &str) -> Option<PathBuf> {
        if let Some(file) = self.icon(id) {
            return Some(self.icons_dir.join(file));
        }
        self.direct(id)
    }

    fn direct(&self, id: &str) -> Option<PathBuf> {
        let candidate = self.icons_dir.join(id);
        if candidate.is_file() {
            return Some(candidate);
        }
        for extension in ["png", "webp", "gif", "jpg"] {
            let path = self.icons_dir.join(format!("{id}.{extension}"));
            if path.is_file() {
                return Some(path);
            }
        }
        None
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

#[cfg(test)]
mod tests {
    use super::Catalog;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("tests/fixtures")
            .join(name)
    }

    #[test]
    fn reads_items_and_drops_incomplete_entries() {
        let catalog = Catalog::load(&fixture("emoji.json")).unwrap();
        assert_eq!(catalog.len(), 2);
        assert_eq!(catalog.icon("笑"), Some("smile.png"));
        assert_eq!(catalog.icon(""), None);
    }

    #[test]
    fn points_icons_at_the_sibling_emoji_directory() {
        let catalog = Catalog::load(&fixture("emoji.json")).unwrap();
        assert!(catalog.icons_dir().ends_with("emoji"));
        let path = catalog.resolve("哭").expect("应当能解析出图标路径");
        assert!(path.ends_with("cry.png"));
    }

    #[test]
    fn unknown_keys_resolve_to_nothing() {
        let catalog = Catalog::load(&fixture("emoji.json")).unwrap();
        assert!(catalog.resolve("不存在").is_none());
    }

    #[test]
    fn falls_back_to_the_id_as_a_file_name() {
        let catalog = Catalog::load(&fixture("emoji.json")).unwrap();
        let path = catalog
            .resolve("smile")
            .expect("id本身就是文件名时应当直接命中");
        assert!(path.ends_with("smile.png"));
        assert!(path.is_file());
    }

    #[test]
    fn reports_unreadable_manifest() {
        let err = Catalog::load(&fixture("missing.json")).unwrap_err();
        assert!(format!("{err}").contains("missing.json"));
    }
}
