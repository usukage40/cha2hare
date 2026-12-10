use crate::metrics::Metrics;
use crate::text::Font;
use std::path::PathBuf;

/// why: fixture移到workspace根供多个crate共用，crate内相对路径已不再指向它。
pub fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/fixtures")
        .join(name)
}

/// why: 弹幕是中文文本，测试字体必须含CJK字形，否则量到的只是notdef宽度。
pub fn font() -> Font {
    let bytes = std::fs::read(fixture("ZCOOLXiaoWei.ttf")).expect("测试字体应当可读");
    Font::from_bytes(&bytes, 0, 48.0).expect("测试字体应当可用")
}

/// why: 只有拉丁字形的字体才带kern表，字距断言必须用它而非中文测试字体。
pub fn latin_font() -> Font {
    let bytes = std::fs::read(fixture("DejaVuSans.ttf")).expect("测试字体应当可读");
    Font::from_bytes(&bytes, 0, 48.0).expect("测试字体应当可用")
}

/// why: 1080p参考几何，比例常量已随Config迁出，测试里直接写换算后的像素。
pub fn metrics() -> Metrics {
    Metrics {
        width: 1920,
        lanes: 6,
        lane_height_px: 68.0,
        icon_px: 44.0,
        icon_pad_px: 2.0,
        speed_px_s: 260.0,
        top_px: 8.0,
        gap_px: 80.0,
    }
}
