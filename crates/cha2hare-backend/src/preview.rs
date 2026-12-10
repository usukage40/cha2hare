//! why: 预览与导出共用同一份布局与图标准备，区别只在缺图时的取舍：导出必须凑齐，预览只用已有缓存。

use crate::cache::{Cache, Fetcher};
use crate::config::Config;
use crate::error::{Error, Result};
use crate::fonts::FontFace;
use crate::geometry::Geometry;
use crate::source::Loaded;
use crate::source::catalog::Catalog;
use cha2hare_core::ChatPack;
use cha2hare_core::LayoutReport;
use cha2hare_core::layout::build;
use cha2hare_core::text::Font;
use cha2hare_render::Renderer;
use cha2hare_render::icon::IconSet;
use cha2hare_render::text::Face;
use std::path::{Path, PathBuf};

/// why: 聊天记录之外的来源只有聊天文件本身、字体、表情与比例，视频不参与布局。
pub struct Sources<'a> {
    pub chats: &'a Path,
    pub font: &'a FontFace,
    pub emoji: Option<&'a Path>,
    pub config: &'a Config,
}

/// why: 缺图对成片是错误，对预览只是少一个表情，用枚举把两种取舍写进类型。
#[derive(Clone, Copy)]
pub enum Policy<'a> {
    Required {
        cache: &'a Cache,
        fetch: &'a dyn Fetcher,
    },
    Cached(Option<&'a Cache>),
}

/// why: 布局、字体与图标一次凑齐，播放器按原生像素逐帧取精灵，不再回头读文件。
pub struct Preview {
    pub geometry: Geometry,
    pub report: LayoutReport,
    pub face: Face,
    pub icons: IconSet,
}

impl Preview {
    pub fn renderer(&self) -> Renderer {
        Renderer::new(
            self.face.clone(),
            self.icons.clone(),
            &self.geometry.metrics,
        )
    }

    /// why: 播放器要自己持有布局与渲染器，两者随预览一起交出，不在中间层复制。
    pub fn into_parts(self) -> (Geometry, LayoutReport, Face, IconSet) {
        (self.geometry, self.report, self.face, self.icons)
    }
}

pub fn prepare(
    loaded: &Loaded,
    sources: &Sources<'_>,
    geometry: &Geometry,
    policy: Policy<'_>,
) -> Result<Preview> {
    let report = layout(&loaded.pack, sources.font, geometry)?;
    let icons = icons(loaded, sources, &report, geometry.metrics.icon_px, policy)?;
    let face = Face::load(
        &sources.font.path,
        sources.font.index,
        geometry.font_px,
        geometry.stroke_px,
    )?;
    Ok(Preview {
        geometry: *geometry,
        report,
        face,
        icons,
    })
}

fn layout(pack: &ChatPack, font: &FontFace, geometry: &Geometry) -> Result<LayoutReport> {
    let bytes = std::fs::read(&font.path).map_err(|err| Error::io(&font.path, err))?;
    let core_font = Font::from_bytes(&bytes, font.index, geometry.font_px)?;
    Ok(build(&pack.messages, &geometry.metrics, &core_font))
}

// why: 清单登记过的id先查本地，直播回放带来的id再按策略取图，取不到时由策略决定失败还是跳过。
fn icons(
    loaded: &Loaded,
    sources: &Sources<'_>,
    report: &LayoutReport,
    side: f32,
    policy: Policy<'_>,
) -> Result<IconSet> {
    let catalog = match emoji_manifest(sources).as_deref() {
        Some(manifest) => Some(Catalog::load(manifest)?),
        None => None,
    };
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    for id in IconSet::wanted(&report.events) {
        if let Some(path) = catalog.as_ref().and_then(|catalog| catalog.resolve(&id)) {
            entries.push((id, path));
            continue;
        }
        let Some(url) = loaded.icons.get(&id) else {
            continue;
        };
        let path = match &policy {
            Policy::Required { cache, fetch } => cache.require(&id, url, *fetch)?,
            Policy::Cached(Some(cache)) => match cache.get(&id) {
                Some(path) => path,
                None => continue,
            },
            Policy::Cached(None) => continue,
        };
        entries.push((id, path));
    }
    Ok(IconSet::load(&entries, side.round().max(1.0) as u32)?)
}

