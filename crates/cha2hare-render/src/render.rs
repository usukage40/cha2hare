use crate::error::Result;
use crate::frame::{Format, Frame};
use crate::icon::IconSet;
use crate::text::{Face, Glyph, GlyphCache};
use cha2hare_core::{Event, Metrics, PlacedRun};
use image::RgbaImage;
use image::imageops::overlay;
use std::collections::HashMap;

#[cfg(test)]
mod tests;

/// why: 一个事件的精灵只构建一次，逐帧只做定位与搬运，字形光栅化全部落在激活那一刻。
#[derive(Debug, Clone)]
pub struct Sprite {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub offset_x: i32,
}

/// why: 叠加层不写帧缓冲，只取精灵与原生像素坐标，绘制与定位因此共用同一份算法。
pub struct Placement<'a> {
    pub index: usize,
    pub sprite: &'a Sprite,
    pub left: f32,
    pub top: f32,
}

/// why: 合成器只拿自己需要的几样几何量，不依赖布局结构，帧尺寸由每次draw传入的Frame决定。
pub struct Renderer {
    speed_px_s: f32,
    lane_height_px: f32,
    face: Face,
    glyphs: GlyphCache,
    icons: IconSet,
    sprites: HashMap<usize, Sprite>,
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Renderer")
            .field("speed_px_s", &self.speed_px_s)
            .field("lane_height_px", &self.lane_height_px)
            .field("cached_glyphs", &self.glyphs.len())
            .field("cached_sprites", &self.sprites.len())
            .finish()
    }
}

impl Renderer {
    pub fn new(face: Face, icons: IconSet, metrics: &Metrics) -> Self {
        Self {
            speed_px_s: metrics.speed_px_s,
            lane_height_px: metrics.lane_height_px,
            face,
            glyphs: GlyphCache::default(),
            icons,
            sprites: HashMap::new(),
        }
    }

    /// why: 新激活的事件先按需补齐字形再建精灵，激活之后的帧不再触发任何光栅化。
    pub fn activate(&mut self, events: &[&Event]) {
        let Self {
            face,
            glyphs,
            icons,
            sprites,
            lane_height_px,
            ..
        } = self;
        glyphs.warm(face, events);
        for event in events {
            if sprites.contains_key(&event.index) {
                continue;
            }
            let sprite = build(event, face, glyphs, icons, *lane_height_px);
            sprites.insert(event.index, sprite);
        }
    }

    /// why: 队列随播放推进不断换人，离开的事件要连同精灵一起释放，否则长视频会一直涨内存。
    pub fn retain(&mut self, events: &[&Event]) {
        self.sprites
            .retain(|index, _| events.iter().any(|event| event.index == *index));
    }

    /// why: 位置只由时间与画面宽度推出，帧缓冲不再是定位的输入，叠加层可以只取精灵。
    pub fn place(&mut self, t: f64, video_width: u32, active: &[&Event]) -> Vec<Placement<'_>> {
        self.activate(active);
        let speed = self.speed_px_s;
        let mut placed = Vec::with_capacity(active.len());
        for event in active {
            let Some(sprite) = self.sprites.get(&event.index) else {
                continue;
            };
            placed.push(Placement {
                index: event.index,
                left: x_at(event, t, video_width, speed).round() + sprite.offset_x as f32,
                top: event.y.round(),
                sprite,
            });
        }
        placed
    }

    pub fn draw(&mut self, frame: &mut Frame, t: f64, active: &[&Event]) -> Result<()> {
        let (width, height) = (frame.width() as usize, frame.height() as usize);
        {
            let placed = self.place(t, frame.width(), active);
            for placement in &placed {
                let left = placement.left.round() as i64;
                let top = placement.top.round() as i64;
                match frame.format() {
                    Format::Rgb24 => {
                        blend(
                            frame.pixels_mut(),
                            width,
                            height,
                            placement.sprite,
                            left,
                            top,
                        );
                    }
                    Format::Rgba32 => {
                        over(
                            frame.pixels_mut(),
                            width,
                            height,
                            placement.sprite,
                            left,
                            top,
                        );
                    }
                }
            }
        }
        self.retain(active);
        Ok(())
    }

    pub fn cached_sprites(&self) -> usize {
        self.sprites.len()
    }

    pub fn cached_glyphs(&self) -> usize {
        self.glyphs.len()
    }
}

/// why: 弹幕从右边缘外进入，横坐标由速度与宽度推出，时间轴是外部唯一输入。
pub fn x_at(event: &Event, t: f64, video_width: u32, speed_px_s: f32) -> f32 {
    let travelled = f64::from(speed_px_s) * (t - event.start);
    f64::from(video_width) as f32 - travelled as f32
}

pub fn visible_at(event: &Event, t: f64) -> bool {
    event.start <= t && t < event.end
}

