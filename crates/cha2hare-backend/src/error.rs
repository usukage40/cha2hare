use cha2hare_core::Error as CoreError;
use cha2hare_render::Error as RenderError;
use cha2hare_toolchain::Error as ToolError;
use std::io;
use std::path::PathBuf;

/// why: 后端是唯一会把三层失败同时暴露给界面的地方，变体按来源分，提示才能原样透出。
#[derive(Debug)]
pub enum Error {
    Core(CoreError),
    Render(RenderError),
    Tool(ToolError),
    Io {
        path: PathBuf,
        source: io::Error,
    },
    Usage(String),
    Source {
        kind: &'static str,
        detail: String,
    },
    Emoji {
        id: String,
        detail: String,
    },
    Json {
        path: PathBuf,
        line: usize,
        source: serde_json::Error,
    },
    OutOfRange {
        at: f64,
        duration: f64,
    },
    /// why: 时刻合法但解码器已无帧，与参数越界是两回事，提示要分开。
    NoFrame {
        at: f64,
    },
    Range {
        start: f64,
        end: f64,
    },
    Cancelled,
    Internal(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Core(inner) => write!(f, "{inner}"),
            Self::Render(inner) => write!(f, "{inner}"),
            Self::Tool(inner) => write!(f, "{inner}"),
            Self::Io { path, source } => write!(f, "读写 {} 失败: {source}", path.display()),
            Self::Usage(message) => f.write_str(message),
            Self::Source { kind, detail } => write!(f, "{kind} 源无法解析: {detail}"),
            Self::Emoji { id, detail } => write!(f, "表情 {id} 无法取得: {detail}"),
            Self::Json { path, line, source } => {
                write!(f, "解析 {} 第 {line} 行失败: {source}", path.display())
            }
            Self::OutOfRange { at, duration } => {
                write!(f, "时刻 {at:.3}s 超出视频范围 0..{duration:.3}s")
            }
            Self::NoFrame { at } => write!(
                f,
                "时刻 {at:.3}s 处解码器没有输出帧，请改用更靠前的时刻或确认视频完整"
            ),
            Self::Range { start, end } => write!(
                f,
                "片段区间 {start:.3}s..{end:.3}s 非法，要求 0 <= start < end"
            ),
            Self::Cancelled => f.write_str("任务已取消"),
            Self::Internal(message) => write!(f, "后端内部错误: {message}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Core(inner) => Some(inner),
            Self::Render(inner) => Some(inner),
            Self::Tool(inner) => Some(inner),
            Self::Io { source, .. } => Some(source),
            Self::Json { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<CoreError> for Error {
    fn from(inner: CoreError) -> Self {
        Self::Core(inner)
    }
}

impl From<RenderError> for Error {
    fn from(inner: RenderError) -> Self {
        Self::Render(inner)
    }
}

impl From<ToolError> for Error {
    fn from(inner: ToolError) -> Self {
        Self::Tool(inner)
    }
}

impl Error {
    pub fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    pub fn json_at_line(path: impl Into<PathBuf>, line: usize, source: serde_json::Error) -> Self {
        Self::Json {
            path: path.into(),
            line,
            source,
        }
    }

    pub fn cancelled() -> Self {
        Self::Cancelled
    }
}

pub type Result<T> = std::result::Result<T, Error>;
