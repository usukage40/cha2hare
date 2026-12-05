use std::fmt;

/// why: 图形入口的失败源只有窗口创建，独立类型让调用方不必依赖gpui的错误类型。
#[derive(Debug)]
pub enum Error {
    OpenWindow(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OpenWindow(message) => write!(f, "打开窗口失败: {message}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
