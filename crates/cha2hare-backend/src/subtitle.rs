use crate::error::{Error, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// why: 片段内的字幕要先把绝对时间轴平移到0，否则ffmpeg在片段起点会找不到任何对白。
#[derive(Debug)]
pub struct SegmentSubtitle {
    path: PathBuf,
}

impl SegmentSubtitle {
    /// why: 平移后的字幕落在临时目录，用完即删，避免每渲染一次就在用户目录留下垃圾。
    pub fn prepare(source: &Path, start: f64, end: f64) -> Result<Self> {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("cha2hare-sub-{}-{seq}.ass", std::process::id()));
        segment_ass(source, &path, start, end)?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for SegmentSubtitle {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// why: 字幕只按ASS解析，SRT会在解码阶段才被libass拒绝，开跑前按格式拦下。
pub fn validate(source: &Path) -> Result<()> {
    let text = fs::read_to_string(source).map_err(|err| Error::io(source, err))?;
    if text.contains("[Script Info]") || text.contains("[Events]") {
        return Ok(());
    }
    Err(Error::Usage(format!(
        "字幕只支持ASS格式，{}里没有[Script Info]或[Events]",
        source.display()
    )))
}

pub fn parse_time(value: &str) -> Option<f64> {
    let text = value.trim();
    let (hours, rest) = take_number(text)?;
    let rest = rest.strip_prefix(':')?;
    let (minutes, rest) = take_exact_digits(rest, 2)?;
    let rest = rest.strip_prefix(':')?;
    let (seconds, rest) = take_exact_digits(rest, 2)?;
    let rest = rest.strip_prefix('.')?;
    let (centis, _) = take_exact_digits(rest, 2)?;
    Some(
        hours as f64 * 3600.0
            + f64::from(minutes) * 60.0
            + f64::from(seconds)
            + f64::from(centis) / 100.0,
    )
}

pub fn fmt_time(seconds: f64) -> String {
    let centis = (seconds.max(0.0) * 100.0).round() as u64;
    let hours = centis / 360_000;
    let minutes = (centis % 360_000) / 6_000;
    let secs = (centis % 6_000) as f64 / 100.0;
    format!("{hours}:{minutes:02}:{secs:05.2}")
}

pub fn segment_ass(source: &Path, destination: &Path, start: f64, end: f64) -> Result<()> {
    let text = fs::read_to_string(source).map_err(|err| Error::io(source, err))?;
    let mut out = String::with_capacity(text.len());
    let mut in_events = false;
    for line in text.split_inclusive('\n') {
        if line.starts_with("[Events]") {
            in_events = true;
            out.push_str(line);
            continue;
        }
        if in_events && line.starts_with("Dialogue:") {
            if let Some(shifted) = shift_dialogue(line, start, end) {
                out.push_str(&shifted);
            }
            continue;
        }
        out.push_str(line);
    }
    fs::write(destination, out).map_err(|err| Error::io(destination, err))
}

fn shift_dialogue(line: &str, start: f64, end: f64) -> Option<String> {
    let trimmed = line.trim_end_matches(['\n', '\r']);
    let ending = &line[trimmed.len()..];
    let mut parts = trimmed.splitn(10, ',');
    let mut head: Vec<&str> = parts.by_ref().take(9).collect();
    let Some(rest) = parts.next() else {
        return Some(line.to_owned());
    };
    if head.len() < 9 {
        return Some(line.to_owned());
    }
    let (Some(begin), Some(finish)) = (parse_time(head[1]), parse_time(head[2])) else {
        return Some(line.to_owned());
    };
    if finish <= start || begin >= end {
        return None;
    }
    let shifted_begin = fmt_time(begin - start);
    let shifted_finish = fmt_time(finish.min(end) - start);
    head[1] = &shifted_begin;
    head[2] = &shifted_finish;
    Some(format!("{},{}", head.join(","), rest) + ending)
}

fn take_number(text: &str) -> Option<(u64, &str)> {
    let count = text.bytes().take_while(u8::is_ascii_digit).count();
    if count == 0 {
        return None;
    }
    let value = text[..count].parse::<u64>().ok()?;
    Some((value, &text[count..]))
}

fn take_exact_digits(text: &str, count: usize) -> Option<(u32, &str)> {
    let bytes = text.as_bytes().get(..count)?;
    if !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let (head, tail) = text.split_at(count);
    Some((head.parse::<u32>().ok()?, tail))
}

#[cfg(test)]
mod tests {
    use super::{fmt_time, parse_time, segment_ass, validate};
    use std::fs;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cha2hare-ass-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    const SAMPLE: &str = "[Script Info]\nTitle: t\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:03.50,Default,,0,0,0,,早\nDialogue: 0,0:00:00.50,0:00:01.20,Default,,0,0,0,,跨入\nDialogue: 0,0:00:02.80,0:00:09.00,Default,,0,0,0,,跨出\nDialogue: 0,0:00:10.00,0:00:12.00,Default,,0,0,0,,区间外\nDialogue: 0,0:00:02.00,0:00:02.50,Default,,0,0,0,,含逗号,还有第二个,第三段\nComment: 0,0:00:02.00,0:00:03.00,Default,,0,0,0,,注释行保留\n";

    #[test]
    fn parses_centisecond_timestamps() {
        assert_eq!(parse_time("0:00:01.00"), Some(1.0));
        assert_eq!(parse_time("1:02:03.45"), Some(3723.45));
        assert_eq!(parse_time(" 0:00:00.10 "), Some(0.1));
    }

    #[test]
    fn rejects_malformed_timestamps() {
        assert_eq!(parse_time("1:2:03.45"), None);
        assert_eq!(parse_time("0:00:03"), None);
        assert_eq!(parse_time("abc"), None);
        assert_eq!(parse_time(""), None);
    }

    #[test]
    fn rejects_non_ascii_timestamps_without_panicking() {
        assert_eq!(parse_time("0:ああ:00.00"), None);
        assert_eq!(parse_time("0:00:ああ.00"), None);
        assert_eq!(parse_time("0:00:00.あ"), None);
    }

    #[test]
    fn formats_with_hundredths() {
        assert_eq!(fmt_time(0.0), "0:00:00.00");
        assert_eq!(fmt_time(1.5), "0:00:01.50");
        assert_eq!(fmt_time(3723.45), "1:02:03.45");
        assert_eq!(fmt_time(-2.0), "0:00:00.00");
    }

    #[test]
    fn carries_over_rounded_centiseconds() {
        assert_eq!(fmt_time(59.999), "0:01:00.00");
        assert_eq!(fmt_time(3599.999), "1:00:00.00");
        assert_eq!(fmt_time(59.995), "0:01:00.00");
    }

    #[test]
    fn round_trips_every_centisecond_step() {
        for step in 0..=360_000 {
            let seconds = step as f64 / 100.0;
            let formatted = fmt_time(seconds);
            let parsed = parse_time(&formatted).unwrap_or_else(|| panic!("{formatted}"));
            assert!((parsed - seconds).abs() < 1e-9, "{formatted} -> {parsed}");
        }
    }

    #[test]
    fn shifts_clips_and_drops_dialogues() {
        let dir = scratch("segment");
        let src = dir.join("in.ass");
        let dst = dir.join("out.ass");
        fs::write(&src, SAMPLE).unwrap();
        segment_ass(&src, &dst, 2.0, 4.0).unwrap();
        let out = fs::read_to_string(&dst).unwrap();
        assert!(out.contains("0,0:00:00.00,0:00:01.50,Default,,0,0,0,,早"));
        assert!(out.contains("0,0:00:00.80,0:00:02.00,Default,,0,0,0,,跨出"));
        assert!(out.contains("0,0:00:00.00,0:00:00.50,Default,,0,0,0,,含逗号,还有第二个,第三段"));
        assert!(!out.contains("跨入"));
        assert!(!out.contains("区间外"));
    }

    #[test]
    fn keeps_headers_and_comments() {
        let dir = scratch("headers");
        let src = dir.join("in.ass");
        let dst = dir.join("out.ass");
        fs::write(&src, SAMPLE).unwrap();
        segment_ass(&src, &dst, 2.0, 4.0).unwrap();
        let out = fs::read_to_string(&dst).unwrap();
        assert!(out.starts_with("[Script Info]\nTitle: t\n[Events]\n"));
        assert!(out.contains("Comment: 0,0:00:02.00,0:00:03.00,Default,,0,0,0,,注释行保留"));
    }

    #[test]
    fn keeps_dialogue_before_events_untouched() {
        let dir = scratch("before");
        let src = dir.join("in.ass");
        let dst = dir.join("out.ass");
        fs::write(
            &src,
            "Dialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,早\n[Events]\n",
        )
        .unwrap();
        segment_ass(&src, &dst, 2.0, 4.0).unwrap();
        let out = fs::read_to_string(&dst).unwrap();
        assert!(out.contains("0:00:01.00,0:00:02.00"));
    }

    #[test]
    fn accepts_an_ass_track() {
        let dir = scratch("accept-ass");
        let path = dir.join("in.ass");
        fs::write(&path, SAMPLE).unwrap();
        assert!(validate(&path).is_ok());
    }

    #[test]
    fn rejects_a_subtitle_that_is_not_ass() {
        let dir = scratch("reject-srt");
        let path = dir.join("in.srt");
        fs::write(&path, "1\n00:00:01,000 --> 00:00:02,000\n早\n").unwrap();
        assert!(matches!(
            validate(&path),
            Err(crate::error::Error::Usage(_))
        ));
    }
}
