pub mod emoji;
pub mod message;
pub mod runs;

use crate::error::{Error, Result};
use emoji::EmojiPack;
use message::ChatMessage;
use std::fs;
use std::path::Path;

pub use runs::{RunSpan, split_runs};

#[derive(Debug, Clone)]
pub struct ChatPack {
    pub messages: Vec<ChatMessage>,
    pub emoji: EmojiPack,
}

impl ChatPack {
    /// why: 给出清单路径却不存在时报错，避免路径笔误被静默忽略。
    pub fn load(chats: &Path, manifest: Option<&Path>) -> Result<Self> {
        let messages = read_messages(chats)?;
        let emoji = match manifest {
            Some(path) => EmojiPack::load(path)?,
            None => EmojiPack::default(),
        };
        Ok(Self { messages, emoji })
    }

    pub fn len(&self) -> usize {
        self.messages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }
}

fn read_messages(path: &Path) -> Result<Vec<ChatMessage>> {
    let text = fs::read_to_string(path).map_err(|err| Error::io(path, err))?;
    let mut messages = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let message: ChatMessage =
            serde_json::from_str(line).map_err(|err| Error::json_at_line(path, number + 1, err))?;
        if !message.text().is_empty() {
            messages.push(message);
        }
    }
    Ok(messages)
}
