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

    /// why: 一行一条是core与外部导出的共同契约，写出时补回换行；序列化失败仍要指向具体行。
    pub fn to_jsonl(&self, origin: &Path) -> Result<String> {
        let mut out = String::new();
        for (number, message) in self.messages.iter().enumerate() {
            let line = serde_json::to_string(message)
                .map_err(|err| Error::json_at_line(origin, number + 1, err))?;
            out.push_str(&line);
            out.push('\n');
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::ChatPack;
    use std::path::Path;

    const SAMPLE: &str = concat!(
        r#"{"id":"a","at_ms":0,"runs":[{"t":"text","v":"早"}]}"#,
        "\n",
        r#"{"at_ms":1500,"runs":[{"t":"emoji","id":"smile"}]}"#,
        "\n",
    );

    #[test]
    fn writes_back_the_same_lines_it_reads() {
        let pack = ChatPack::parse(SAMPLE, Path::new("danmaku.jsonl")).unwrap();
        let text = pack.to_jsonl(Path::new("danmaku.jsonl")).unwrap();
        assert_eq!(text, SAMPLE);
    }

    #[test]
    fn round_trips_a_pack_through_jsonl() {
        let pack = ChatPack::parse(SAMPLE, Path::new("danmaku.jsonl")).unwrap();
        let text = pack.to_jsonl(Path::new("danmaku.jsonl")).unwrap();
        let again = ChatPack::parse(&text, Path::new("danmaku.jsonl")).unwrap();
        assert_eq!(again.messages.len(), pack.messages.len());
        assert_eq!(again.messages[1].at_ms, 1500);
    }

    #[test]
    fn omits_optional_style_flags_when_false() {
        let pack = ChatPack::parse(
            r#"{"at_ms":0,"runs":[{"t":"text","v":"早","bold":false}]}"#,
            Path::new("danmaku.jsonl"),
        )
        .unwrap();
        let text = pack.to_jsonl(Path::new("danmaku.jsonl")).unwrap();
        assert_eq!(
            text,
            "{\"at_ms\":0,\"runs\":[{\"t\":\"text\",\"v\":\"早\"}]}\n"
        );
    }

    #[test]
    fn empty_pack_writes_nothing() {
        assert_eq!(
            ChatPack::default()
                .to_jsonl(Path::new("danmaku.jsonl"))
                .unwrap(),
            ""
        );
    }
}
