use std::path::PathBuf;

/// why: 解析与布局不需要ffmpeg，独立成变体后core不必声明视频相关的失败。
#[derive(Debug)]
pub enum Error {
    Json {
        path: PathBuf,
        line: usize,
        source: serde_json::Error,
    },
    Font {
        reason: String,
    },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json { path, line, source } => {
                write!(f, "解析 {} 第 {line} 行失败: {source}", path.display())
            }
            Self::Font { reason } => write!(f, "字体无法解析: {reason}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl Error {
    pub fn json_at_line(path: impl Into<PathBuf>, line: usize, source: serde_json::Error) -> Self {
        Self::Json {
            path: path.into(),
            line,
            source,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
