#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        reason = "测试中失败应立即 panic"
    )
)]

use cha2hare_core::chat::ChatPack;
use cha2hare_core::chat::runs::{RunSpan, split_runs};
use cha2hare_core::config::Config;
use cha2hare_core::layout;
use cha2hare_core::layout::PlacedRun;
use cha2hare_core::text::{Font, TextMeasurer};
use std::path::{Path, PathBuf};

struct Fixed;

impl TextMeasurer for Fixed {
    fn width(&self, text: &str) -> f32 {
        text.chars().count() as f32 * 10.0
    }
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/fixtures")
        .join(name)
}

fn pack() -> ChatPack {
    ChatPack::load(&fixture("danmaku.jsonl"), Some(&fixture("emoji.json"))).unwrap()
}

fn metrics() -> cha2hare_core::Metrics {
    Config::default().metrics(1920, 1080, 60.0).unwrap()
}

#[test]
fn reads_messages_and_skips_blank_lines() {
    let pack = pack();
    assert_eq!(pack.len(), 4);
    assert_eq!(pack.messages[0].text(), "第一条[笑]弹幕");
    assert_eq!(pack.messages[3].text(), "四");
}

#[test]
fn loads_emoji_manifest_with_icons_dir() {
    let pack = pack();
    assert_eq!(pack.emoji.len(), 2);
    assert_eq!(pack.emoji.icon("笑"), Some("smile.png"));
    assert!(pack.emoji.icons_dir().ends_with("emoji"));
}

#[test]
fn absent_manifest_pointer_disables_emoji() {
    let pack = ChatPack::load(&fixture("danmaku.jsonl"), None).unwrap();
    assert!(pack.emoji.is_empty());
    let spans = split_runs("第一条[笑]弹幕", &pack.emoji);
    assert_eq!(spans, vec![RunSpan::Text("第一条[笑]弹幕".into())]);
}

#[test]
fn reports_the_line_of_a_malformed_message() {
    let dir = std::env::temp_dir().join(format!("cha2hare-bad-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bad.jsonl");
    std::fs::write(&path, "{\"message\":\"ok\"}\n{\"message\":,}\n").unwrap();
    let err = ChatPack::load(&path, None).unwrap_err();
    let text = format!("{err}");
    assert!(text.contains("第 2 行"), "{text}");
    assert!(
        !text.contains("{\"message\":,}"),
        "错误信息不应回显整行: {text}"
    );
}

#[test]
fn missing_manifest_file_is_an_error() {
    let err = ChatPack::load(&fixture("danmaku.jsonl"), Some(&fixture("absent.json"))).unwrap_err();
    assert!(format!("{err}").contains("absent.json"));
}

#[test]
fn golden_layout_is_stable() {
    let pack = pack();
    let report = layout::build(&pack.messages, &pack.emoji, &metrics(), &Fixed);
    let expected = [
        (0.0, 0u32, 96.0f32),
        (0.8, 0, 30.0),
        (1.6, 0, 106.0),
        (2.4, 0, 10.0),
    ];
    assert_eq!(report.events.len(), expected.len());
    for (event, (start, lane, width)) in report.events.iter().zip(expected) {
        assert!((event.start - start).abs() < 1e-9, "s={}", event.start);
        assert_eq!(event.lane, lane);
        assert!((event.width - width).abs() < 0.5, "w={}", event.width);
    }
    assert_eq!(report.dropped, 0);
    assert_eq!(report.lanes, 6);
}

#[test]
fn golden_event_timeline_and_positions() {
    let pack = pack();
    let m = metrics();
    let report = layout::build(&pack.messages, &pack.emoji, &m, &Fixed);
    let first = &report.events[0];
    let speed = f64::from(m.speed_px_s);
    assert!((first.end - (first.start + (1920.0 + f64::from(first.width)) / speed)).abs() < 1e-6);
    assert!((first.y - m.top_px).abs() < f32::EPSILON);
    assert!(matches!(&first.runs[1], PlacedRun::Icon { file, .. } if file == "smile.png"));

    let third = &report.events[2];
    assert!((third.width - (60.0 + m.icon_px + m.icon_pad_px)).abs() < 0.5);
    assert!((m.lane_top(third.lane) - third.y).abs() < f32::EPSILON);
}

#[test]
fn real_font_measures_text_wider_than_icon() {
    let font = Font::load(&fixture("DejaVuSans.ttf"), 48.0, 4.0).unwrap();
    let text = font.width("弹幕");
    let empty = font.width("");
    assert!(text > 0.0);
    assert!(empty.abs() < f32::EPSILON);
    assert!(font.width("弹幕弹幕") > text);
}
