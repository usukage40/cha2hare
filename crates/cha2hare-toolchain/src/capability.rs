use crate::error::{Error, Result};
use crate::exec;
use crate::tool::Tool;
use crate::version::Version;
use std::path::Path;

/// why: 版本下限与滤镜依赖是使用方的前置条件，放在工具层判定，调用处不再各写一遍。
#[derive(Debug, Clone, Default)]
pub struct Requirement {
    pub min: Option<Version>,
    pub libass: bool,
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
        })
    }

    pub fn libass(mut self) -> Self {
        self.libass = true;
        self
    }
}

#[derive(Debug, Clone)]
pub struct Capability {
    pub version: Version,
    pub libass: bool,
}

impl Capability {
    pub fn inspect(path: &Path, tool: Tool) -> Result<Self> {
        let version = super::locate::version(path, tool)?;
        let libass = match tool {
            Tool::Ffmpeg => has_libass(path)?,
            _ => false,
        };
        Ok(Self { version, libass })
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
        Ok(())
    }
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
