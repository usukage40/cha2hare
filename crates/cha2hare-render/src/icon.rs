use crate::error::{Error, Result};
use cha2hare_core::layout::event::{Event, PlacedRun};
use image::{ImageReader, RgbaImage, imageops};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// why: 表情只按id取图，图源由调用方先落成文件，合成层不关心id是YouTube表情还是本地键名。
#[derive(Debug, Clone, Default)]
pub struct IconSet {
    icons: BTreeMap<String, Option<RgbaImage>>,
}

impl IconSet {
    /// why: 只有文件在场却解不开才算失败，缺图由调用方决定是否容忍，读到坏图必须报错。
    pub fn load(entries: &[(String, PathBuf)], side: u32) -> Result<Self> {
        let side = side.max(1);
        let mut icons = BTreeMap::new();
        for (id, path) in entries {
            if icons.contains_key(id) {
                continue;
            }
            icons.insert(id.clone(), load_icon(path, side)?);
        }
        Ok(Self { icons })
    }

    /// why: 清单外的图源允许缺席，只把已有的装载进来，坏图仍旧报错。
    pub fn load_optional(entries: &[(String, PathBuf)], side: u32) -> Result<Self> {
        let side = side.max(1);
        let mut icons = BTreeMap::new();
        for (id, path) in entries {
            if icons.contains_key(id) || !path.is_file() {
                continue;
            }
            icons.insert(id.clone(), load_icon(path, side)?);
        }
        Ok(Self { icons })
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

// why: 缓存文件名统一是`.img`，扩展名不能用来判断格式，必须按内容嗅探再解码。
fn load_icon(path: &Path, side: u32) -> Result<Option<RgbaImage>> {
    let reader = ImageReader::open(path).map_err(|err| Error::io(path, err))?;
    let reader = reader
        .with_guessed_format()
        .map_err(|err| Error::io(path, err))?;
    let image = match reader.decode() {
        Ok(image) => image.to_rgba8(),
        Err(err) => return Err(Error::image(path, err)),
    };
    Ok(Some(imageops::resize(
        &image,
        side,
        side,
        imageops::FilterType::Lanczos3,
    )))
}

/// why: 只保留安全字符会把不同id压成同一个名字，尾部补哈希才能既可读又不互相覆盖。
pub fn safe_file_name(id: &str, extension: &str) -> String {
    let mut readable = String::with_capacity(id.len());
    for ch in id.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
            readable.push(ch);
        } else {
            readable.push('_');
        }
        if readable.len() >= READABLE_LIMIT {
            break;
        }
    }
    if readable.trim_matches('_').is_empty() {
        readable = String::from("emoji");
    }
    format!("{readable}-{:08x}.{extension}", hash(id))
}

// why: 文件名要能一眼认出是哪张表情，可读部分留够长度，唯一性交给尾部的哈希。
const READABLE_LIMIT: usize = 64;

// why: 标准库没有稳定哈希算法，FNV-1a足够给文件名去重，且不引入依赖。
fn hash(text: &str) -> u32 {
    let mut value: u32 = 0x811c_9dc5;
    for byte in text.as_bytes() {
        value ^= u32::from(*byte);
        value = value.wrapping_mul(0x0100_0193);
    }
    value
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
    use image::{ImageFormat, Rgba, RgbaImage};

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
        let icons = IconSet::load(&[(String::from("ok"), path)], 43).unwrap();
        let icon = icons.get("ok").expect("图标应当已载入");
        assert_eq!(icon.width(), 43);
        assert_eq!(icon.height(), 43);
    }

    #[test]
    fn decodes_a_cache_file_whose_extension_is_not_an_image_format() {
        let dir = scratch("sniff");
        let mut image = RgbaImage::new(8, 8);
        for (_, _, pixel) in image.enumerate_pixels_mut() {
            *pixel = Rgba([10, 20, 30, 255]);
        }
        let path = dir.join("cached.img");
        let mut bytes = Vec::new();
        image
            .write_to(&mut std::io::Cursor::new(&mut bytes), ImageFormat::Png)
            .unwrap();
        std::fs::write(&path, bytes).unwrap();
        let icons = IconSet::load(&[(String::from("cached"), path)], 16).unwrap();
        let icon = icons.get("cached").expect("扩展名不该决定能否解码");
        assert_eq!(icon.width(), 16);
    }

    #[test]
    fn optional_loading_skips_files_that_are_absent() {
        let dir = scratch("missing");
        let icons = IconSet::load_optional(
            &[
                (String::from("absent"), dir.join("absent.png")),
                (String::from("other"), dir.join("other.png")),
            ],
            42,
        )
        .unwrap();
        assert!(icons.is_empty());
        assert!(icons.get("unknown").is_none());
    }

    #[test]
    fn reports_a_file_that_exists_but_cannot_be_decoded() {
        let dir = scratch("corrupt");
        let path = dir.join("broken.png");
        std::fs::write(&path, b"not an image").unwrap();
        let err = IconSet::load(&[(String::from("broken"), path)], 42).unwrap_err();
        assert!(format!("{err}").contains("broken.png"), "{err}");
    }

    #[test]
    fn sanitizes_ids_into_plain_file_names() {
        let name = safe_file_name("smile", "png");
        assert!(name.starts_with("smile-"), "{name}");
        assert!(name.ends_with(".png"), "{name}");
        let slashed = safe_file_name("UCtUPMdTy/TGoXaq3eHdqys8IP5YL0sQk", "webp");
        assert!(
            slashed.contains("UCtUPMdTy_TGoXaq3eHdqys8IP5YL0sQk"),
            "{slashed}"
        );
        assert!(safe_file_name("🫠", "png").starts_with("emoji-"));
    }

    #[test]
    fn keeps_distinct_ids_in_distinct_files() {
        for (left, right) in [
            ("🫠", "😀"),
            ("a/b", "a_b"),
            ("✨", "💤"),
            ("x".repeat(200).as_str(), "y".repeat(200).as_str()),
        ] {
            assert_ne!(
                safe_file_name(left, "png"),
                safe_file_name(right, "png"),
                "{left} 与 {right} 不该撞名"
            );
        }
        assert_eq!(safe_file_name("same", "png"), safe_file_name("same", "png"));
    }

    #[test]
    fn keeps_file_names_short_enough_for_a_directory_entry() {
        let name = safe_file_name(&"a".repeat(300), "png");
        assert!(name.chars().count() < 100, "{name}");
    }
}
