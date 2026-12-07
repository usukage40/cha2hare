use std::cmp::Ordering;
use std::fmt;

// why: 一天按UTC切分，只用来算工具发版距今多少天，不受本地时区影响也不会跨日跳变。
const SECONDS_PER_DAY: u64 = 86_400;

/// why: yt-dlp用发布日期当版本号，靠日期算新旧比维护一张最低版本表更不容易过期。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    days: i64,
}

impl Date {
    /// why: 只认`YYYY.MM.DD`三段数字，`9.1`这类功能版本号不该被当成日期。
    pub fn parse(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        let trimmed = trimmed.strip_prefix(['v', 'V']).unwrap_or(trimmed);
        let mut parts = trimmed.split('.');
        let year: i64 = parts.next()?.parse().ok()?;
        let month: u32 = parts.next()?.parse().ok()?;
        let day: u32 = parts.next()?.parse().ok()?;
        if parts.next().is_some() || !(1970..=2999).contains(&year) || !(1..=12).contains(&month) {
            return None;
        }
        if !(1..=31).contains(&day) {
            return None;
        }
        Some(Self {
            days: days_from_civil(year, month, day),
        })
    }

    pub fn today() -> Self {
        let days = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| (elapsed.as_secs() / SECONDS_PER_DAY) as i64)
            .unwrap_or_default();
        Self { days }
    }

    /// why: 时钟回拨时算出负数，这里夹到0，避免把未来的版本号说成已过期。
    pub fn gone_days(self, today: Self) -> u32 {
        u32::try_from(today.days - self.days).unwrap_or_default()
    }
}

// why: 公历转天数用Howard Hinnant的算法，纯整数运算，不引入日期库。
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let shifted_month = (i64::from(month) + 9) % 12;
    let day_of_year = (153 * shifted_month + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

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

    /// why: 版本号本身是发布日期时才能算出龄期，其余工具返回None，检查项据此跳过。
    pub fn as_date(&self) -> Option<Date> {
        Date::parse(&self.text)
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
    use super::{Date, Version};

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

    // why: 用两个已知历元的日期锁定天数换算，避免闰年或月份边界把龄期算歪。
    #[test]
    fn converts_calendar_dates_to_day_numbers() {
        let epoch = Date::parse("1970.01.01").unwrap();
        let later = Date::parse("2026.03.17").unwrap();
        assert_eq!(epoch.gone_days(later), 20_529);

        let leap = Date::parse("2024.02.28").unwrap();
        let march = Date::parse("2024.03.01").unwrap();
        assert_eq!(leap.gone_days(march), 2);
    }

    #[test]
    fn only_three_part_versions_look_like_dates() {
        assert!(Date::parse("2026.03.17").is_some());
        assert!(Date::parse("v2026.03.17").is_some());
        assert!(Date::parse("9.1").is_none());
        assert!(Date::parse("22.14.0").is_none());
        assert!(Date::parse("2026.13.01").is_none());
        assert!(Date::parse("2026.03.17.1").is_none());
    }

    #[test]
    fn never_reports_a_negative_age_when_the_clock_goes_back() {
        let future = Date::parse("2030.01.01").unwrap();
        let today = Date::parse("2026.03.17").unwrap();
        assert_eq!(future.gone_days(today), 0);
    }

    #[test]
    fn a_version_with_a_date_skeleton_can_report_its_age() {
        let dated = Version::parse("2026.03.17").unwrap();
        assert!(dated.as_date().is_some());
        assert!(Version::parse("9.1").unwrap().as_date().is_none());
    }
}
