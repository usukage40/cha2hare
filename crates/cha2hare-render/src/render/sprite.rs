use crate::render::IconSet;
use cha2hare_core::config::Metrics;
use cha2hare_core::layout::event::{Event, PlacedRun};
use cha2hare_core::text::{Font, GlyphCache};
use image::RgbaImage;
use image::imageops::overlay;

#[derive(Debug, Clone)]
pub struct Sprite {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub offset_x: i32,
}

// why: 字形会向左越出推进宽度，边距按实际笔画的横向范围取，固定值在大字号下会裁掉笔画。
fn horizontal_bounds(
    event: &Event,
    font: &Font,
    glyphs: &mut GlyphCache,
    icons: &IconSet,
) -> (f32, f32) {
    let mut left = 0.0f32;
    let mut right = event.width;
    for run in &event.runs {
        match run {
            PlacedRun::Text { text, x } => {
                font.for_each_position(text, |ch, pen| {
                    let glyph = glyphs.get(font, ch);
                    let start = x + pen + glyph.left as f32;
                    left = left.min(start);
                    right = right.max(start + glyph.width as f32);
                });
            }
            PlacedRun::Icon { file, x } => {
                if let Some(icon) = icons.get(file) {
                    left = left.min(*x);
                    right = right.max(x + icon.width() as f32);
                }
            }
        }
    }
    (left, right)
}

pub fn build(
    event: &Event,
    font: &Font,
    glyphs: &mut GlyphCache,
    icons: &IconSet,
    metrics: &Metrics,
) -> Sprite {
    let (left, right) = horizontal_bounds(event, font, glyphs, icons);
    let pad_left = (-left).ceil().max(0.0) as u32;
    let pad_right = (right - event.width).ceil().max(0.0) as u32 + 1;
    let width = pad_left + event.width.ceil().max(1.0) as u32 + pad_right;
    let height = metrics.lane_height_px.ceil().max(1.0) as u32;
    let mut image = RgbaImage::new(width, height);
    let center = height as f32 / 2.0;
    let baseline = center + font.center_offset();
    let origin = pad_left as f32;

    for run in &event.runs {
        match run {
            PlacedRun::Text { text, x } => {
                let start = *x + origin;
                font.for_each_position(text, |ch, pen| {
                    let glyph = glyphs.get(font, ch);
                    draw_glyph(&mut image, glyph, start + pen, baseline);
                });
            }
            PlacedRun::Icon { file, x } => {
                let Some(icon) = icons.get(file) else {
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

fn draw_glyph(image: &mut RgbaImage, glyph: &cha2hare_core::text::Glyph, pen: f32, baseline: f32) {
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
            over(pixel, [0, 0, 0], stroke);
            over(pixel, [255, 255, 255], fill);
        }
    }
}

fn over(pixel: &mut image::Rgba<u8>, color: [u8; 3], coverage: u8) {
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
