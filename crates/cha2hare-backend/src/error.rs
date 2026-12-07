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
    /// why: 直播状态不满足抓取条件时用户要看到当前是什么状态，不能只说失败。
    Live {
        status: String,
        detail: String,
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
            Self::Live { status, detail } => write!(f, "直播状态 {status}: {detail}"),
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

    pub fn live(status: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::Live {
            status: status.into(),
            detail: detail.into(),
        }
    }

    /// why: 脚本调用方要按类别分支，只靠stderr正则判断太脆，因此给每类失败一个稳定退出码。
    pub fn code(&self) -> u8 {
        match self {
            Self::Usage(_) => 2,
            Self::Live { .. } => 3,
            Self::Tool(_) => 4,
            Self::Io { .. } | Self::Source { .. } | Self::Json { .. } => 5,
            Self::OutOfRange { .. } | Self::Range { .. } | Self::NoFrame { .. } => 6,
            Self::Cancelled => 130,
            Self::Core(_) | Self::Render(_) | Self::Emoji { .. } | Self::Internal(_) => 1,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn gives_documented_error_kinds_a_distinct_code() {
        assert_eq!(Error::Usage(String::from("参数不对")).code(), 2);
        assert_eq!(Error::live("is_live", "还没结束").code(), 3);
        assert_eq!(
            Error::Tool(cha2hare_toolchain::Error::not_found("ffmpeg")).code(),
            4
        );
        assert_eq!(Error::cancelled().code(), 130);
        assert_eq!(Error::Internal(String::from("x")).code(), 1);
    }

    #[test]
    fn every_code_stays_in_the_exit_status_range() {
        let errors = [
            Error::Usage(String::from("x")),
            Error::live("was_live", "x"),
            Error::cancelled(),
        ];
        assert!(
            errors
                .iter()
                .all(|error| error.code() > 0 && error.code() < 255)
        );
    }
}
