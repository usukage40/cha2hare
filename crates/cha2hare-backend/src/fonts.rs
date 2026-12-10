//! why: 系统字体散落在各平台的标准目录与字体集合里，选字体要的是名字，载入要的是文件与face序号。

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// why: 一份字体文件可能装着多个face，只给路径不足以定位用户选中的那个。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FontFace {
    pub path: PathBuf,
    pub index: u32,
}

impl FontFace {
    /// why: 单face文件占多数，构造时不要求调用方写序号。
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            index: 0,
        }
    }

    /// why: 字体集合里的face要连序号一起带下去，光有路径会落到别的字重上。
    pub fn with_index(path: impl Into<PathBuf>, index: u32) -> Self {
        Self {
            path: path.into(),
            index,
        }
    }
}

// why: 旧设置文件只写路径字符串，新格式写对象，两种都收才能让用户的字体选择跨版本保留。
impl<'de> Deserialize<'de> for FontFace {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Path(PathBuf),
            Face {
                path: PathBuf,
                #[serde(default)]
                index: u32,
            },
        }

        Ok(match Repr::deserialize(deserializer)? {
            Repr::Path(path) => Self::new(path),
            Repr::Face { path, index } => Self::with_index(path, index),
        })
    }
}

/// why: 下拉框列的是字体名，选中后才换成文件与序号去载入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemFont {
    pub family: String,
    pub face: FontFace,
}

/// why: 系统字体只扫一次供多处查询，全部face与每个字体名的代表face一起留着。
#[derive(Debug, Clone)]
pub struct SystemFonts {
    faces: Vec<SystemFont>,
    families: Vec<SystemFont>,
}

impl SystemFonts {
    /// why: 扫描各平台的标准字体目录，字体集合里的每个face都算一条。
    pub fn installed() -> Self {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let mut faces: Vec<SystemFont> = Vec::new();
        let mut chosen: BTreeMap<String, (Rank, usize)> = BTreeMap::new();
        for info in db.faces() {
            let Some(font) = system_font(info) else {
                continue;
            };
            let key = font.family.to_lowercase();
            let rank = Rank::of(info);
            let slot = faces.len();
            faces.push(font);
            if chosen.get(&key).is_none_or(|(best, _)| *best > rank) {
                chosen.insert(key, (rank, slot));
            }
        }
        let families = chosen
            .into_values()
            .map(|(_, slot)| faces[slot].clone())
            .collect();
        Self { faces, families }
    }

    /// why: 展开菜单时要能看到全部face，而不只是每个字体名的代表。
    pub fn faces(&self) -> &[SystemFont] {
        &self.faces
    }

    /// why: 每个字体名只留一个face，按名称排序，菜单直接按这个顺序列。
    pub fn families(&self) -> &[SystemFont] {
        &self.families
    }

    /// why: 旧设置只存了路径，按文件回退也能把用户当初选的字体名找回来。
    pub fn family_of(&self, face: &FontFace) -> Option<&str> {
        self.faces
            .iter()
            .find(|font| font.face == *face)
            .or_else(|| self.faces.iter().find(|font| font.face.path == face.path))
            .map(|font| font.family.as_str())
    }
}

fn system_font(info: &fontdb::FaceInfo) -> Option<SystemFont> {
    let (family, _) = info.families.first()?;
    let family = family.trim();
    if family.is_empty() || family.starts_with('.') {
        return None;
    }
    let path = match &info.source {
        fontdb::Source::File(path) => path,
        fontdb::Source::SharedFile(path, _) => path,
        fontdb::Source::Binary(_) => return None,
    };
    Some(SystemFont {
        family: family.to_owned(),
        face: FontFace::with_index(path, info.index),
    })
}

// why: 常规字重与正体最接近用户对字体名的默认期待，集合首face只用来打破平局。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    slant: u8,
    weight: u16,
    collection: u8,
}

impl Rank {
    fn of(info: &fontdb::FaceInfo) -> Self {
        Self {
            slant: u8::from(!matches!(info.style, fontdb::Style::Normal)),
            weight: (i32::from(info.weight.0) - 400).unsigned_abs() as u16,
            collection: u8::from(info.index != 0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FontFace, SystemFonts};
    use std::path::Path;

    #[test]
    fn reads_the_face_from_the_saved_shape_or_a_bare_path() {
        let old: FontFace = serde_json::from_str("\"/Library/Fonts/Arial.ttf\"").unwrap();
        assert_eq!(old, FontFace::new(Path::new("/Library/Fonts/Arial.ttf")));
        let new: FontFace =
            serde_json::from_str("{\"path\":\"/System/Library/Fonts/PingFang.ttc\",\"index\":3}")
                .unwrap();
        assert_eq!(
            new,
            FontFace::with_index(Path::new("/System/Library/Fonts/PingFang.ttc"), 3)
        );
        let missing: FontFace = serde_json::from_str("{\"path\":\"/tmp/x.ttf\"}").unwrap();
        assert_eq!(missing.index, 0);
    }

    #[test]
    fn keeps_the_font_file_and_index_when_serializing() {
        let face = FontFace::with_index(Path::new("/System/Library/Fonts/PingFang.ttc"), 3);
        let text = serde_json::to_string(&face).unwrap();
        assert_eq!(
            serde_json::from_str::<FontFace>(&text).unwrap(),
            face,
            "{text}"
        );
    }

    #[test]
    fn lists_each_family_once_when_the_system_has_fonts() {
        let fonts = SystemFonts::installed();
        let families = fonts.families();
        if fonts.faces().is_empty() {
            return;
        }
        let mut names: Vec<&str> = families.iter().map(|font| font.family.as_str()).collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
        assert!(families.iter().all(|font| {
            font.face.path.is_file() && !font.family.is_empty() && !font.family.starts_with('.')
        }));
    }

    #[test]
    fn finds_the_family_of_a_known_face() {
        let fonts = SystemFonts::installed();
        let Some(font) = fonts.faces().first() else {
            return;
        };
        assert_eq!(fonts.family_of(&font.face), Some(font.family.as_str()));
    }
}
