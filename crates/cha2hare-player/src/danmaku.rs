//! why: 弹幕层只按引擎时钟挑活动事件，精灵与纹理各建一次，逐帧只算位置与贴图。

use cha2hare_backend::Preview;
use cha2hare_core::Event;
use cha2hare_render::Renderer;
use cha2hare_render::render::Sprite;
use gpui::RenderImage;
use std::collections::HashMap;
use std::sync::Arc;

// why: 元素拿到的是原生素材，视频矩形与屏幕缩放由真正绘制的地方换算。
pub(crate) struct Layer {
    pub image: Arc<RenderImage>,
    pub left: f32,
    pub top: f32,
    pub width: u32,
    pub height: u32,
}

// why: 事件按时钟推进而不是按帧推进，seek回到过去时整段重挑，暂停时自然停在同一批事件上。
pub(crate) struct Danmaku {
    width: u32,
    events: Vec<Event>,
    renderer: Renderer,
    cursor: usize,
    clock: f64,
    active: Vec<usize>,
    images: HashMap<usize, Arc<RenderImage>>,
    retired: Vec<Arc<RenderImage>>,
}

impl Danmaku {
    pub(crate) fn new(preview: Preview) -> Self {
        let (geometry, report, face, icons) = preview.into_parts();
        let renderer = Renderer::new(face, icons, &geometry.metrics);
        Self {
            width: geometry.width,
            events: report.events,
            renderer,
            cursor: 0,
            clock: 0.0,
            active: Vec::new(),
            images: HashMap::new(),
            retired: Vec::new(),
        }
    }

    pub(crate) fn width(&self) -> u32 {
        self.width
    }

    pub(crate) fn layers(&mut self, t: f64) -> Vec<Layer> {
        self.advance(t);
        let active: Vec<&Event> = self
            .active
            .iter()
            .map(|&index| &self.events[index])
            .collect();
        let placed = self.renderer.place(t, self.width, &active);
        let live = &self.active;
        self.images.retain(|index, image| {
            if live.contains(index) {
                return true;
            }
            self.retired.push(image.clone());
            false
        });
        let mut layers = Vec::with_capacity(placed.len());
        for placement in &placed {
            let image = match self.images.get(&placement.index) {
                Some(image) => image.clone(),
                None => {
                    let Some(image) = image_of(placement.sprite) else {
                        continue;
                    };
                    self.images.insert(placement.index, image.clone());
                    image
                }
            };
            layers.push(Layer {
                image,
                left: placement.left,
                top: placement.top,
                width: placement.sprite.width,
                height: placement.sprite.height,
            });
        }
        layers
    }

    pub(crate) fn take_retired(&mut self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.retired)
    }

    fn advance(&mut self, t: f64) {
        if t < self.clock {
            self.cursor = 0;
            self.active.clear();
        }
        while self.cursor < self.events.len() && self.events[self.cursor].start <= t {
            self.active.push(self.cursor);
            self.cursor += 1;
        }
        self.active.retain(|&index| self.events[index].end > t);
        self.clock = t;
    }
}

fn image_of(sprite: &Sprite) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(sprite.width, sprite.height, sprite.pixels.clone())?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

#[cfg(test)]
mod tests {
    use super::Danmaku;
    use cha2hare_backend::preview::{self, Policy, Sources};
    use cha2hare_backend::{Config, FontFace, Geometry, source};
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("tests/fixtures")
            .join(name)
    }

    fn danmaku() -> Danmaku {
        let chats = fixture("danmaku_real.jsonl");
        let font = FontFace::new(fixture("ZCOOLXiaoWei.ttf"));
        let loaded = source::load(&chats).expect("样本应当可解析");
        let config = Config::default();
        let sources = Sources {
            chats: &chats,
            font: &font,
            emoji: None,
            config: &config,
        };
        let geometry = Geometry::preview(&config, 1920, 1080).expect("1080p应当是合法几何");
        let preview = preview::prepare(&loaded, &sources, &geometry, Policy::Cached(None))
            .expect("预览应当成型");
        Danmaku::new(preview)
    }

    #[test]
    fn layers_follow_the_clock_and_rewind_on_seek() {
        let mut danmaku = danmaku();
        let early = danmaku.layers(1.0).len();
        assert!(early > 0);
        assert!(!danmaku.layers(170.0).is_empty());
        assert_eq!(
            danmaku.layers(1.0).len(),
            early,
            "回到过去应当重新挑出同一批事件"
        );
    }

    #[test]
    fn leaving_events_releases_their_textures() {
        let mut danmaku = danmaku();
        assert!(!danmaku.layers(1.0).is_empty());
        let _ = danmaku.take_retired();
        assert!(danmaku.layers(10_000.0).is_empty());
        assert!(!danmaku.take_retired().is_empty());
        assert!(danmaku.take_retired().is_empty(), "取走之后不应再交一次");
    }

    #[test]
    fn repainting_the_same_instant_keeps_every_texture() {
        let mut danmaku = danmaku();
        assert!(!danmaku.layers(1.0).is_empty());
        let _ = danmaku.take_retired();
        assert!(!danmaku.layers(1.0).is_empty());
        assert!(danmaku.take_retired().is_empty());
    }
}
