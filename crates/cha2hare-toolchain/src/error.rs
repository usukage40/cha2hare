use std::io;
use std::path::PathBuf;

/// why: 需要登录态是用户自己能解决的一类失败，与进程崩溃分开报，前端才能附带取cookie的步骤。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignIn {
    BotCheck,
    Age,
    Members,
    Private,
    Generic,
}

impl SignIn {
    /// why: 各限制对账号的要求不同，用户据此判断手里的账号能不能通过。
    pub fn complaint(self) -> &'static str {
        match self {
            Self::BotCheck => "YouTube 判定这次请求来自机器人，匿名访问被拒绝",
            Self::Age => "该视频有年龄限制，需要已登录且通过年龄验证的账号",
            Self::Members => "该视频仅限频道会员，cookie 必须来自已加入会员的账号",
            Self::Private => "该视频是私有视频，cookie 必须来自有访问权限的账号",
            Self::Generic => "该视频需要登录态才能读取",
        }
    }
}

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
    /// why: 版本号够新才解得开签名脚本，要比版本号更有说服力的说法，让人知道该升级而不是查参数。
    Stale {
        tool: String,
        found: String,
        days: u32,
        limit: u32,
        path: PathBuf,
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
    SignIn {
        tool: String,
        reason: SignIn,
    },
    /// why: YouTube的JS挑战靠版本与运行时解决，补cookie没有用，必须与登录类失败分开引导。
    Challenge {
        tool: String,
        detail: String,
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
                write!(f, "找不到 {tool}，请安装或指定它的路径")
            }
            Self::Unsupported { tool, target } => {
                write!(f, "没有为 {target} 提供 {tool} 的安装包")
            }
            Self::Version {
                tool,
                required,
                found,
            } => write!(f, "{tool} 版本过低，需要 {required}，当前 {found}"),
            Self::Stale {
                tool,
                found,
                days,
                limit,
                path,
            } => write!(
                f,
                "{tool} {found} ({}) 已发布 {days} 天，超过 {limit} 天的上限。存在无法通过 Youtube 验证的可能性；请升级到最新版。",
                path.display()
            ),
            Self::Capability { tool, detail } => write!(f, "{tool} 缺少所需能力: {detail}"),
            Self::Process {
                program,
                status,
                stderr,
            } => write!(f, "{program} 退出异常({status}): {stderr}"),
            Self::SignIn { tool, reason } => {
                write!(f, "{tool} 需要登录态: {}", reason.complaint())
            }
            Self::Challenge { tool, detail } => {
                write!(f, "{tool} 没能解开 YouTube 的 JS 挑战: {detail}")
            }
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