// why: 抓取阶段把清单与图标落在danmaku.jsonl同目录，缺省直接取它，用户不必每次再指一遍。
fn emoji_manifest(sources: &Sources<'_>) -> Option<PathBuf> {
    if let Some(emoji) = sources.emoji {
        return Some(emoji.to_path_buf());
    }
    let sibling = sources
        .chats
        .parent()
        .unwrap_or(Path::new("."))
        .join("emoji.json");
    sibling.is_file().then_some(sibling)
}

#[cfg(test)]
mod tests {
    use super::{Policy, Sources, prepare};
    use crate::cache::{Cache, Fetcher};
    use crate::config::Config;
    use crate::error::{Error, Result};
    use crate::fonts::FontFace;
    use crate::geometry::Geometry;
    use crate::source;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("tests/fixtures")
            .join(name)
    }

    fn geometry() -> Geometry {
        Geometry::preview(&Config::default(), 1920, 1080).expect("1080p应当是合法几何")
    }

    struct Offline;

    impl Fetcher for Offline {
        fn fetch(&self, url: &str) -> Result<Vec<u8>> {
            Err(Error::Emoji {
                id: url.to_owned(),
                detail: String::from("离线"),
            })
        }
    }

    #[test]
    fn prepares_layout_font_and_icons_from_local_chats() {
        let chats = fixture("danmaku_real.jsonl");
        let loaded = source::load(&chats).expect("本地样本应当可解析");
        let config = Config::default();
        let font = FontFace::new(fixture("ZCOOLXiaoWei.ttf"));
        let sources = Sources {
            chats: &chats,
            font: &font,
            emoji: Some(&fixture("emoji.json")),
            config: &config,
        };
        let preview =
            prepare(&loaded, &sources, &geometry(), Policy::Cached(None)).expect("预览应当成型");
        assert!(!preview.report.events.is_empty());
        assert_eq!(preview.geometry.width, 1920);
        assert_eq!(preview.geometry.fps, 0.0);
    }

    #[test]
    fn refuses_a_face_index_the_font_file_does_not_have() {
        let chats = fixture("danmaku_real.jsonl");
        let loaded = source::load(&chats).expect("本地样本应当可解析");
        let config = Config::default();
        let font = FontFace::with_index(fixture("ZCOOLXiaoWei.ttf"), 1);
        let sources = Sources {
            chats: &chats,
            font: &font,
            emoji: None,
            config: &config,
        };
        assert!(
            prepare(&loaded, &sources, &geometry(), Policy::Cached(None)).is_err(),
            "单face文件没有第二个face"
        );
    }

    #[test]
    fn cached_policy_skips_icons_that_are_not_cached_while_required_fails() {
        let chats = fixture("live_chat.jsonl");
        let loaded = source::load(&chats).expect("回放样本应当可解析");
        assert!(!loaded.icons.is_empty());
        let config = Config::default();
        let font = FontFace::new(fixture("ZCOOLXiaoWei.ttf"));
        let sources = Sources {
            chats: &chats,
            font: &font,
            emoji: None,
            config: &config,
        };
        let preview = prepare(&loaded, &sources, &geometry(), Policy::Cached(None))
            .expect("预览缺图应当跳过");
        assert!(!preview.report.events.is_empty());

        let cache = Cache::new(std::env::temp_dir().join("cha2hare-preview-test"));
        let required = prepare(
            &loaded,
            &sources,
            &geometry(),
            Policy::Required {
                cache: &cache,
                fetch: &Offline,
            },
        );
        assert!(required.is_err(), "导出缺图必须失败");
    }
}
