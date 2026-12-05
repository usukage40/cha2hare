use cha2hare_core::config::{Config, Metrics};
use cha2hare_core::text::Font;
use std::path::PathBuf;

/// why: fixture移到workspace根供多个crate共用，crate内相对路径已不再指向它。
pub fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/fixtures")
        .join(name)
}

pub fn font() -> Font {
    Font::load(&fixture("DejaVuSans.ttf"), 48.0, 4.0).expect("测试字体应当可用")
}

pub fn metrics() -> Metrics {
    Config::default()
        .metrics(1920, 1080, 60.0)
        .expect("默认比例应当能算出轨道")
}