fn build(
    event: &Event,
    face: &Face,
    glyphs: &mut GlyphCache,
    icons: &IconSet,
    lane_height_px: f32,
) -> Sprite {
    let (left, right) = horizontal_bounds(event, face, glyphs, icons);
    let pad_left = (-left).ceil().max(0.0) as u32;
    let pad_right = (right - event.width).ceil().max(0.0) as u32 + 1;
    let width = pad_left + event.width.ceil().max(1.0) as u32 + pad_right;
    let height = lane_height_px.ceil().max(1.0) as u32;
    let mut image = RgbaImage::new(width, height);
    let center = height as f32 / 2.0;
    let baseline = center + face.center_offset();
    let origin = pad_left as f32;

    for run in &event.runs {
        match run {
            PlacedRun::Text { text, x, .. } => {
                let start = *x + origin;
                let mut pen = 0.0;
                let mut prev: Option<char> = None;
                for ch in text.chars() {
                    if let Some(left_ch) = prev {
                        pen += face.kern(left_ch, ch);
                    }
                    let glyph = glyphs.get(face, ch);
                    draw_glyph(&mut image, glyph, start + pen, baseline);
                    pen += face.advance(ch);
                    prev = Some(ch);
                }
            }
            PlacedRun::Emoji { id, x } => {
                let Some(icon) = icons.get(id) else {
                    continue;
                };
                let left = *x + origin;
                let top = (height as f32 - icon.height() as f32) / 2.0;
                overlay(&mut image, icon, left.round() as i64, top.round() as i64);
            }
        }
    }

    Sprite {
        width,
        height,
        pixels: image.into_raw(),
        offset_x: -(pad_left as i32),
    }
}

// why: 字形会向左越出推进宽度，边距按实际笔画的横向范围取，固定值在大字号下会裁掉笔画。
fn horizontal_bounds(
    event: &Event,
    face: &Face,
    glyphs: &mut GlyphCache,
    icons: &IconSet,
) -> (f32, f32) {
    let mut left = 0.0f32;
    let mut right = event.width;
    for run in &event.runs {
        match run {
            PlacedRun::Text { text, x, .. } => {
                let mut pen = 0.0;
                let mut prev: Option<char> = None;
                for ch in text.chars() {
                    if let Some(left_ch) = prev {
                        pen += face.kern(left_ch, ch);
                    }
                    let glyph = glyphs.get(face, ch);
                    let start = x + pen + glyph.left as f32;
                    left = left.min(start);
                    right = right.max(start + glyph.width as f32);
                    pen += face.advance(ch);
                    prev = Some(ch);
                }
            }
            PlacedRun::Emoji { id, x } => {
                if let Some(icon) = icons.get(id) {
                    left = left.min(*x);
                    right = right.max(x + icon.width() as f32);
                }
            }
        }
    }
    (left, right)
}

fn draw_glyph(image: &mut RgbaImage, glyph: &Glyph, pen: f32, baseline: f32) {
    let origin_x = (pen.round() as i32 + glyph.left) as i64;
    let origin_y = (baseline.round() as i32 - glyph.top) as i64;
    let width = glyph.width as i64;
    let height = glyph.height as i64;
    let (image_w, image_h) = (image.width() as i64, image.height() as i64);

    for y in 0..height {
        let py = origin_y + y;
        if py < 0 || py >= image_h {
            continue;
        }
        for x in 0..width {
            let px = origin_x + x;
            if px < 0 || px >= image_w {
                continue;
            }
            let index = (y * width + x) as usize;
            let stroke = glyph.stroke.get(index).copied().unwrap_or(0);
            let fill = glyph.fill.get(index).copied().unwrap_or(0);
            if stroke == 0 && fill == 0 {
                continue;
            }
            let pixel = image.get_pixel_mut(px as u32, py as u32);
            over_pixel(pixel, [0, 0, 0], stroke);
            over_pixel(pixel, [255, 255, 255], fill);
        }
    }
}

fn over_pixel(pixel: &mut image::Rgba<u8>, color: [u8; 3], coverage: u8) {
    if coverage == 0 {
        return;
    }
    let src_alpha = f32::from(coverage) / 255.0;
    let dst_alpha = f32::from(pixel.0[3]) / 255.0;
    let out_alpha = src_alpha + dst_alpha * (1.0 - src_alpha);
    if out_alpha <= 0.0 {
        return;
    }
    for channel in 0..3 {
        let under = f32::from(pixel.0[channel]) * dst_alpha;
        let mixed = f32::from(color[channel]) * src_alpha + under * (1.0 - src_alpha);
        pixel.0[channel] = (mixed / out_alpha).round().clamp(0.0, 255.0) as u8;
    }
    pixel.0[3] = (out_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
}

/// why: 有原视频时帧是rgb24，精灵是rgba，混合按α逐通道算，越界部分裁掉而不是报错。
pub fn blend(frame: &mut [u8], width: usize, height: usize, sprite: &Sprite, left: i64, top: i64) {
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

/// why: 无视频时帧是rgba，透明底上的叠加要连alpha一起合成，否则叠到原视频上会露出黑边。
pub fn over(frame: &mut [u8], width: usize, height: usize, sprite: &Sprite, left: i64, top: i64) {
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
            let src_alpha = u32::from(sprite.pixels[src + 3]);
            if src_alpha == 0 {
                continue;
            }
            let dst = (y as usize * width + x as usize) * 4;
            let dst_alpha = u32::from(frame[dst + 3]);
            let inverse = 255 - src_alpha;
            let out_alpha = src_alpha + dst_alpha * inverse / 255;
            if out_alpha == 0 {
                continue;
            }
            for channel in 0..3 {
                let over = u32::from(sprite.pixels[src + channel]) * src_alpha;
                let under = u32::from(frame[dst + channel]) * dst_alpha * inverse / 255;
                frame[dst + channel] = ((over + under) / out_alpha).min(255) as u8;
            }
            frame[dst + 3] = out_alpha.min(255) as u8;
        }
    }
}
