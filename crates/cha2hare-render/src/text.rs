//! why: 字体加载只解析表结构，位图等某个事件被激活时才逐字光栅化，启动时不为整份字体付代价。
use crate::error::{Error, Result};
use cha2hare_core::layout::event::Event;
use cha2hare_core::layout::event::PlacedRun;
use fontdue::Font as Face10;
use std::collections::{HashMap, HashSet};

/// why: 位图同时存描边与填充两层，绘制时先压描边再压填充，白字黑边只需按序叠加。
#[derive(Debug, Clone)]
pub struct Glyph {
    pub width: u32,
    pub height: u32,
    pub left: i32,
    pub top: i32,
    pub fill: Vec<u8>,
    pub stroke: Vec<u8>,
}

/// why: 同一字符在整段视频里会被反复绘制，光栅化结果按字符缓存，逐帧只做位图搬运。
#[derive(Debug, Default)]
pub struct GlyphCache {
    glyphs: HashMap<char, Glyph>,
}

impl GlyphCache {
    /// why: 缓存的键只有字符，字号在Face构造时就固定，同一缓存不跨字号复用。
    pub fn get(&mut self, face: &Face, ch: char) -> &Glyph {
        self.glyphs.entry(ch).or_insert_with(|| face.rasterize(ch))
    }

    pub fn contains(&self, ch: char) -> bool {
        self.glyphs.contains_key(&ch)
    }

    pub fn len(&self) -> usize {
        self.glyphs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.glyphs.is_empty()
    }

    /// why: 事件被激活时一次补齐它用到的字，逐帧期间缓存不再增长，合成循环里没有光栅化开销。
    pub fn warm(&mut self, face: &Face, events: &[&Event]) -> usize {
        let mut wanted: HashSet<char> = HashSet::new();
        for event in events {
            for run in &event.runs {
                let PlacedRun::Text { text, .. } = run else {
                    continue;
                };
                wanted.extend(text.chars());
            }
        }
        let mut added = 0;
        for ch in wanted {
            if self.contains(ch) {
                continue;
            }
            self.get(face, ch);
            added += 1;
        }
        added
    }
}

/// why: 只解析字体表并留一份字节，构造完成后骨架就绪，任何字符都是按需光栅化。
#[derive(Clone)]
pub struct Face {
    inner: Face10,
    px: f32,
    stroke: f32,
}

impl std::fmt::Debug for Face {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Face")
            .field("px", &self.px)
            .field("stroke", &self.stroke)
            .finish()
    }
}

impl Face {
    /// why: 读文件与路径提示留给调用方，光栅器只收字节与集合序号，测试与内存字体共用同一条构造路径。
    pub fn from_bytes(bytes: &[u8], index: u32, px: f32, stroke: f32) -> Result<Self> {
        if !px.is_finite() || px <= 0.0 {
            return Err(Error::Internal(format!("字号 {px} 必须是正数")));
        }
        let settings = fontdue::FontSettings {
            collection_index: index,
            scale: px,
            ..fontdue::FontSettings::default()
        };
        let inner = Face10::from_bytes(bytes, settings)
            .map_err(|reason| Error::Internal(format!("字体无法解析: {reason}")))?;
        Ok(Self {
            inner,
            px,
            stroke: stroke.max(0.0),
        })
    }

    /// why: 推出量与字距都由同一个face给出，精灵内部排版自洽，不必再问core要第二套度量。
    pub fn advance(&self, ch: char) -> f32 {
        self.inner.metrics(ch, self.px).advance_width
    }

    pub fn kern(&self, left: char, right: char) -> f32 {
        self.inner
            .horizontal_kern(left, right, self.px)
            .unwrap_or(0.0)
    }

    /// why: 基线取行度量中点，字形才能在轨道高度内上下居中。
    pub fn center_offset(&self) -> f32 {
        let Some(line) = self.inner.horizontal_line_metrics(self.px) else {
            return 0.0;
        };
        (line.ascent + line.descent) / 2.0
    }

    pub fn load(path: &std::path::Path, index: u32, px: f32, stroke: f32) -> Result<Self> {
        let bytes = std::fs::read(path).map_err(|err| Error::io(path, err))?;
        Self::from_bytes(&bytes, index, px, stroke)
    }

    fn rasterize(&self, ch: char) -> Glyph {
        let (metrics, bitmap) = self.inner.rasterize(ch, self.px);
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

const FAR: f32 = 1.0e20;

// why: 描边按到填充边缘的距离取覆盖率，比逐次膨胀平滑，也只在光栅化时算一遍。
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
    use super::{GlyphCache, distance_transform_1d};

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
    fn loading_face_rasterizes_nothing() {
        let face = crate::test_support::face();
        let cache = GlyphCache::default();
        assert!(cache.is_empty());
        drop(face);
    }

    #[test]
    fn refuses_a_face_index_the_font_file_does_not_have() {
        let bytes = std::fs::read(crate::test_support::fixture("ZCOOLXiaoWei.ttf"))
            .expect("测试字体应当可读");
        assert!(super::Face::from_bytes(&bytes, 1, 48.0, 4.0).is_err());
    }

    #[test]
    fn glyph_enters_cache_only_when_requested() {
        let face = crate::test_support::face();
        let mut cache = GlyphCache::default();
        assert!(!cache.contains('弹'));
        let _ = cache.get(&face, '弹');
        assert!(cache.contains('弹'));
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn warming_fills_exactly_the_active_characters() {
        let face = crate::test_support::face();
        let mut cache = GlyphCache::default();
        let events = crate::test_support::events();
        let refs: Vec<&cha2hare_core::layout::event::Event> = events.iter().collect();
        let added = cache.warm(&face, &refs);
        assert_eq!(added, cache.len());
        assert!(cache.contains('弹'));
        assert!(!cache.contains('髓'));
    }

    #[test]
    fn warming_twice_adds_nothing_the_second_time() {
        let face = crate::test_support::face();
        let mut cache = GlyphCache::default();
        let events = crate::test_support::events();
        let refs: Vec<&cha2hare_core::layout::event::Event> = events.iter().collect();
        let first = cache.warm(&face, &refs);
        let second = cache.warm(&face, &refs);
        assert!(first > 0);
        assert_eq!(second, 0);
    }

    #[test]
    fn rasterized_glyph_has_stroke_layer() {
        let face = crate::test_support::face();
        let mut cache = GlyphCache::default();
        let glyph = cache.get(&face, '弹');
        assert!(glyph.width > 0 && glyph.height > 0);
        assert!(glyph.fill.iter().any(|&alpha| alpha > 0));
        assert_eq!(glyph.fill.len(), glyph.stroke.len());
    }
}
