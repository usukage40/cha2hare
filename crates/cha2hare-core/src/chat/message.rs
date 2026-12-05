use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct ChatMessage {
    #[serde(default, deserialize_with = "flexible_string")]
    pub message_zh: Option<String>,
    #[serde(default, deserialize_with = "flexible_string")]
    pub text_zh: Option<String>,
    #[serde(default, deserialize_with = "flexible_string")]
    pub message: Option<String>,
    #[serde(default, deserialize_with = "flexible_string")]
    pub text: Option<String>,
    #[serde(default, deserialize_with = "flexible_string")]
    pub message_ja: Option<String>,
    #[serde(default, deserialize_with = "flexible_millis")]
    pub offset_ms: Option<i64>,
    #[serde(default, deserialize_with = "flexible_string")]
    pub author: Option<String>,
    #[serde(default, deserialize_with = "flexible_amount")]
    pub amount: Option<f64>,
}

impl ChatMessage {
    pub fn text(&self) -> String {
        let candidates = [
            self.message_zh.as_deref(),
            self.text_zh.as_deref(),
            self.message.as_deref(),
            self.text.as_deref(),
            self.message_ja.as_deref(),
        ];
        candidates
            .into_iter()
            .flatten()
            .map(str::trim)
            .find(|text| !text.is_empty())
            .map(str::to_owned)
            .unwrap_or_default()
    }

    pub fn start_seconds(&self) -> f64 {
        self.offset_ms.unwrap_or(0) as f64 / 1000.0
    }
}

fn flexible_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| match value {
        serde_json::Value::String(text) => Some(text),
        _ => None,
    }))
}

fn flexible_millis<'de, D>(deserializer: D) -> Result<Option<i64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| match value {
        serde_json::Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|seconds| seconds as i64)),
        serde_json::Value::String(text) => text.trim().parse::<f64>().ok().map(|v| v as i64),
        _ => None,
    }))
}

fn flexible_amount<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| match value {
        serde_json::Value::Number(number) => number.as_f64(),
        serde_json::Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    }))
}

#[cfg(test)]
mod tests {
    use super::ChatMessage;

    fn message(json: &str) -> ChatMessage {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn prefers_translated_text() {
        let m = message(r#"{"message_ja":"a","message":"b","message_zh":"c"}"#);
        assert_eq!(m.text(), "c");
    }

    #[test]
    fn falls_back_to_original_when_translation_blank() {
        let m = message(r#"{"message_zh":"  ","message":"b"}"#);
        assert_eq!(m.text(), "b");
    }

    #[test]
    fn returns_empty_without_any_text() {
        let m = message(r#"{"author":"x"}"#);
        assert!(m.text().is_empty());
    }

    #[test]
    fn keeps_negative_offset() {
        let m = message(r#"{"text":"x","offset_ms":-500}"#);
        assert!((m.start_seconds() + 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn falls_back_when_translation_is_not_a_string() {
        let m = message(r#"{"message_zh":123,"message":"回退"}"#);
        assert_eq!(m.text(), "回退");
    }

    #[test]
    fn accepts_fractional_offset() {
        let m = message(r#"{"text":"x","offset_ms":1500.5}"#);
        assert!((m.start_seconds() - 1.5).abs() < 1e-9);
    }

    #[test]
    fn tolerates_non_numeric_amount() {
        let m = message(r#"{"text":"x","amount":"¥100"}"#);
        assert_eq!(m.amount, None);
        let numeric = message(r#"{"text":"x","amount":"12.5"}"#);
        assert_eq!(numeric.amount, Some(12.5));
    }

    #[test]
    fn tolerates_nested_text_field() {
        let m = message(r#"{"message_zh":{"a":1},"text":"原文"}"#);
        assert_eq!(m.text(), "原文");
    }
}
