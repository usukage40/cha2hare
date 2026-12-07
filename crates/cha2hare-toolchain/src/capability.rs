use crate::error::{Error, Result};
use crate::exec;
use crate::tool::Tool;
use crate::version::{Date, Version};
use std::path::{Path, PathBuf};

/// why: 版本下限与滤镜依赖是使用方的前置条件，放在工具层判定，调用处不再各写一遍。
#[derive(Debug, Clone, Default)]
pub struct Requirement {
    pub min: Option<Version>,
    pub libass: bool,
    /// why: YouTube的签名脚本随发版更新，只有按日期表达的新鲜度要求能挡住过旧的版本。
    pub max_age_days: Option<u32>,
}

impl Requirement {
    pub fn at_least(min: &str) -> Result<Self> {
        let parsed = Version::parse(min).ok_or_else(|| Error::Capability {
            tool: String::from("version"),
            detail: format!("无法解析版本下限 {min}"),
        })?;
        Ok(Self {
            min: Some(parsed),
            libass: false,
            max_age_days: None,
        })
    }

    pub fn libass(mut self) -> Self {
        self.libass = true;
        self
    }

    pub fn within_days(mut self, days: u32) -> Self {
        self.max_age_days = Some(days);
        self
    }
}

#[derive(Debug, Clone)]
pub struct Capability {
    pub version: Version,
    pub libass: bool,
    /// why: 提示里要指出是哪一份二进制，用户才知道该替换托管目录里的还是PATH上的。
    pub path: PathBuf,
}

impl Capability {
    pub fn inspect(path: &Path, tool: Tool) -> Result<Self> {
        let version = super::locate::version(path, tool)?;
        let libass = match tool {
            Tool::Ffmpeg => has_libass(path)?,
            _ => false,
        };
        Ok(Self {
            version,
            libass,
            path: path.to_path_buf(),
        })
    }

    /// why: libass只对会烧录字幕的ffmpeg有意义，对node这类工具提这条要求是误报。
    pub fn enforce(&self, requirement: &Requirement, tool: Tool) -> Result<()> {
        if let Some(min) = requirement.min.as_ref()
            && !self.version.at_least(min)
        {
            return Err(Error::Version {
                tool: tool.to_string(),
                required: min.to_string(),
                found: self.version.to_string(),
            });
        }
        if requirement.libass && tool == Tool::Ffmpeg && !self.libass {
            return Err(Error::Capability {
                tool: tool.to_string(),
                detail: String::from("没有编译 libass，无法烧录字幕"),
            });
        }
        if let Some(max_age) = requirement.max_age_days {
            self.enforce_freshness(tool, max_age)?;
        }
        Ok(())
    }

    // why: 只有版本号本身是发布日期的工具才判龄期，其余工具跳过，避免把`9.1`误读成1991年。
    fn enforce_freshness(&self, tool: Tool, max_age: u32) -> Result<()> {
        match freshness(&self.version, &self.path, tool, max_age) {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }
}

/// why: 龄期判定只写一处，自检的截断版提示与命令行的完整提示才不会给出不同结论。
pub fn freshness(version: &Version, path: &Path, tool: Tool, max_age: u32) -> Option<Error> {
    let released = version.as_date()?;
    let gone = released.gone_days(Date::today());
    if gone <= max_age {
        return None;
    }
    Some(Error::Stale {
        tool: tool.to_string(),
        found: version.to_string(),
        days: gone,
        limit: max_age,
        path: path.to_path_buf(),
    })
}

/// why: libass是编译期开关，缺了只在使用时才炸，提前列出滤镜能把失败挪到开跑之前。
pub fn has_libass(path: &Path) -> Result<bool> {
    let args = vec![String::from("-hide_banner"), String::from("-filters")];
    let out = exec::capture(path, &args)?;
    let listing = out.into_message("ffmpeg")?;
    Ok(listing.lines().any(|line| {
        matches!(
            line.split_whitespace().nth(1),
            Some("ass" | "subtitles" | "subtitles@")
        )
    }))
}

pub fn libass_missing(path: &Path) -> Error {
    Error::Capability {
        tool: String::from("ffmpeg"),
        detail: format!(
            "{} 没有编译 libass，无法烧录字幕；请换用带 --enable-libass 的 ffmpeg",
            path.display()
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::{Capability, Requirement};
    use crate::tool::Tool;
    use crate::version::Version;

    fn ytdlp(version: &str) -> Capability {
        Capability {
            version: Version::parse(version).unwrap(),
            libass: false,
            path: std::path::PathBuf::from("/opt/bin/yt-dlp"),
        }
    }

    // why: 用与今天相距极远的日期代替真实时钟，判定结果不会随运行日期漂移。
    #[test]
    fn accepts_a_dated_version_inside_the_window() {
        let fresh = Capability {
            version: Version::parse("2999.01.01").unwrap(),
            libass: false,
            path: std::path::PathBuf::from("/opt/bin/yt-dlp"),
        };
        assert!(
            fresh
                .enforce(&Requirement::default().within_days(180), Tool::YtDlp)
                .is_ok()
        );
    }

    #[test]
    fn rejects_a_dated_version_older_than_the_window() {
        let err = ytdlp("2000.01.01")
            .enforce(&Requirement::default().within_days(180), Tool::YtDlp)
            .unwrap_err();
        let text = format!("{err}");
        assert!(text.contains("2000.01.01"), "{text}");
        assert!(text.contains("请升级"), "{text}");
    }

    // why: ffmpeg的9.1不是日期，若不跳过就会把版本号当成1991年而误报过期。
    #[test]
    fn skips_tools_whose_version_is_not_a_date() {
        assert!(
            ytdlp("9.1")
                .enforce(&Requirement::default().within_days(1), Tool::Ffmpeg)
                .is_ok()
        );
    }

    #[test]
    fn leaves_freshness_alone_when_no_window_is_asked_for() {
        assert!(
            ytdlp("2000.01.01")
                .enforce(&Requirement::default(), Tool::YtDlp)
                .is_ok()
        );
    }
}
