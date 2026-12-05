//! why: 方括号键名限长且不含换行，防止正文里相隔很远的两个括号被误当成表情。
use crate::chat::emoji::EmojiPack;

const MAX_KEY_LEN: usize = 40;

#[derive(Debug, Clone, PartialEq)]
pub enum RunSpan {
    Text(String),
    Icon(String),
}

pub fn split_runs(text: &str, pack: &EmojiPack) -> Vec<RunSpan> {
    let mut spans: Vec<RunSpan> = Vec::new();
    let mut cursor = 0;
    let mut index = 0;
    while let Some(open) = text[index..].find('[') {
        let start = index + open;
        let Some(close) = closing_bracket(text, start + 1) else {
            index = start + 1;
            continue;
        };
        let key = &text[start + 1..close];
        match pack.icon(key) {
            Some(icon) => {
                push_text(&mut spans, &text[cursor..start]);
                spans.push(RunSpan::Icon(icon.to_owned()));
                cursor = close + 1;
                index = close + 1;
            }
            None => index = close + 1,
        }
    }
    push_text(&mut spans, &text[cursor..]);
    spans
}

// why: 只在前瞻窗口内找右括号，长串未闭合的`[`才不会每遇到一个就扫到串尾。
fn closing_bracket(text: &str, from: usize) -> Option<usize> {
    for (offset, ch) in text[from..].char_indices().take(MAX_KEY_LEN + 1) {
        match ch {
            ']' if offset > 0 => return Some(from + offset),
            ']' | '\n' => return None,
            _ => {}
        }
    }
    None
}

fn push_text(spans: &mut Vec<RunSpan>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(RunSpan::Text(last)) = spans.last_mut() {
        last.push_str(text);
        return;
    }
    spans.push(RunSpan::Text(text.to_owned()));
}

#[cfg(test)]
mod tests {
    use super::{RunSpan, split_runs};
    use crate::chat::emoji::EmojiPack;
    use std::fs;
    use std::path::PathBuf;

    fn pack() -> EmojiPack {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
        EmojiPack::load(&root.join("emoji.json")).unwrap()
    }

    fn temp_pack() -> EmojiPack {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("cha2hare-runs-{}-{seq}", std::process::id()));
        fs::create_dir_all(dir.join("emoji")).unwrap();
        fs::write(
            dir.join("emoji.json"),
            r#"{"items":[{"key":"笑","icon":"1.png"},{"key":"怒","icon":"2.png"}]}"#,
        )
        .unwrap();
        EmojiPack::load(&dir.join("emoji.json")).unwrap()
    }

    #[test]
    fn keeps_plain_text_whole() {
        let spans = split_runs("你好世界", &temp_pack());
        assert_eq!(spans, vec![RunSpan::Text("你好世界".into())]);
    }

    #[test]
    fn splits_known_and_unknown_tokens() {
        let spans = split_runs("哈[笑]哈[未知]", &temp_pack());
        assert_eq!(
            spans,
            vec![
                RunSpan::Text("哈".into()),
                RunSpan::Icon("1.png".into()),
                RunSpan::Text("哈[未知]".into()),
            ]
        );
    }

    #[test]
    fn merges_adjacent_text_around_unknown_token() {
        let spans = split_runs("a[未知]b[未知2]c", &temp_pack());
        assert_eq!(spans, vec![RunSpan::Text("a[未知]b[未知2]c".into())]);
    }

    #[test]
    fn ignores_overlong_and_newline_keys() {
        let long = format!("[{}]", "x".repeat(41));
        let text = format!("a{long}b[c\nd]e");
        let spans = split_runs(&text, &temp_pack());
        assert_eq!(spans.len(), 1);
    }

    #[test]
    fn empty_pack_keeps_everything_textual() {
        let spans = split_runs("[笑]", &EmojiPack::default());
        assert_eq!(spans, vec![RunSpan::Text("[笑]".into())]);
    }

    #[test]
    fn handles_unclosed_bracket() {
        let spans = split_runs("abc[笑", &temp_pack());
        assert_eq!(spans, vec![RunSpan::Text("abc[笑".into())]);
    }

    #[test]
    fn handles_long_run_of_unclosed_brackets() {
        let text = "[".repeat(200_000);
        let spans = split_runs(&text, &temp_pack());
        assert_eq!(spans, vec![RunSpan::Text(text)]);
    }

    #[test]
    fn handles_many_empty_brackets() {
        let text = "[]".repeat(100_000);
        let spans = split_runs(&text, &temp_pack());
        assert_eq!(spans, vec![RunSpan::Text(text)]);
    }

    #[test]
    fn reads_pack_from_fixture() {
        let pack = pack();
        assert_eq!(pack.len(), 2);
        assert_eq!(pack.icon("笑"), Some("smile.png"));
        assert!(pack.icons_dir().ends_with("emoji"));
    }
}
