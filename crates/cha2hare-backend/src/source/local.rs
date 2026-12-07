use crate::error::Result;
use cha2hare_core::ChatPack;
use std::path::Path;

/// why: 本地导出已经是core认识的run序列，读文件与行号提示交给ChatPack自己完成。
pub fn parse(text: &str, origin: &Path) -> Result<ChatPack> {
    Ok(ChatPack::parse(text, origin)?)
}

#[cfg(test)]
mod tests {
    use super::parse;
    use cha2hare_core::Run;
    use std::path::Path;

    #[test]
    fn keeps_run_order_and_timing() {
        let text = "{\"id\":\"a\",\"at_ms\":1500,\"runs\":[{\"t\":\"text\",\"v\":\"早\"}]}\n";
        let pack = parse(text, Path::new("local.jsonl")).unwrap();
        assert_eq!(pack.messages.len(), 1);
        assert_eq!(pack.messages[0].id, "a");
        assert!((pack.messages[0].start_seconds() - 1.5).abs() < f64::EPSILON);
        assert!(matches!(&pack.messages[0].runs[0], Run::Text { text, .. } if text == "早"));
    }

    #[test]
    fn reports_the_failing_line() {
        let text = "{\"at_ms\":0,\"runs\":[]}\n{\"at_ms\":\n";
        let err = parse(text, Path::new("bad.jsonl")).unwrap_err();
        assert!(format!("{err}").contains("第 2 行"));
    }
}
