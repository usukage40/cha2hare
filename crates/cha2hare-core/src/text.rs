//! why: 测量与绘制共用同一份推进宽度，避免量出的宽度和实际绘制不一致。
use crate::error::{Error, Result};
use fontdue::Font as Face;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub trait TextMeasurer {
    fn width(&self, text: &str) -> f32;
}

#[derive(Debug, Clone)]
pub struct Glyph {
    pub width: u32,
    pub height: u32,
    pub left: i32,
    pub top: i32,
    pub fill: Vec<u8>,
    pub stroke: Vec<u8>,
}

#[derive(Debug, Default)]
pub struct GlyphCache {
    glyphs: HashMap<char, Glyph>,
}

impl GlyphCache {
    pub fn get(&mut self, font: &Font, ch: char) -> &Glyph {
        self.glyphs.entry(ch).or_insert_with(|| font.rasterize(ch))
    }

    pub fn len(&self) -> usize {
        self.glyphs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.glyphs.is_empty()
    }
}

#[derive(Debug)]
pub struct Font {
    face: Face,
    px: f32,
    stroke: f32,
    ascent: f32,
    descent: f32,
}

impl Font {
    pub fn load(path: &Path, px: f32, stroke: f32) -> Result<Self> {
        let bytes = fs::read(path).map_err(|err| Error::io(path, err))?;
        let settings = fontdue::FontSettings {
            scale: px.max(1.0),
            ..fontdue::FontSettings::default()
        };
        let face = Face::from_bytes(bytes, settings).map_err(|reason| Error::Font {
            path: path.to_path_buf(),
            reason: reason.to_owned(),
        })?;
        let line = face
            .horizontal_line_metrics(px)
            .ok_or_else(|| Error::Font {
                path: path.to_path_buf(),
                reason: String::from("缺少水平行度量"),
            })?;
        Ok(Self {
            face,
            px,
            stroke: stroke.max(0.0),
            ascent: line.ascent,
            descent: line.descent,
        })
    }

    pub fn ascent(&self) -> f32 {
        self.ascent
    }

    pub fn descent(&self) -> f32 {
        self.descent
    }

    pub fn center_offset(&self) -> f32 {
        (self.ascent + self.descent) / 2.0
    }

    pub fn kern(&self, left: char, right: char) -> f32 {
        self.face
            .horizontal_kern(left, right, self.px)
            .unwrap_or(0.0)
    }

    pub fn advance(&self, ch: char) -> f32 {
        self.face.metrics(ch, self.px).advance_width
    }

    pub fn for_each_position(&self, text: &str, mut visit: impl FnMut(char, f32)) {
        let mut pen = 0.0;
        let mut prev: Option<char> = None;
        for ch in text.chars() {
            if let Some(left) = prev {
                pen += self.kern(left, ch);
            }
            visit(ch, pen);
            pen += self.advance(ch);
            prev = Some(ch);
        }
    }

    fn rasterize(&self, ch: char) -> Glyph {
        let (metrics, bitmap) = self.face.rasterize(ch, self.px);
        let pad = self.stroke.ceil().max(0.0) as u32 + 1;
        let width = metrics.width as u32 + pad * 2;
        let height = metrics.height as u32 + pad * 2;
        let mut fill = vec![0u8; (width * height) as usize];
        for (row, line) in bitmap.chunks(metrics.width.max(1)).enumerate() {
            let dest = (row as u32 + pad) as usize * width as usize + pad as usize;
            fill[dest..dest + line.len()].copy_from_slice(line);
        }
        let stroke = dilate(&fill, width, height, self.stroke);
        Glyph {
            width,
            height,
            left: metrics.xmin - pad as i32,
            top: metrics.ymin + metrics.height as i32 + pad as i32,
            fill,
            stroke,
        }
    }
}

impl TextMeasurer for Font {
    fn width(&self, text: &str) -> f32 {
        let mut end = 0.0;
        self.for_each_position(text, |ch, pen| end = pen + self.advance(ch));
        end
    }
}

const FAR: f32 = 1.0e20;

fn dilate(fill: &[u8], width: u32, height: u32, radius: f32) -> Vec<u8> {
    if radius <= 0.0 {
        return Vec::new();
    }
    let (w, h) = (width as usize, height as usize);
    let mut grid: Vec<f32> = fill
        .iter()
        .map(|&alpha| if alpha >= 128 { 0.0 } else { FAR })
        .collect();
    distance_transform(&mut grid, w, h);
    grid.iter()
        .map(|&dist| {
            let cov = (radius + 0.5 - dist.sqrt()).clamp(0.0, 1.0);
            (cov * 255.0).round() as u8
        })
        .collect()
}

