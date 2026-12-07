//! why: YouTube回放每行一条replayChatItemAction，正文在各个renderer的message.runs下，时间在videoOffsetTimeMsec。
use crate::error::{Error, Result};
use cha2hare_core::ChatPack;
use cha2hare_core::chat::message::ChatMessage;
use cha2hare_core::chat::run::Run;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

/// why: emoji的run只带id，图标URL在runs的emoji字段里，取图前要先把它记下来。
pub type Icons = BTreeMap<String, String>;

#[derive(Debug, Clone)]
pub struct Parsed {
    pub pack: ChatPack,
    pub icons: Icons,
}

/// why: 表情id带斜杠与Unicode，拿不到图时保留id即可，渲染层找不到图会跳过该run。
pub fn parse(text: &str, origin: &Path) -> Result<Parsed> {
    let mut messages: Vec<ChatMessage> = Vec::new();
    let mut icons = Icons::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let action: Action = serde_json::from_str(line)
            .map_err(|err| Error::json_at_line(origin, number + 1, err))?;
        let Some(replay) = action.replay else {
            continue;
        };
        let at_ms: i64 = replay
            .offset
            .as_deref()
            .unwrap_or("0")
            .parse()
            .unwrap_or_default();
        for step in replay.actions {
            let Some(mut item) = step.add.and_then(|envelope| envelope.item) else {
                continue;
            };
            let Some(message) = item.take_message() else {
                continue;
            };
            let mut runs = Vec::with_capacity(message.runs.len());
            for run in message.runs {
                match (run.text, run.emoji) {
                    (Some(text), None) => {
                        if text.is_empty() {
                            continue;
                        }
                        runs.push(Run::Text {
                            text,
                            bold: run.bold,
                            italics: run.italics,
                        });
                    }
                    (None, Some(emoji)) => {
                        if emoji.id.is_empty() {
                            continue;
                        }
                        if let Some(url) = largest(&emoji.image.thumbnails) {
                            icons.insert(emoji.id.clone(), url);
                        }
                        runs.push(Run::Emoji { id: emoji.id });
                    }
                    _ => {}
                }
            }
            if runs.is_empty() {
                continue;
            }
            let id = item.take_id();
            messages.push(ChatMessage { id, at_ms, runs });
        }
    }
    Ok(Parsed {
        pack: ChatPack { messages },
        icons,
    })
}

// why: 缩略图给24与48两档，表情边长由字号决定，取最大那张再缩放比放大模糊图更清晰。
fn largest(thumbnails: &[Thumbnail]) -> Option<String> {
    thumbnails
        .iter()
        .max_by_key(|thumbnail| {
            thumbnail.width.unwrap_or_default() * thumbnail.height.unwrap_or_default()
        })
        .map(|thumbnail| thumbnail.url.clone())
}

#[derive(Debug, Deserialize)]
struct Action {
    #[serde(rename = "replayChatItemAction")]
    replay: Option<Replay>,
}

#[derive(Debug, Deserialize)]
struct Replay {
    #[serde(default)]
    actions: Vec<Step>,
    #[serde(rename = "videoOffsetTimeMsec", default)]
    offset: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Step {
    #[serde(rename = "addChatItemAction", default)]
    add: Option<Envelope>,
}

// why: addChatItemAction的值外面还包一层item，少剥这一层会让每条消息都反序列化成空。
#[derive(Debug, Deserialize)]
struct Envelope {
    #[serde(default)]
    item: Option<Item>,
}

#[derive(Debug, Deserialize)]
struct Item {
    #[serde(default)]
    id: String,
    #[serde(flatten, default)]
    renderers: BTreeMap<String, Renderer>,
}

impl Item {
    // why: 正文可能挂在文本、付费或会员renderer下，逐个找第一个带message的即可。
    fn take_message(&mut self) -> Option<Message> {
        self.renderers
            .iter_mut()
            .filter(|(name, _)| !is_notice(name))
            .find_map(|(_, renderer)| renderer.message.take())
    }

