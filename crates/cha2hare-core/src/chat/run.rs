use serde::{Deserialize, Serialize};

/// why: 上游一条消息本来就是run序列，core只消费它，不再从纯文本反推表情。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Run {
    Text {
        #[serde(rename = "v")]
        text: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        bold: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        italics: bool,
    },
    Emoji {
        id: String,
    },
}

impl Run {
    /// why: 是否显示由run自身决定，空文本run不该占位，也不该连累整条消息被判空。
    pub fn is_visible(&self) -> bool {
        match self {
            Self::Text { text, .. } => !text.trim().is_empty(),
            Self::Emoji { .. } => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Run;

    fn run(json: &str) -> Run {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn reads_text_run_with_optional_style() {
        let plain = run(r#"{"t":"text","v":"你好"}"#);
        let styled = run(r#"{"t":"text","v":"你好","bold":true,"italics":true}"#);
        assert!(plain.is_visible());
        assert!(matches!(
            styled,
            Run::Text {
                bold: true,
                italics: true,
                ..
            }
        ));
    }

    #[test]
    fn treats_blank_text_as_invisible() {
        assert!(!run(r#"{"t":"text","v":"  "}"#).is_visible());
    }
}
