use crate::error::Error;
use cha2hare_core::layout::event::{Event, PlacedRun};
use image::{RgbaImage, imageops};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// why: 表情只按id取图，图源由调用方先落成文件，合成层不关心id是YouTube表情还是本地键名。
#[derive(Debug, Clone, Default)]
pub struct IconSet {
    icons: BTreeMap<String, Option<RgbaImage>>,
}

impl IconSet {
    /// why: 边长为0或图片缺失都只让这一项变空，缺表情不该让整段渲染失败。
    pub fn load(entries: &[(String, PathBuf)], side: u32) -> Self {
        let side = side.max(1);
        let mut icons = BTreeMap::new();
        for (id, path) in entries {
            if icons.contains_key(id) {
                continue;
            }
            icons.insert(id.clone(), load_icon(path, side));
        }
        Self { icons }
    }

    /// why: 事件里出现的id未必都有图，取不到就跳过该run，其余run照常画。
    pub fn get(&self, id: &str) -> Option<&RgbaImage> {
        self.icons.get(id).and_then(Option::as_ref)
    }

    pub fn len(&self) -> usize {
        self.icons.len()
    }

    pub fn is_empty(&self) -> bool {
        self.icons.is_empty()
    }

    /// why: 布局已经决定了哪些run是表情，图源目录只需补齐这些id，多余的图不必读进内存。
    pub fn wanted(events: &[Event]) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        for event in events {
            for run in &event.runs {
                let PlacedRun::Emoji { id, .. } = run else {
                    continue;
                };
                if !ids.contains(id) {
                    ids.push(id.clone());
                }
            }
        }
        ids
    }
}

fn load_icon(path: &Path, side: u32) -> Option<RgbaImage> {
    let image = image::open(path).ok()?.to_rgba8();
    Some(imageops::resize(
        &image,
        side,
        side,
        imageops::FilterType::Lanczos3,
    ))
}

/// why: 把id落成文件名时只保留安全字符，YouTube表情id带斜杠，直接当路径会逃出目录。
pub fn safe_file_name(id: &str, extension: &str) -> String {
    let mut name = String::with_capacity(id.len());
    for ch in id.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
            name.push(ch);
        } else {
            name.push('_');
        }
    }
    if name.is_empty() {
        name.push_str("emoji");
    }
    format!("{name}.{extension}")
}

pub fn missing_dir(path: &Path) -> Error {
    Error::io(
        path,
        std::io::Error::new(std::io::ErrorKind::NotFound, "表情目录不存在"),
    )
}

#[cfg(test)]
mod tests {
    use super::{IconSet, safe_file_name};
    use cha2hare_core::layout::event::{Event, PlacedRun};
    use image::{Rgba, RgbaImage};

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cha2hare-icons-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn event_with(runs: Vec<PlacedRun>) -> Event {
        Event {
            index: 0,
            start: 0.0,
            end: 1.0,
            lane: 0,
            y: 0.0,
            width: 100.0,
            runs,
        }
    }

    #[test]
    fn collects_wanted_ids_once_in_order() {
        let events = vec![
            event_with(vec![
                PlacedRun::Emoji {
                    id: "smile".into(),
                    x: 0.0,
                },
                PlacedRun::Text {
                    text: "hi".into(),
                    x: 10.0,
                    bold: false,
                    italics: false,
                },
            ]),
            event_with(vec![PlacedRun::Emoji {
                id: "smile".into(),
                x: 0.0,
            }]),
        ];
        assert_eq!(IconSet::wanted(&events), vec![String::from("smile")]);
    }

    #[test]
    fn loads_and_scales_existing_icon() {
        let dir = scratch("scale");
        let mut image = RgbaImage::new(8, 8);
        for (_, _, pixel) in image.enumerate_pixels_mut() {
            *pixel = Rgba([200, 100, 50, 255]);
        }
        let path = dir.join("ok.png");
        image.save(&path).unwrap();
        let icons = IconSet::load(&[(String::from("ok"), path)], 43);
        let icon = icons.get("ok").expect("图标应当已载入");
        assert_eq!(icon.width(), 43);
        assert_eq!(icon.height(), 43);
    }

    #[test]
    fn tolerates_missing_and_unknown_files() {
        let dir = scratch("missing");
        let icons = IconSet::load(
            &[
                (String::from("absent"), dir.join("absent.png")),
                (String::from("other"), dir.join("other.png")),
            ],
            42,
        );
        assert_eq!(icons.len(), 2);
        assert!(icons.get("absent").is_none());
        assert!(icons.get("unknown").is_none());
    }

    #[test]
    fn sanitizes_ids_into_plain_file_names() {
        assert_eq!(safe_file_name("smile", "png"), "smile.png");
        assert_eq!(
            safe_file_name("UCtUPMdTy/TGoXaq3eHdqys8IP5YL0sQk", "webp"),
            "UCtUPMdTy_TGoXaq3eHdqys8IP5YL0sQk.webp"
        );
        assert_eq!(safe_file_name("🫠", "png"), "_.png");
    }
}
