use crate::frame::Frame;
use crate::icon::IconSet;
use crate::render::Renderer;
use crate::text::Face;
use cha2hare_core::Metrics;
use cha2hare_core::layout::event::{Event, PlacedRun};
use std::path::{Path, PathBuf};

/// why: fixture移到workspace根供多个crate共用，crate内相对路径已不再指向它。
pub fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/fixtures")
        .join(name)
}

/// why: 测试统一用含CJK字形的字体，量到的宽度与画出的笔画才同源。
pub fn face() -> Face {
    Face::load(&fixture("ZCOOLXiaoWei.ttf"), 48.0, 4.0).expect("测试字体应当可用")
}

/// why: 1080p参考几何，测试直接断言这套像素值。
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

pub fn text_event(index: usize, start: f64, end: f64, lane: u32, text: &str) -> Event {
    let m = metrics();
    Event {
        index,
        start,
        end,
        lane,
        y: m.lane_top(lane),
        width: 200.0,
        runs: vec![PlacedRun::Text {
            text: text.into(),
            x: 0.0,
            bold: false,
            italics: false,
        }],
    }
}

pub fn emoji_event(index: usize, start: f64, end: f64, lane: u32, id: &str) -> Event {
    let m = metrics();
    Event {
        index,
        start,
        end,
        lane,
        y: m.lane_top(lane),
        width: m.icon_px,
        runs: vec![PlacedRun::Emoji {
            id: id.into(),
            x: 0.0,
        }],
    }
}

pub fn events() -> Vec<Event> {
    vec![
        text_event(0, 0.0, 2.0, 0, "弹幕"),
        text_event(1, 1.0, 3.0, 1, "测试"),
    ]
}

pub fn renderer() -> Renderer {
    Renderer::new(face(), IconSet::default(), &metrics())
}

pub fn solid(width: u32, height: u32, color: [u8; 4]) -> crate::render::Sprite {
    crate::render::Sprite {
        width,
        height,
        pixels: color.repeat((width * height) as usize),
        offset_x: 0,
    }
}

pub fn icon_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cha2hare-test-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("临时目录应当可建");
    dir
}

pub fn one_pixel_icon(path: &Path) {
    let mut image = image::RgbaImage::new(2, 2);
    for (_, _, pixel) in image.enumerate_pixels_mut() {
        *pixel = image::Rgba([200, 100, 50, 255]);
    }
    image.save(path).expect("图标应当可写");
}

#[allow(dead_code, reason = "部分测试只用Frame本身")]
pub fn blank_frame(width: u32, height: u32) -> Frame {
    Frame::new(width, height)
}
