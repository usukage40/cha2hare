#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        reason = "测试中失败应立即 panic"
    )
)]

use cha2hare_core::chat::ChatPack;
use cha2hare_core::layout;
use cha2hare_core::layout::{DropReason, PlacedRun};
use cha2hare_core::text::Font;
use cha2hare_core::{Metrics, Run};
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/fixtures")
        .join(name)
}

fn pack() -> ChatPack {
    let path = fixture("danmaku.jsonl");
    let text = std::fs::read_to_string(&path).unwrap();
    ChatPack::parse(&text, &path).unwrap()
}

fn font() -> Font {
    let bytes = std::fs::read(fixture("ZCOOLXiaoWei.ttf")).unwrap();
    Font::from_bytes(&bytes, 48.0).unwrap()
}

fn metrics() -> Metrics {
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

fn text_of(run: &Run) -> Option<&str> {
    match run {
        Run::Text { text, .. } => Some(text),
        Run::Emoji { .. } => None,
    }
}

#[test]
fn reads_runs_and_skips_blank_lines() {
    let pack = pack();
    assert_eq!(pack.messages.len(), 6);
    assert_eq!(pack.messages[0].id, "m1");
    assert_eq!(pack.messages[0].start_seconds(), 0.0);
}

#[test]
fn keeps_message_whose_only_content_is_emoji() {
    let pack = pack();
    let last = pack.messages.last().unwrap();
    assert_eq!(last.id, "m6");
    assert!(last.has_content());
}

#[test]
fn records_message_without_visible_run_as_empty_drop() {
    let pack = pack();
    let blank = pack
        .messages
        .iter()
        .find(|message| message.id == "m5")
        .unwrap();
    assert!(!blank.has_content());
    let report = layout::build(&pack.messages, &metrics(), &font());
    assert!(report.events.iter().all(|event| event.width > 0.0));
    assert_eq!(report.dropped.len(), 1);
    assert_eq!(report.dropped[0].id, "m5");
    assert_eq!(report.dropped[0].at_ms, 3000);
    assert_eq!(report.dropped[0].reason, DropReason::Empty);
}

#[test]
fn parses_from_memory_without_touching_disk() {
    let text = "{\"at_ms\":1500,\"runs\":[{\"t\":\"text\",\"v\":\"内存\"}]}";
    let pack = ChatPack::parse(text, Path::new("memory.jsonl")).unwrap();
    assert_eq!(pack.messages.len(), 1);
    assert_eq!(pack.messages[0].start_seconds(), 1.5);
    assert!(pack.messages[0].id.is_empty());
}

#[test]
fn reports_the_line_of_a_malformed_message() {
    let text = "{\"at_ms\":0,\"runs\":[{\"t\":\"text\",\"v\":\"ok\"}]}\n{\"at_ms\":0,\"runs\":\n";
    let err = ChatPack::parse(text, Path::new("bad.jsonl")).unwrap_err();
    let rendered = format!("{err}");
    assert!(rendered.contains("第 2 行"), "{rendered}");
    assert!(
        !rendered.contains("runs"),
        "错误信息不应回显整行: {rendered}"
    );
}

#[test]
fn golden_layout_is_stable() {
    let pack = pack();
    let m = metrics();
    let report = layout::build(&pack.messages, &m, &font());
    let expected = [
        (0.0_f64, 0_u32, 291.76_f32),
        (0.8, 1, 147.46),
        (1.6, 0, 340.91),
        (2.4, 1, 49.15),
        (3.2, 1, 46.0),
    ];
    assert_eq!(report.events.len(), expected.len());
    for (event, (start, lane, width)) in report.events.iter().zip(expected) {
        assert!((event.start - start).abs() < 1e-9, "s={}", event.start);
        assert_eq!(event.lane, lane);
        assert!((event.width - width).abs() < 0.01, "w={}", event.width);
        assert!((event.y - m.lane_top(lane)).abs() < f32::EPSILON);
    }
    assert_eq!(report.dropped.len(), 1);
    assert_eq!(report.dropped[0].reason, DropReason::Empty);
    assert_eq!(report.lanes, 6);

    let mut last_release: Vec<f64> = vec![f64::NEG_INFINITY; report.lanes as usize];
    for event in &report.events {
        assert!(
            last_release[event.lane as usize] <= event.start,
            "lane={} s={}",
            event.lane,
            event.start
        );
        last_release[event.lane as usize] =
            event.start + (f64::from(event.width) + f64::from(m.gap_px)) / f64::from(m.speed_px_s);
    }
}

#[test]
fn event_width_matches_sum_of_runs() {
    let pack = pack();
    let font = font();
    let m = metrics();
    let report = layout::build(&pack.messages, &m, &font);
    let visible: Vec<_> = pack
        .messages
        .iter()
        .filter(|message| message.has_content())
        .collect();
    for (event, message) in report.events.iter().zip(visible) {
        let expected = message.runs.iter().fold(0.0, |pen, run| match run {
            Run::Text { text, .. } if !text.trim().is_empty() => pen + font.width(text),
            Run::Text { .. } => pen,
            Run::Emoji { .. } => pen + m.icon_px + m.icon_pad_px,
        });
        assert!((event.width - expected).abs() < 0.01, "w={}", event.width);
    }
}

#[test]
fn golden_event_timeline_and_positions() {
    let pack = pack();
    let m = metrics();
    let font = font();
    let report = layout::build(&pack.messages, &m, &font);
    let first = &report.events[0];
    let speed = f64::from(m.speed_px_s);
    assert!((first.end - (first.start + (1920.0 + f64::from(first.width)) / speed)).abs() < 1e-6);
    assert!((first.y - m.top_px).abs() < f32::EPSILON);
    assert!(matches!(&first.runs[1], PlacedRun::Emoji { id, .. } if id == "smile"));

    let third = &report.events[2];
    let third_text = text_of(&pack.messages[2].runs[0]).unwrap();
    assert!((third.width - (font.width(third_text) + m.icon_px + m.icon_pad_px)).abs() < 0.01);
    assert!((m.lane_top(third.lane) - third.y).abs() < f32::EPSILON);
}

#[test]
fn sorts_events_by_message_time() {
    let pack = pack();
    let report = layout::build(&pack.messages, &metrics(), &font());
    let starts: Vec<f64> = report.events.iter().map(|event| event.start).collect();
    let mut sorted = starts.clone();
    sorted.sort_by(f64::total_cmp);
    assert_eq!(starts, sorted);
}

#[test]
fn places_text_runs_contiguously() {
    let pack = pack();
    let font = font();
    let m = metrics();
    let report = layout::build(&pack.messages, &m, &font);
    let first = &report.events[0];
    let PlacedRun::Text { text, x, .. } = &first.runs[0] else {
        panic!("首个run应为文本");
    };
    assert_eq!(*x, 0.0);
    assert!(
        matches!(&first.runs[1], PlacedRun::Emoji { x, .. } if (*x - font.width(text)).abs() < f32::EPSILON)
    );
    let PlacedRun::Text { x, .. } = &first.runs[2] else {
        panic!("第三个run应为文本");
    };
    assert!((*x - (font.width(text) + m.icon_px + m.icon_pad_px)).abs() < f32::EPSILON);
}

#[test]
fn preserves_style_flags_on_text_runs() {
    let pack = pack();
    let report = layout::build(&pack.messages, &metrics(), &font());
    assert!(matches!(
        &report.events[0].runs[0],
        PlacedRun::Text { bold: true, .. }
    ));
    assert!(matches!(
        &report.events[2].runs[0],
        PlacedRun::Text { italics: true, .. }
    ));
}

#[test]
fn real_font_measures_cjk_wider_than_icon() {
    let font = font();
    let han = font.width("弹");
    assert!(han > 44.0, "han={han}");
    assert!(font.width("弹幕") > han);
    assert!(font.width("").abs() < f32::EPSILON);
}

#[test]
fn missing_glyph_still_advances() {
    let font = font();
    let notdef = font.advance('彈');
    assert!(notdef > 0.0);
    assert!((font.width("彈幕") - (notdef + font.advance('幕'))).abs() < 0.01);
}
