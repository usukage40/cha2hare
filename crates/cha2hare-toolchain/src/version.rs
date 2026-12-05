use std::cmp::Ordering;
use std::fmt;

/// why: 工具版本号是点分数字，但不是严格的semver，自己解析才能容忍`9.1`、`v22.14.0`与`6.0-essentials`这类写法。
#[derive(Debug, Clone)]
pub struct Version {
    text: String,
    parts: Vec<u64>,
}

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        let head = trimmed
            .strip_prefix(['v', 'V'])
            .unwrap_or(trimmed)
            .split(['-', '+', ' ', '\t'])
            .next()
            .filter(|head| !head.is_empty())?;
        let mut parts = Vec::new();
        for piece in head.split('.') {
            parts.push(piece.parse::<u64>().ok()?);
        }
        Some(Self {
            text: String::from(head),
            parts,
        })
    }

    /// why: 首行常带前缀，`ffmpeg version 9.1 Copyright...` 只取第一个能解析成版本词的片段。
    pub fn from_line(line: &str) -> Option<Self> {
        line.split_whitespace()
            .filter(|word| word.chars().any(|ch| ch.is_ascii_digit()))
            .find_map(Self::parse)
    }

    pub fn as_string(&self) -> String {
        self.text.clone()
    }

    pub fn at_least(&self, other: &Self) -> bool {
        self.parts >= other.parts
    }
}

impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.parts == other.parts
    }
}

impl Eq for Version {}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.parts.cmp(&other.parts)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::Version;

    #[test]
    fn parses_dotted_numbers() {
        assert_eq!(Version::parse("9.1").unwrap().as_string(), "9.1");
        assert_eq!(Version::parse(" 6.0 ").unwrap().as_string(), "6.0");
        assert_eq!(
            Version::parse("2026.03.17").unwrap().as_string(),
            "2026.03.17"
        );
    }

    #[test]
    fn strips_prefixes_and_suffixes() {
        assert_eq!(Version::parse("6.0-essentials").unwrap().as_string(), "6.0");
        assert_eq!(Version::parse("v22.14.0").unwrap().as_string(), "22.14.0");
    }

    #[test]
    fn rejects_non_versions() {
        assert!(Version::parse("version").is_none());
        assert!(Version::parse("").is_none());
        assert!(Version::parse("1:2.3").is_none());
    }

    #[test]
    fn orders_numerically_not_lexically() {
        let older = Version::parse("9.1").unwrap();
        let newer = Version::parse("10.0").unwrap();
        assert!(newer.at_least(&older));
        assert!(!older.at_least(&newer));
    }

    #[test]
    fn compares_by_number_not_spelling() {
        assert_eq!(
            Version::parse("6.0").unwrap(),
            Version::parse("6.00").unwrap()
        );
    }

    #[test]
    fn extracts_from_tool_banners() {
        let ffmpeg = "ffmpeg version 9.1 Copyright (c) 2000-2026 the FFmpeg developers";
        assert_eq!(Version::from_line(ffmpeg).unwrap().as_string(), "9.1");
        assert_eq!(
            Version::from_line("v22.14.0").unwrap().as_string(),
            "22.14.0"
        );
        assert_eq!(
            Version::from_line("2026.03.17").unwrap().as_string(),
            "2026.03.17"
        );
    }
}
