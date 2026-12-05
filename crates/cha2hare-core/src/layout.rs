pub mod event;
pub mod lane;

use crate::chat::emoji::EmojiPack;
use crate::chat::message::ChatMessage;
use crate::chat::runs::{RunSpan, split_runs};
use crate::config::Metrics;
use crate::text::TextMeasurer;
pub use event::{Event, LayoutReport, PlacedRun};
use lane::LaneTracker;

pub fn build(
    messages: &[ChatMessage],
    emoji: &EmojiPack,
    metrics: &Metrics,
    measurer: &dyn TextMeasurer,
) -> LayoutReport {
    let mut ordered: Vec<&ChatMessage> = messages.iter().collect();
    ordered.sort_by_key(|message| message.offset_ms.unwrap_or(0));

    let mut lanes = LaneTracker::new(metrics.lanes);
    let mut events = Vec::with_capacity(ordered.len());
    let mut dropped = 0;

    for message in ordered {
        let text = message.text();
        if text.is_empty() {
            continue;
        }
        let start = message.start_seconds();
        let (runs, width) = place_runs(&split_runs(&text, emoji), metrics, measurer);
        let Some(lane) = lanes.acquire(start) else {
            dropped += 1;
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

fn place_runs(
    spans: &[RunSpan],
    metrics: &Metrics,
    measurer: &dyn TextMeasurer,
) -> (Vec<PlacedRun>, f32) {
    let mut runs = Vec::with_capacity(spans.len());
    let mut pen = 0.0;
    for span in spans {
        match span {
            RunSpan::Text(text) => {
                runs.push(PlacedRun::Text {
                    text: text.clone(),
                    x: pen,
                });
                pen += measurer.width(text);
            }
            RunSpan::Icon(file) => {
                runs.push(PlacedRun::Icon {
                    file: file.clone(),
                    x: pen,
                });
                pen += metrics.icon_px + metrics.icon_pad_px;
            }
        }
    }
    (runs, pen)
}

#[cfg(test)]
mod tests {
    use super::build;
    use crate::chat::emoji::EmojiPack;
    use crate::chat::message::ChatMessage;
    use crate::config::Config;
    use crate::layout::event::PlacedRun;
    use crate::text::TextMeasurer;

    struct Fixed;

    impl TextMeasurer for Fixed {
        fn width(&self, text: &str) -> f32 {
            text.chars().count() as f32 * 10.0
        }
    }

    fn message(offset_ms: i64, text: &str) -> ChatMessage {
        ChatMessage {
            message_zh: None,
            text_zh: None,
            message: None,
            text: Some(text.into()),
            message_ja: None,
            offset_ms: Some(offset_ms),
            author: None,
            amount: None,
        }
    }

    fn metrics() -> crate::config::Metrics {
        Config::default().metrics(1920, 1080, 60.0).unwrap()
    }

    #[test]
    fn first_message_starts_at_top_lane() {
        let report = build(
            &[message(0, "abc")],
            &EmojiPack::default(),
            &metrics(),
            &Fixed,
        );
        let event = &report.events[0];
        assert_eq!(event.lane, 0);
        assert!((event.width - 30.0).abs() < f32::EPSILON);
        assert!((event.y - metrics().top_px).abs() < f32::EPSILON);
    }

    #[test]
    fn overflowing_messages_are_counted() {
        let rows: Vec<ChatMessage> = (0..20).map(|_| message(0, "abc")).collect();
        let report = build(&rows, &EmojiPack::default(), &metrics(), &Fixed);
        assert_eq!(report.events.len(), report.lanes as usize);
        assert_eq!(report.dropped, 20 - report.events.len());
    }

    #[test]
    fn places_icons_with_extra_padding() {
        let dir = std::env::temp_dir().join(format!("cha2hare-layout-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("emoji")).unwrap();
        std::fs::write(
            dir.join("emoji.json"),
            r#"{"items":[{"key":"笑","icon":"1.png"}]}"#,
        )
        .unwrap();
        let pack = EmojiPack::load(&dir.join("emoji.json")).unwrap();
        let m = metrics();
        let report = build(&[message(0, "a[笑]b")], &pack, &m, &Fixed);
        let runs = &report.events[0].runs;
        assert_eq!(runs.len(), 3);
        assert!(matches!(&runs[1], PlacedRun::Icon { file, x } if file == "1.png" && *x == 10.0));
        assert!((report.events[0].width - (10.0 + m.icon_px + m.icon_pad_px + 10.0)).abs() < 0.01);
    }

    #[test]
    fn respects_input_order_for_equal_offsets() {
        let report = build(
            &[message(0, "aa"), message(0, "bb")],
            &EmojiPack::default(),
            &metrics(),
            &Fixed,
        );
        assert_eq!(report.events[0].lane, 0);
        assert_eq!(report.events[1].lane, 1);
    }

    #[test]
    fn skips_blank_text() {
        let report = build(
            &[message(0, "  ")],
            &EmojiPack::default(),
            &metrics(),
            &Fixed,
        );
        assert!(report.events.is_empty());
        assert_eq!(report.dropped, 0);
    }

    #[test]
    fn sorts_by_time() {
        let report = build(
            &[message(5000, "late"), message(0, "early")],
            &EmojiPack::default(),
            &metrics(),
            &Fixed,
        );
        assert_eq!(report.events[0].start, 0.0);
        assert_eq!(report.events[1].start, 5.0);
    }

    #[test]
    fn lane_frees_after_tail_enters_with_gap() {
        let m = metrics();
        let report = build(
            &[message(0, "abc"), message(1, "def")],
            &EmojiPack::default(),
            &m,
            &Fixed,
        );
        let free = report.events[0].start
            + (f64::from(report.events[0].width) + f64::from(m.gap_px)) / f64::from(m.speed_px_s);
        let second = &report.events[1];
        assert_eq!(second.lane, if free <= second.start { 0 } else { 1 });
    }
}
