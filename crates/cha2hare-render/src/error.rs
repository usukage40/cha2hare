use cha2hare_core::Error as CoreError;
use std::io;
use std::path::PathBuf;

/// why: 合成失败只可能来自字体、帧缓冲与图片读写，错误变体据此收口。
#[derive(Debug)]
pub enum Error {
    Core(CoreError),
    Io {
        path: PathBuf,
        source: io::Error,
    },
    Image {
        path: PathBuf,
        source: image::ImageError,
    },
    FrameBuffer {
        expected: usize,
        actual: usize,
    },
    Internal(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Core(inner) => write!(f, "{inner}"),
            Self::Io { path, source } => write!(f, "读写 {} 失败: {source}", path.display()),
            Self::Image { path, source } => write!(f, "读写图片 {} 失败: {source}", path.display()),
            Self::FrameBuffer { expected, actual } => {
                write!(f, "帧缓冲 {actual} 字节与画面 {expected} 字节不一致")
            }
            Self::Internal(message) => write!(f, "渲染内部错误: {message}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Core(inner) => Some(inner),
            Self::Io { source, .. } => Some(source),
            Self::Image { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<CoreError> for Error {
    fn from(inner: CoreError) -> Self {
        Self::Core(inner)
    }
}

impl Error {
    pub fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    pub fn image(path: impl Into<PathBuf>, source: image::ImageError) -> Self {
        Self::Image {
            path: path.into(),
            source,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
