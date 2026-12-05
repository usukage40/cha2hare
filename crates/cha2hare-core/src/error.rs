use std::io;
use std::path::PathBuf;

/// why: 解析与布局不需要ffmpeg，独立成变体后core不必声明视频相关的失败。
#[derive(Debug)]
pub enum Error {
    Io {
        path: PathBuf,
        source: io::Error,
    },
    Json {
        path: PathBuf,
        line: Option<usize>,
        source: serde_json::Error,
    },
    Config(String),
    Font {
        path: PathBuf,
        reason: String,
    },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "读写 {} 失败: {source}", path.display()),
            Self::Json {
                path,
                line: Some(line),
                source,
            } => write!(f, "解析 {} 第 {line} 行失败: {source}", path.display()),
            Self::Json {
                path,
                line: None,
                source,
            } => write!(f, "解析 {} 失败: {source}", path.display()),
            Self::Config(message) => write!(f, "参数不合法: {message}"),
            Self::Font { path, reason } => write!(f, "字体 {} 无法解析: {reason}", path.display()),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Json { source, .. } => Some(source),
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

    pub fn json(path: impl Into<PathBuf>, source: serde_json::Error) -> Self {
        Self::Json {
            path: path.into(),
            line: None,
            source,
        }
    }

    pub fn json_at_line(path: impl Into<PathBuf>, line: usize, source: serde_json::Error) -> Self {
        Self::Json {
            path: path.into(),
            line: Some(line),
            source,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
