use cha2hare_toolchain::Error as ToolError;
use std::io;
use std::path::PathBuf;

/// why: 渲染失败要么来自工具链，要么来自帧缓冲与区间校验，分开承载才能让CLI原样透出工具层提示。
#[derive(Debug)]
pub enum Error {
    Core(cha2hare_core::Error),
    Tool(ToolError),
    Io {
        path: PathBuf,
        source: io::Error,
    },
    FrameBuffer {
        expected: usize,
        actual: usize,
    },
    OutputSize {
        width: u32,
        height: u32,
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
    Internal(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Core(inner) => write!(f, "{inner}"),
            Self::Tool(inner) => write!(f, "{inner}"),
            Self::Io { path, source } => write!(f, "读写 {} 失败: {source}", path.display()),
            Self::FrameBuffer { expected, actual } => {
                write!(f, "帧缓冲 {actual} 字节与画面 {expected} 字节不一致")
            }
            Self::OutputSize { width, height } => write!(
                f,
                "输出尺寸 {width}x{height} 不是偶数，yuv420p 无法编码，请改用其他像素格式"
            ),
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
            Self::Internal(message) => write!(f, "渲染内部错误: {message}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Core(inner) => Some(inner),
            Self::Tool(inner) => Some(inner),
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<cha2hare_core::Error> for Error {
    fn from(inner: cha2hare_core::Error) -> Self {
        Self::Core(inner)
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
}

pub type Result<T> = std::result::Result<T, Error>;
