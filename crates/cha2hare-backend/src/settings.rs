//! why: 字体选择要跨启动保留，设置落在用户数据目录下的固定文件，读写都经过这里。

use crate::error::{Error, Result};
use crate::fonts::FontFace;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// why: 眼下只有字体一项，仍用结构体承载，往后加比例或开关不必换文件格式。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub font: Option<FontFace>,
}

impl Settings {
    pub fn path() -> Option<PathBuf> {
        dirs::data_local_dir().map(|base| base.join("cha2hare").join("settings.json"))
    }

    /// why: 设置读不出来就当作没有，缺字体只影响预览，不该拦住启动。
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// why: 先写临时文件再改名，写到一半失败不会留下半份设置。
    pub fn save(&self, path: &Path) -> Result<()> {
        let Some(dir) = path.parent() else {
            return Err(Error::io(
                path,
                std::io::Error::other("设置文件没有所在目录"),
            ));
        };
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir).map_err(|err| Error::io(dir, err))?;
        }
        let text = serde_json::to_string_pretty(self)
            .map_err(|err| Error::io(path, std::io::Error::other(err)))?;
        let staged = path.with_extension("json.part");
        std::fs::write(&staged, text).map_err(|err| Error::io(&staged, err))?;
        std::fs::rename(&staged, path).map_err(|err| Error::io(path, err))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Settings;
    use crate::fonts::FontFace;
    use std::path::{Path, PathBuf};

    fn dir(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("cha2hare-settings-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        path
    }

    #[test]
    fn round_trips_the_font_choice() {
        let dir = dir("round-trip");
        let path = dir.join("settings.json");
        let settings = Settings {
            font: Some(FontFace::with_index(
                Path::new("/Library/Fonts/example.ttc"),
                3,
            )),
        };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_settings_that_still_hold_a_bare_font_path() {
        let dir = dir("bare-path");
        let path = dir.join("settings.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "{\"font\":\"/Library/Fonts/example.ttf\"}").unwrap();
        assert_eq!(
            Settings::load(&path).font,
            Some(FontFace::new(Path::new("/Library/Fonts/example.ttf")))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn falls_back_to_defaults_for_missing_or_broken_files() {
        let dir = dir("broken");
        let path = dir.join("settings.json");
        assert_eq!(Settings::load(&path), Settings::default());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        let _ = std::fs::remove_dir_all(Path::new(&dir));
    }
}