fn distance_transform(grid: &mut [f32], width: usize, height: usize) {
    let mut line = vec![0.0f32; width.max(height)];
    for col in 0..width {
        for (row, slot) in line.iter_mut().take(height).enumerate() {
            *slot = grid[row * width + col];
        }
        distance_transform_1d(&mut line[..height]);
        for (row, &value) in line.iter().take(height).enumerate() {
            grid[row * width + col] = value;
        }
    }
    for row in 0..height {
        line[..width].copy_from_slice(&grid[row * width..row * width + width]);
        distance_transform_1d(&mut line[..width]);
        grid[row * width..row * width + width].copy_from_slice(&line[..width]);
    }
}

fn distance_transform_1d(f: &mut [f32]) {
    let n = f.len();
    if n == 0 {
        return;
    }
    for value in f.iter_mut() {
        if !value.is_finite() {
            *value = FAR;
        }
    }
    let mut d = vec![0.0f32; n];
    let mut v = vec![0usize; n];
    let mut z = vec![0.0f32; n + 1];
    let mut k = 0usize;
    v[0] = 0;
    z[0] = f32::NEG_INFINITY;
    z[1] = f32::INFINITY;
    for q in 1..n {
        let mut s = intersect(f[q], q, f[v[k]], v[k]);
        while s <= z[k] {
            k -= 1;
            s = intersect(f[q], q, f[v[k]], v[k]);
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f32::INFINITY;
    }
    k = 0;
    for (q, slot) in d.iter_mut().enumerate() {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let dx = q as f32 - v[k] as f32;
        *slot = dx * dx + f[v[k]];
    }
    f.copy_from_slice(&d);
}

fn intersect(fq: f32, q: usize, fv: f32, v: usize) -> f32 {
    let (qf, vf) = (q as f32, v as f32);
    (fq + qf * qf - fv - vf * vf) / (2.0 * qf - 2.0 * vf)
}

#[cfg(test)]
mod tests {
    use super::{GlyphCache, TextMeasurer, distance_transform_1d};

    #[test]
    fn one_dimensional_transform_finds_nearest_zero() {
        let mut values = vec![f32::INFINITY, f32::INFINITY, 0.0, f32::INFINITY];
        distance_transform_1d(&mut values);
        assert_eq!(values, vec![4.0, 1.0, 0.0, 1.0]);
    }

    #[test]
    fn one_dimensional_transform_keeps_zero_run() {
        let mut values = vec![f32::INFINITY, 0.0, 0.0, f32::INFINITY];
        distance_transform_1d(&mut values);
        assert_eq!(values, vec![1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn one_dimensional_transform_handles_empty_slice() {
        let mut values: Vec<f32> = Vec::new();
        distance_transform_1d(&mut values);
        assert!(values.is_empty());
    }

    #[test]
    fn measures_ascii_by_advance_sum() {
        let font = crate::test_support::font();
        let sum = font.advance('a') + font.advance('b') + font.advance('c');
        assert!((font.width("abc") - sum).abs() < 0.01);
        assert!(font.width("hello world") > 0.0);
    }

    #[test]
    fn wider_text_measures_more() {
        let font = crate::test_support::font();
        assert!(font.width("abcd") > font.width("ab"));
    }

    #[test]
    fn rasterizes_stroke_around_glyph() {
        let font = crate::test_support::font();
        let mut cache = GlyphCache::default();
        let (width, height, stroke_pixels, fill_pixels) = {
            let glyph = cache.get(&font, 'H');
            (
                glyph.width,
                glyph.height,
                glyph.stroke.iter().filter(|&&alpha| alpha > 0).count(),
                glyph.fill.iter().filter(|&&alpha| alpha > 0).count(),
            )
        };
        assert_eq!(cache.len(), 1);
        assert!(width > 0 && height > 0);
        assert!(stroke_pixels > fill_pixels);
    }

    #[test]
    fn caches_repeated_glyphs() {
        let font = crate::test_support::font();
        let mut cache = GlyphCache::default();
        cache.get(&font, 'A');
        cache.get(&font, 'A');
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn reports_center_offset_within_font_height() {
        let font = crate::test_support::font();
        assert!(font.ascent() > 0.0);
        assert!(font.descent() < 0.0);
        assert!(font.center_offset() < font.ascent());
    }

    #[test]
    fn rejects_missing_font_file() {
        let err = crate::text::Font::load(std::path::Path::new("/nonexistent.ttf"), 48.0, 4.0)
            .unwrap_err();
        assert!(format!("{err}").contains("nonexistent"));
    }

    #[test]
    fn rejects_unparsable_font_bytes() {
        let dir = std::env::temp_dir().join(format!("cha2hare-font-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bad.ttf");
        std::fs::write(&path, b"not a font").unwrap();
        let err = crate::text::Font::load(&path, 48.0, 4.0).unwrap_err();
        assert!(format!("{err}").contains("无法解析"));
    }
}
