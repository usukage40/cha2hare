pub mod message;
pub mod run;

use crate::error::{Error, Result};
use message::ChatMessage;
use std::path::Path;

pub use run::Run;

/// why: 一份清单只承载消息序列，表情识别与图源都已随run一同抵达，无需额外清单。
#[derive(Debug, Clone, Default)]
pub struct ChatPack {
    pub messages: Vec<ChatMessage>,
}

impl ChatPack {
    /// why: 解析与读文件分开，core只认内存文本，读文件与路径提示由调用方负责。
    pub fn parse(text: &str, origin: &Path) -> Result<Self> {
        let mut messages = Vec::new();
        for (number, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let message: ChatMessage = serde_json::from_str(line)
                .map_err(|err| Error::json_at_line(origin, number + 1, err))?;
            messages.push(message);
        }
        Ok(Self { messages })
    }
}
