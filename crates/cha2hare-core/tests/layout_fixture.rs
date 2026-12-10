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
    let path = fixture("danmaku_real.jsonl");
    let text = std::fs::read_to_string(&path).unwrap();
    ChatPack::parse(&text, &path).unwrap()
}

fn font() -> Font {
    let bytes = std::fs::read(fixture("ZCOOLXiaoWei.ttf")).unwrap();
    Font::from_bytes(&bytes, 0, 48.0).unwrap()
}

fn metrics() -> Metrics {
    Metrics {
        width: 1920,
        lanes: 10,
        lane_height_px: 68.0,
        icon_px: 44.0,
        icon_pad_px: 2.0,
        speed_px_s: 260.0,
        top_px: 8.0,
        gap_px: 80.0,
    }
}

#[test]
fn reads_every_message_of_a_real_export() {
    let pack = pack();
    assert_eq!(pack.messages.len(), 534);
    assert!(!pack.messages[0].id.is_empty());
    assert!(pack.messages.iter().all(|message| !message.runs.is_empty()));
}

#[test]
fn covers_both_text_and_emoji_runs() {
    let pack = pack();
    let mut has_text = false;
    let mut has_emoji = false;
    for message in &pack.messages {
        for run in &message.runs {
            match run {
                Run::Text { .. } => has_text = true,
                Run::Emoji { .. } => has_emoji = true,
            }
        }
    }
    assert!(has_text, "真实数据应当含文本run");
    assert!(has_emoji, "真实数据应当含表情run");
}

#[test]
fn keeps_messages_whose_only_content_is_emoji() {
    let pack = pack();
    let emoji_only = pack
        .messages
        .iter()
        .find(|message| {
            message
                .runs
                .iter()
                .all(|run| matches!(run, Run::Emoji { .. }))
        })
        .expect("真实数据应当有纯表情消息");
    assert!(emoji_only.has_content());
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
    assert_eq!(report.events.len(), 447);
    assert_eq!(report.dropped.len(), 87);
    assert_eq!(report.lanes, 10);

    let expected = [
        (0.0_f64, 0_u32, 184.00_f32),
        (0.0, 1, 184.00),
        (0.0, 2, 282.30),
        (0.0, 3, 442.37),
        (0.0, 4, 147.46),
    ];
    for (event, (start, lane, width)) in report.events.iter().zip(expected) {
        assert!((event.start - start).abs() < 1e-9, "s={}", event.start);
        assert_eq!(event.lane, lane);
        assert!((event.width - width).abs() < 0.01, "w={}", event.width);
        assert!((event.y - m.lane_top(lane)).abs() < f32::EPSILON);
    }
}

#[test]
fn every_lane_release_respects_its_gap() {
    let pack = pack();
    let m = metrics();
    let report = layout::build(&pack.messages, &m, &font());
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
fn drop_reasons_are_only_empty_or_no_lane() {
    let pack = pack();
    let report = layout::build(&pack.messages, &metrics(), &font());
    assert!(
        report
            .dropped
            .iter()
            .all(|dropped| matches!(dropped.reason, DropReason::Empty | DropReason::NoLane))
    );
    let empty = report
        .dropped
        .iter()
        .filter(|dropped| dropped.reason == DropReason::Empty)
        .count();
    let no_lane = report
        .dropped
        .iter()
        .filter(|dropped| dropped.reason == DropReason::NoLane)
        .count();
    assert_eq!(empty + no_lane, report.dropped.len());
}

#[test]
fn event_width_matches_sum_of_runs() {
    let pack = pack();
    let font = font();
    let m = metrics();
    let report = layout::build(&pack.messages, &m, &font);
    let dropped: std::collections::HashSet<&str> = report
        .dropped
        .iter()
        .map(|dropped| dropped.id.as_str())
        .collect();
    let placed: Vec<_> = {
        let mut ordered: Vec<&cha2hare_core::chat::message::ChatMessage> =
            pack.messages.iter().collect();
        ordered.sort_by_key(|message| message.at_ms);
        ordered
            .into_iter()
            .filter(|message| message.has_content() && !dropped.contains(message.id.as_str()))
            .collect()
    };
    assert_eq!(placed.len(), report.events.len());
    for (event, message) in report.events.iter().zip(placed) {
        let expected = message.runs.iter().fold(0.0, |pen, run| match run {
            Run::Text { text, .. } if !text.trim().is_empty() => pen + font.width(text),
            Run::Text { .. } => pen,
            Run::Emoji { .. } => pen + m.icon_px + m.icon_pad_px,
        });
        assert!((event.width - expected).abs() < 0.01, "w={}", event.width);
    }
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
    let event = report
        .events
        .iter()
        .find(|event| {
            event.runs.len() >= 2
                && matches!(event.runs[0], PlacedRun::Text { .. })
                && matches!(event.runs[1], PlacedRun::Emoji { .. })
        })
        .expect("真实数据应当有文本后接表情的事件");
    let PlacedRun::Text { text, x, .. } = &event.runs[0] else {
        panic!("首个run应为文本");
    };
    assert_eq!(*x, 0.0);
    let text_width = font.width(text);
    assert!(
        matches!(&event.runs[1], PlacedRun::Emoji { x, .. } if (*x - text_width).abs() < f32::EPSILON)
    );
}

#[test]
fn preserves_style_flags_when_the_export_sets_them() {
    let pack = pack();
    let report = layout::build(&pack.messages, &metrics(), &font());
    let styled = report.events.iter().any(|event| {
        event.runs.iter().any(|run| {
            matches!(
                run,
                PlacedRun::Text {
                    bold: true,
                    italics: true,
                    ..
                }
            )
        })
    });
    let plain = report.events.iter().any(|event| {
        event
            .runs
            .iter()
            .any(|run| matches!(run, PlacedRun::Text { .. }))
    });
    assert!(plain);
    let source_has_style = pack.messages.iter().any(|message| {
        message.runs.iter().any(|run| {
            matches!(
                run,
                Run::Text {
                    bold: true,
                    italics: true,
                    ..
                }
            )
        })
    });
    assert_eq!(styled, source_has_style);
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
