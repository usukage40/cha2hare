pub mod sprite;
pub mod still;
pub mod video;

#[cfg(test)]
mod tests;

use crate::error::{Error, Result};
use cha2hare_core::config::Metrics;
use cha2hare_core::layout::event::Event;
use cha2hare_core::text::{Font, GlyphCache};
use image::{RgbaImage, imageops};
use sprite::Sprite;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

#[derive(Debug, Default)]
pub struct IconSet {
    icons: BTreeMap<String, Option<RgbaImage>>,
}

impl IconSet {
    pub fn load(events: &[Event], dir: &Path, size: f32) -> Self {
        let side = size.round().max(1.0) as u32;
        let mut icons = BTreeMap::new();
        for event in events {
            for run in &event.runs {
                let cha2hare_core::layout::event::PlacedRun::Icon { file, .. } = run else {
                    continue;
                };
                if icons.contains_key(file) {
                    continue;
                }
                icons.insert(file.clone(), load_icon(&dir.join(file), side));
            }
        }
        Self { icons }
    }

    pub fn get(&self, file: &str) -> Option<&RgbaImage> {
        self.icons.get(file).and_then(Option::as_ref)
    }

    pub fn len(&self) -> usize {
        self.icons.len()
    }

    pub fn is_empty(&self) -> bool {
        self.icons.is_empty()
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

pub struct Renderer {
    metrics: Metrics,
    font: Font,
    glyphs: GlyphCache,
    icons: IconSet,
    sprites: HashMap<usize, Sprite>,
}

impl Renderer {
    pub fn new(metrics: Metrics, font: Font, icons: IconSet) -> Self {
        Self {
            metrics,
            font,
            glyphs: GlyphCache::default(),
            icons,
            sprites: HashMap::new(),
        }
    }

    pub fn composite(&mut self, frame: &mut [u8], t: f64, active: &[&Event]) -> Result<()> {
        let expected = self.metrics.width as usize * self.metrics.height as usize * 3;
        if frame.len() != expected {
            return Err(Error::FrameBuffer {
                expected,
                actual: frame.len(),
            });
        }
        let width = self.metrics.width as usize;
        let height = self.metrics.height as usize;

        for event in active {
            if !self.sprites.contains_key(&event.index) {
                let sprite = sprite::build(
                    event,
                    &self.font,
                    &mut self.glyphs,
                    &self.icons,
                    &self.metrics,
                );
                self.sprites.insert(event.index, sprite);
            }
            let Some(sprite) = self.sprites.get(&event.index) else {
                continue;
            };
            let left = event
                .x_at(t, self.metrics.width, self.metrics.speed_px_s)
                .round() as i64
                + i64::from(sprite.offset_x);
            let top = event.y.round() as i64;
            blend(frame, width, height, sprite, left, top);
        }

        self.sprites
            .retain(|index, _| active.iter().any(|event| event.index == *index));
        Ok(())
    }

    pub fn cached_sprites(&self) -> usize {
        self.sprites.len()
    }
}

pub(crate) fn blend(
    frame: &mut [u8],
    width: usize,
    height: usize,
    sprite: &Sprite,
    left: i64,
    top: i64,
) {
    let sw = sprite.width as i64;
    let sh = sprite.height as i64;
    let x0 = left.max(0);
    let y0 = top.max(0);
    let x1 = (left + sw).min(width as i64);
    let y1 = (top + sh).min(height as i64);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    for y in y0..y1 {
        for x in x0..x1 {
            let src = ((y - top) * sw + (x - left)) as usize * 4;
            let alpha = u32::from(sprite.pixels[src + 3]);
            if alpha == 0 {
                continue;
            }
            let dst = (y as usize * width + x as usize) * 3;
            for channel in 0..3 {
                let under = u32::from(frame[dst + channel]);
                let over = u32::from(sprite.pixels[src + channel]);
                frame[dst + channel] = ((over * alpha + under * (255 - alpha)) / 255) as u8;
            }
        }
    }
}
