use crate::exec;
use crate::tool::Tool;
use crate::version::Version;

/// why: 安装进度要能驱动GUI进度条，事件粒度按阶段划分，调用方不必猜测百分比从哪来。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Resolving,
    Downloading { received: u64, total: Option<u64> },
    Verifying,
    Extracting,
    Activating,
}

impl Progress {
    pub fn fraction(self) -> Option<f64> {
        match self {
            Self::Downloading {
                received,
                total: Some(total),
            } if total > 0 => Some(received as f64 / total as f64),
            _ => None,
        }
    }
}

/// why: 版本探测要跑一次子进程，四个工具的输出格式各不相同，各自在这里收口。
pub fn version(path: &std::path::Path, tool: Tool) -> crate::Result<Version> {
    let out = exec::capture(path, &[String::from(tool.args_version())])?;
    let text = out.into_message(tool.name())?;
    let line = text.lines().next().unwrap_or_default();
    Version::from_line(line).ok_or_else(|| crate::Error::Capability {
        tool: tool.to_string(),
        detail: format!("无法解析版本输出: {line}"),
    })
}
