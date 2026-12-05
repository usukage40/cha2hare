use std::io;
use std::path::PathBuf;

/// why: 外部工具的失败要能被上层按语义分支，缺工具、版本不足与进程崩溃不能混成一句报错。
#[derive(Debug)]
pub enum Error {
    NotFound {
        tool: String,
    },
    Unsupported {
        tool: String,
        target: String,
    },
    Version {
        tool: String,
        required: String,
        found: String,
    },
    Capability {
        tool: String,
        detail: String,
    },
    Process {
        program: String,
        status: String,
        stderr: String,
    },
    Spawn {
        path: PathBuf,
        source: io::Error,
    },
    Io {
        path: PathBuf,
        source: io::Error,
    },
    Probe(String),
    Download {
        url: String,
        detail: String,
    },
    Checksum {
        url: String,
        expected: String,
        actual: String,
    },
    Archive {
        path: PathBuf,
        detail: String,
    },
    /// why: 安装中途被别的进程改过状态时要能重试，与参数错误分开报。
    Locked {
        path: PathBuf,
    },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound { tool } => {
                write!(f, "找不到 {tool}，请指定路径或用 --install-tools 安装")
            }
            Self::Unsupported { tool, target } => {
                write!(f, "没有为 {target} 提供 {tool} 的安装包")
            }
            Self::Version {
                tool,
                required,
                found,
            } => write!(f, "{tool} 版本过低，需要 {required}，当前 {found}"),
            Self::Capability { tool, detail } => write!(f, "{tool} 缺少所需能力: {detail}"),
            Self::Process {
                program,
                status,
                stderr,
            } => write!(f, "{program} 退出异常({status}): {stderr}"),
            Self::Spawn { path, source } => write!(f, "无法启动 {}: {source}", path.display()),
            Self::Io { path, source } => write!(f, "读写 {} 失败: {source}", path.display()),
            Self::Probe(message) => write!(f, "媒体探测失败: {message}"),
            Self::Download { url, detail } => write!(f, "下载 {url} 失败: {detail}"),
            Self::Checksum {
                url,
                expected,
                actual,
            } => write!(f, "{url} 校验不符，期望 {expected}，实际 {actual}"),
            Self::Archive { path, detail } => {
                write!(f, "解包 {} 失败: {detail}", path.display())
            }
            Self::Locked { path } => write!(f, "{} 被另一个进程占用", path.display()),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spawn { source, .. } | Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl Error {
    pub fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    pub fn archive(path: impl Into<PathBuf>, detail: impl Into<String>) -> Self {
        Self::Archive {
            path: path.into(),
            detail: detail.into(),
        }
    }

    pub fn not_found(tool: impl Into<String>) -> Self {
        Self::NotFound { tool: tool.into() }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