    // why: 消息id记在renderer里而不是item顶层，取不到时留空，不影响其余字段。
    fn take_id(&mut self) -> String {
        if !self.id.is_empty() {
            return std::mem::take(&mut self.id);
        }
        self.renderers
            .iter_mut()
            .filter(|(name, _)| !is_notice(name))
            .find_map(|(_, renderer)| renderer.id.take())
            .unwrap_or_default()
    }
}

// why: 消息可能落在文本、付费、会员赠送等不同renderer下，共同点是都有message字段。
#[derive(Debug, Deserialize)]
struct Renderer {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    message: Option<Message>,
}

// why: 系统提示也挂在renderer的message下，按renderer名整条排除，不能只靠正文内容判断。
fn is_notice(name: &str) -> bool {
    name.contains("ViewerEngagement") || name.contains("SponsorshipsGiftPurchase")
}

#[derive(Debug, Deserialize)]
struct Message {
    #[serde(default)]
    runs: Vec<MaybeRun>,
}

#[derive(Debug, Deserialize)]
struct MaybeRun {
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    emoji: Option<Emoji>,
    #[serde(default)]
    bold: bool,
    #[serde(default)]
    italics: bool,
}

#[derive(Debug, Deserialize)]
struct Emoji {
    #[serde(rename = "emojiId", default)]
    id: String,
    #[serde(default)]
    image: Image,
}

#[derive(Debug, Default, Deserialize)]
struct Image {
    #[serde(default)]
    thumbnails: Vec<Thumbnail>,
}

#[derive(Debug, Deserialize)]
struct Thumbnail {
    #[serde(default)]
    url: String,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::parse;
    use cha2hare_core::Run;
    use std::path::Path;

    const SAMPLE: &str = concat!(
        r#"{"replayChatItemAction":{"actions":[{"addChatItemAction":{"item":{"liveChatTextMessageRenderer":{"id":"m1","message":{"runs":[{"text":"早"},{"emoji":{"emojiId":"✨","image":{"thumbnails":[{"url":"https://example.invalid/72.png"}]}}}]}}}}}],"videoOffsetTimeMsec":"1500"}}"#,
        "\n",
        r#"{"replayChatItemAction":{"actions":[{"addChatItemAction":{"item":{"liveChatTextMessageRenderer":{"id":"m2","message":{"runs":[{"text":"带样式","bold":true}]}}}}}],"videoOffsetTimeMsec":"2500"}}"#,
    );

    #[test]
    fn reads_offset_as_milliseconds() {
        let parsed = parse(SAMPLE, Path::new("chat.json")).unwrap();
        assert_eq!(parsed.pack.messages.len(), 2);
        assert_eq!(parsed.pack.messages[0].at_ms, 1500);
        assert!((parsed.pack.messages[0].start_seconds() - 1.5).abs() < f64::EPSILON);
        assert_eq!(parsed.pack.messages[1].at_ms, 2500);
    }

    #[test]
    fn converts_text_runs_and_keeps_style() {
        let parsed = parse(SAMPLE, Path::new("chat.json")).unwrap();
        assert!(matches!(
            &parsed.pack.messages[1].runs[0],
            Run::Text { text, bold: true, .. } if text == "带样式"
        ));
    }

    #[test]
    fn records_emoji_url_by_id() {
        let parsed = parse(SAMPLE, Path::new("chat.json")).unwrap();
        assert_eq!(
            parsed.icons.get("✨").map(String::as_str),
            Some("https://example.invalid/72.png")
        );
        assert!(matches!(&parsed.pack.messages[0].runs[1], Run::Emoji { id } if id == "✨"));
    }

    #[test]
    fn skips_lines_without_a_message() {
        let text = concat!(
            r#"{"replayChatItemAction":{"actions":[{"addChatItemAction":{"item":{"liveChatPaidStickerRenderer":{"id":"s1"}}}}],"videoOffsetTimeMsec":"0"}}"#,
            "\n",
        );
        let parsed = parse(text, Path::new("chat.json")).unwrap();
        assert!(parsed.pack.messages.is_empty());
        assert!(parsed.icons.is_empty());
    }

    #[test]
    fn reports_the_line_of_a_malformed_message() {
        let text = "{\"replayChatItemAction\":\n";
        let err = parse(text, Path::new("bad.json")).unwrap_err();
        assert!(format!("{err}").contains("第 1 行"));
    }
}
