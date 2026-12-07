use crate::chat::run::Run;
use serde::{Deserialize, Serialize};

/// why: 字段对应外部导出的规范化JSONL，core只认这一种形态，其余转换由调用方完成。
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChatMessage {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub at_ms: i64,
    #[serde(default)]
    pub runs: Vec<Run>,
}

impl ChatMessage {
    pub fn start_seconds(&self) -> f64 {
        self.at_ms as f64 / 1000.0
    }

    /// why: 可显示内容由run决定，空文本run既不算内容也不该让整条消息消失。
    pub fn has_content(&self) -> bool {
        self.runs.iter().any(Run::is_visible)
    }
}

#[cfg(test)]
mod tests {
    use super::ChatMessage;

    fn message(json: &str) -> ChatMessage {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn converts_millis_to_seconds() {
        let m = message(r#"{"at_ms":1500,"runs":[]}"#);
        assert!((m.start_seconds() - 1.5).abs() < f64::EPSILON);
    }

    #[test]
    fn defaults_missing_fields() {
        let m = message(r#"{"at_ms":0}"#);
        assert!(m.runs.is_empty());
        assert!(m.id.is_empty());
        assert!(!m.has_content());
    }
}
