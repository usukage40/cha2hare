pub mod event;
pub mod lane;

use crate::chat::message::ChatMessage;
use crate::chat::run::Run;
use crate::metrics::Metrics;
use crate::text::Font;
pub use event::{DropReason, Dropped, Event, LayoutReport, PlacedRun};
use lane::LaneTracker;

/// why: 布局只依赖消息的run序列，表情宽度由字号决定，因而无需任何图片来源。
pub fn build(messages: &[ChatMessage], metrics: &Metrics, font: &Font) -> LayoutReport {
    let mut ordered: Vec<&ChatMessage> = messages.iter().collect();
    ordered.sort_by_key(|message| message.at_ms);

    let mut lanes = LaneTracker::new(metrics.lanes);
    let mut events = Vec::with_capacity(ordered.len());
    let mut dropped = Vec::new();

    for message in ordered {
        if !message.has_content() {
            dropped.push(Dropped {
                id: message.id.clone(),
                at_ms: message.at_ms,
                reason: DropReason::Empty,
            });
            continue;
        }
        let start = message.start_seconds();
        let (runs, width) = place_runs(&message.runs, metrics, font);
        let Some(lane) = lanes.acquire(start) else {
            dropped.push(Dropped {
                id: message.id.clone(),
                at_ms: message.at_ms,
                reason: DropReason::NoLane,
            });
            continue;
        };
        let speed = f64::from(metrics.speed_px_s);
        let duration = (f64::from(metrics.width) + f64::from(width)) / speed;
        lanes.release(
            lane,
            start + (f64::from(width) + f64::from(metrics.gap_px)) / speed,
        );
        events.push(Event {
            index: events.len(),
            start,
            end: start + duration,
            lane,
            y: metrics.lane_top(lane),
            width,
            runs,
        });
    }

    LayoutReport {
        events,
        lanes: metrics.lanes,
        dropped,
    }
}

fn place_runs(runs: &[Run], metrics: &Metrics, font: &Font) -> (Vec<PlacedRun>, f32) {
    let mut placed = Vec::with_capacity(runs.len());
    let mut pen = 0.0;
    for run in runs {
        match run {
            Run::Text {
                text,
                bold,
                italics,
            } => {
                if text.trim().is_empty() {
                    continue;
                }
                placed.push(PlacedRun::Text {
                    text: text.clone(),
                    x: pen,
                    bold: *bold,
                    italics: *italics,
                });
                pen += font.width(text);
            }
            Run::Emoji { id, .. } => {
                placed.push(PlacedRun::Emoji {
                    id: id.clone(),
                    x: pen,
                });
                pen += metrics.icon_px + metrics.icon_pad_px;
            }
        }
    }
    (placed, pen)
}

#[cfg(test)]
mod tests {
    use super::build;
    use crate::chat::message::ChatMessage;
    use crate::chat::run::Run;
    use crate::layout::event::{DropReason, PlacedRun};
    use crate::test_support::{font, metrics};

    fn message(at_ms: i64, text: &str) -> ChatMessage {
        ChatMessage {
            id: format!("m{at_ms}"),
            at_ms,
            runs: vec![Run::Text {
                text: text.into(),
                bold: false,
                italics: false,
            }],
        }
    }

    fn emoji(at_ms: i64, id: &str) -> ChatMessage {
        ChatMessage {
            id: format!("e{at_ms}"),
            at_ms,
            runs: vec![Run::Emoji { id: id.into() }],
        }
    }

    #[test]
    fn first_message_starts_at_top_lane() {
        let font = font();
        let m = metrics();
        let report = build(&[message(0, "abc")], &m, &font);
        let event = &report.events[0];
        assert_eq!(event.lane, 0);
        assert!((event.width - font.width("abc")).abs() < f32::EPSILON);
        assert!((event.y - m.top_px).abs() < f32::EPSILON);
    }

    #[test]
    fn overflowing_messages_are_listed_by_id() {
        let rows: Vec<ChatMessage> = (0..20).map(|_| message(0, "abc")).collect();
        let report = build(&rows, &metrics(), &font());
        assert_eq!(report.events.len(), report.lanes as usize);
        assert_eq!(report.dropped.len(), 20 - report.events.len());
        assert!(
            report
                .dropped
                .iter()
                .all(|dropped| dropped.reason == DropReason::NoLane)
        );
        assert_eq!(report.dropped[0].id, "m0");
        assert_eq!(report.dropped[0].at_ms, 0);
    }

    #[test]
    fn places_emoji_with_fixed_width() {
        let m = metrics();
        let report = build(&[emoji(0, "smile")], &m, &font());
        let runs = &report.events[0].runs;
        assert_eq!(runs.len(), 1);
        assert!(matches!(&runs[0], PlacedRun::Emoji { id, x } if id == "smile" && *x == 0.0));
        assert!((report.events[0].width - (m.icon_px + m.icon_pad_px)).abs() < 0.01);
        assert!(report.dropped.is_empty());
    }

    #[test]
    fn respects_input_order_for_equal_offsets() {
        let report = build(&[message(0, "aa"), message(0, "bb")], &metrics(), &font());
        assert_eq!(report.events[0].lane, 0);
        assert_eq!(report.events[1].lane, 1);
    }

    #[test]
    fn skips_blank_run_but_keeps_the_message() {
        let font = font();
        let mut row = message(0, "abc");
        row.runs.insert(
            0,
            Run::Text {
                text: String::new(),
                bold: false,
                italics: false,
            },
        );
        let report = build(&[row], &metrics(), &font);
        assert_eq!(report.events[0].runs.len(), 1);
        assert!((report.events[0].width - font.width("abc")).abs() < f32::EPSILON);
    }
}
