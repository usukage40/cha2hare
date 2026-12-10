#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        reason = "测试中失败应立即 panic"
    )
)]

use serde_json::Value;
use std::path::{Path, PathBuf};

const PLACEHOLDER_CHANNEL: &str = "UC_000000000000000000000";

const YOUTUBE_EMOJI_CHANNEL: &str = "UCkszU2WH9gy1mb0dV-11UJg";

const IDENTIFYING_KEYS: [&str; 7] = [
    "authorName",
    "authorPhoto",
    "authorBadges",
    "authorExternalChannelId",
    "channelId",
    "videoId",
    "ownerChannelName",
];

fn fixtures() -> [PathBuf; 2] {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/fixtures");
    [dir.join("live_chat.jsonl"), dir.join("danmaku_real.jsonl")]
}

fn channel_of(text: &str) -> Option<&str> {
    let (channel, rest) = text.split_once('/')?;
    let shaped = channel.len() == 24
        && channel.starts_with("UC")
        && !rest.is_empty()
        && channel
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    shaped.then_some(channel)
}

fn inspect(value: &Value, file: &Path, line: usize) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                assert!(
                    !IDENTIFYING_KEYS.contains(&key.as_str()),
                    "{} 第 {line} 行带着身份字段 {key}",
                    file.display()
                );
                if key == "params"
                    && let Some(text) = child.as_str()
                {
                    assert!(
                        text.is_empty(),
                        "{} 第 {line} 行的 params 还留着来源标识",
                        file.display()
                    );
                }
                inspect(child, file, line);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| inspect(item, file, line)),
        Value::String(text) => {
            let Some(channel) = channel_of(text) else {
                return;
            };
            assert!(
                channel == PLACEHOLDER_CHANNEL || channel == YOUTUBE_EMOJI_CHANNEL,
                "{} 第 {line} 行出现真实频道 ID {channel}",
                file.display()
            );
        }
        _ => {}
    }
}

#[test]
fn fixtures_carry_no_source_identifiers() {
    let mut emoji_runs = 0;
    for path in fixtures() {
        let text = std::fs::read_to_string(&path).unwrap();
        for (index, line) in text.lines().enumerate() {
            inspect(&serde_json::from_str(line).unwrap(), &path, index + 1);
        }
        emoji_runs += text.matches(PLACEHOLDER_CHANNEL).count();
    }
    assert!(emoji_runs > 0, "样本里应当保留占位前缀的emoji run");
}
