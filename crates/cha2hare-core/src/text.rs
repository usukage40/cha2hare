//! why: 度量只读字体表里的推进量与字距，构造时不解析任何字形轮廓，布局因此不受字形数量影响。
use crate::error::{Error, Result};
use ttf_parser::{Face, GlyphId};

/// why: 只持有字节与字号，解析出的Face按需重建，避免把字形轮廓预加载进内存。
pub struct Font {
    data: Vec<u8>,
    px: f32,
    ascent: f32,
    descent: f32,
}

impl std::fmt::Debug for Font {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Font")
            .field("bytes", &self.data.len())
            .field("px", &self.px)
            .field("ascent", &self.ascent)
            .field("descent", &self.descent)
            .finish()
    }
}

impl Font {
    /// why: 解析只认字节，读文件与路径提示留给调用方，core才能保持无IO。
    pub fn from_bytes(bytes: &[u8], px: f32) -> Result<Self> {
        let face = Face::parse(bytes, 0).map_err(|reason| Error::Font {
            reason: reason.to_string(),
        })?;
        let scale = px / f32::from(face.units_per_em());
        Ok(Self {
            data: bytes.to_vec(),
            px,
            ascent: f32::from(face.ascender()) * scale,
            descent: f32::from(face.descender()) * scale,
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

    pub fn advance(&self, ch: char) -> f32 {
        let face = self.face();
        advance_of(&face, self.scale(&face), ch)
    }

    pub fn width(&self, text: &str) -> f32 {
        let face = self.face();
        let scale = self.scale(&face);
        let mut pen = 0.0;
        let mut prev: Option<char> = None;
        for ch in text.chars() {
            if let Some(left) = prev {
                pen += kern_between(&face, scale, left, ch);
            }
            pen += advance_of(&face, scale, ch);
            prev = Some(ch);
        }
        pen
    }

    pub fn for_each_position(&self, text: &str, mut visit: impl FnMut(char, f32)) {
        let face = self.face();
        let scale = self.scale(&face);
        let mut pen = 0.0;
        let mut prev: Option<char> = None;
        for ch in text.chars() {
            if let Some(left) = prev {
                pen += kern_between(&face, scale, left, ch);
            }
            visit(ch, pen);
            pen += advance_of(&face, scale, ch);
            prev = Some(ch);
        }
    }

    fn scale(&self, face: &Face<'_>) -> f32 {
        self.px / f32::from(face.units_per_em())
    }

    #[allow(
        clippy::expect_used,
        reason = "构造时同一份字节已解析成功，此处重解析不会失败"
    )]
    fn face(&self) -> Face<'_> {
        Face::parse(&self.data, 0).expect("构造时已校验的字体字节")
    }
}

// why: 缺字时退回glyph0，与浏览器渲染tofu的推进宽度保持一致。
fn advance_of(face: &Face<'_>, scale: f32, ch: char) -> f32 {
    let id = face.glyph_index(ch).unwrap_or(GlyphId(0));
    face.glyph_hor_advance(id)
        .map_or(0.0, |advance| f32::from(advance) * scale)
}

// why: 目前只需要第一个可用的水平kern子表，可变字体与跨流子表先跳过。
fn kern_between(face: &Face<'_>, scale: f32, left: char, right: char) -> f32 {
    let (Some(left), Some(right), Some(kern)) = (
        face.glyph_index(left),
        face.glyph_index(right),
        face.tables().kern,
    ) else {
        return 0.0;
    };
    for subtable in kern.subtables {
        if !subtable.horizontal || subtable.variable || subtable.has_cross_stream {
            continue;
        }
        if let Some(value) = subtable.glyphs_kerning(left, right) {
            return f32::from(value) * scale;
        }
    }
    0.0
}

#[cfg(test)]
mod tests {
    use super::Font;

    #[test]
    fn width_sums_advances_when_no_kerning() {
        let font = crate::test_support::font();
        let sum = font.advance('a') + font.advance('b') + font.advance('c');
        assert!((font.width("abc") - sum).abs() < 0.01);
        assert!(font.width("hello world") > 0.0);
    }

    #[test]
    fn width_subtracts_kerning_pairs() {
        let font = crate::test_support::latin_font();
        let plain = font.advance('A') + font.advance('V');
        assert!(
            (font.width("AV") - (plain - 3.0703125)).abs() < 0.01,
            "w={} plain={plain}",
            font.width("AV")
        );
        assert!(font.width("AV") < plain);
    }

    #[test]
    fn measures_cjk_by_real_glyph_advance() {
        let font = crate::test_support::font();
        let advance = font.advance('第');
        assert!((advance - 49.152).abs() < 0.01, "advance={advance}");
        assert!((font.width("第一条") - advance * 3.0).abs() < 0.01);
    }

    #[test]
    fn reports_vertical_metrics_within_font_height() {
        let font = crate::test_support::font();
        assert!(font.ascent() > 0.0);
        assert!(font.descent() < 0.0);
        assert!(font.center_offset() < font.ascent());
    }

    #[test]
    fn rejects_unparsable_font_bytes() {
        let err = Font::from_bytes(b"not a font", 48.0).unwrap_err();
        assert!(format!("{err}").contains("无法解析"));
    }
}
