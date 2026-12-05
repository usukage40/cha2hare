pub mod args;

use crate::error::{Error, Result};
use crate::exec;
use std::path::Path;

/// why: 下载参数随版本漂移，构造集中成纯函数后才能用快照测试盯住命令行。
#[derive(Debug, Clone)]
pub struct Download {
    pub url: String,
    pub output: std::path::PathBuf,
    pub format: Option<String>,
    /// why: YouTube的签名求解要外部JS运行时，未指定时交给yt-dlp自己挑。
    pub js_runtime: Option<String>,
    pub ffmpeg: Option<std::path::PathBuf>,
    pub cookies: Option<std::path::PathBuf>,
}

impl Download {
    pub fn new(url: impl Into<String>, output: impl Into<std::path::PathBuf>) -> Self {
        Self {
            url: url.into(),
            output: output.into(),
            format: None,
            js_runtime: None,
            ffmpeg: None,
            cookies: None,
        }
    }
}

pub fn run(ytdlp: &Path, request: &Download) -> Result<String> {
    let args = args::build(request);
    let out = exec::capture(ytdlp, &args)?;
    out.into_message("yt-dlp")
}

/// why: 站点可用性随版本变化，跑之前先确认这个yt-dlp认得当前命令行。
pub fn supports(ytdlp: &Path, flag: &str) -> Result<bool> {
    let args = vec![String::from("--help")];
    let out = exec::capture(ytdlp, &args)?;
    let help = out.into_message("yt-dlp")?;
    Ok(help.contains(flag))
}

pub fn version(ytdlp: &Path) -> Result<crate::version::Version> {
    crate::locate::version(ytdlp, crate::tool::Tool::YtDlp)
}

pub fn missing_runtime(runtime: &str) -> Error {
    Error::Capability {
        tool: String::from("yt-dlp"),
        detail: format!("需要 {runtime} 才能解析 YouTube 的播放器脚本"),
    }
}
