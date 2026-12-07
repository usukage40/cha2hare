//! why: 上游聊天记录有多种导出形态，后端统一转成core认识的run序列，core因此不必感知来源。
pub mod catalog;
pub mod local;
pub mod youtube;

use crate::error::{Error, Result};
use cha2hare_core::ChatPack;
use std::collections::BTreeMap;
use std::path::Path;

/// why: 同一份聊天记录可能来自本地导出或抓取结果，先判形态再交给对应解析器，失败信息要指明来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Local,
    LiveChat,
}

impl Kind {
    /// why: 只按内容特征识别，不看扩展名，抓取结果常被直接存成.json。
    pub fn detect(text: &str) -> Self {
        for line in text.lines().take(8) {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if line.contains("replayChatItemAction") || line.contains("liveChatTextMessageRenderer")
            {
                return Self::LiveChat;
            }
        }
        Self::Local
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Local => "本地聊天记录",
            Self::LiveChat => "YouTube直播回放",
        }
    }
}

/// why: 直播回放的emoji只带id，图标地址在解析时旁挂出来，取图交给缓存层。
#[derive(Debug, Clone, Default)]
pub struct Loaded {
    pub pack: ChatPack,
    pub icons: BTreeMap<String, String>,
}

pub fn load(path: &Path) -> Result<Loaded> {
    let text = std::fs::read_to_string(path).map_err(|err| Error::io(path, err))?;
    load_text(&text, path)
}

pub fn load_text(text: &str, origin: &Path) -> Result<Loaded> {
    match Kind::detect(text) {
        Kind::Local => Ok(Loaded {
            pack: local::parse(text, origin)?,
            icons: BTreeMap::new(),
        }),
        Kind::LiveChat => {
            let parsed = youtube::parse(text, origin)?;
            Ok(Loaded {
                pack: parsed.pack,
                icons: parsed.icons,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, load_text};
    use std::path::Path;

    #[test]
    fn detects_local_jsonl() {
        let text = "{\"at_ms\":0,\"runs\":[{\"t\":\"text\",\"v\":\"早\"}]}\n";
        assert_eq!(Kind::detect(text), Kind::Local);
    }

    #[test]
    fn detects_live_chat_replay() {
        let text = "{\"replayChatItemAction\":{\"actions\":[],\"videoOffsetTimeMsec\":\"0\"}}\n";
        assert_eq!(Kind::detect(text), Kind::LiveChat);
    }

    #[test]
    fn ignores_leading_blank_lines_when_detecting() {
        let text = "\n\n{\"replayChatItemAction\":{\"actions\":[]}}\n";
        assert_eq!(Kind::detect(text), Kind::LiveChat);
    }

    #[test]
    fn labels_each_source_in_chinese() {
        assert_eq!(Kind::Local.label(), "本地聊天记录");
        assert_eq!(Kind::LiveChat.label(), "YouTube直播回放");
    }

    #[test]
    fn local_source_carries_no_icons() {
        let text = "{\"at_ms\":0,\"runs\":[{\"t\":\"text\",\"v\":\"早\"}]}\n";
        let loaded = load_text(text, Path::new("local.jsonl")).unwrap();
        assert_eq!(loaded.pack.messages.len(), 1);
        assert!(loaded.icons.is_empty());
    }
}
