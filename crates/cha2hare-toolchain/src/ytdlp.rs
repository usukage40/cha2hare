pub mod args;

use crate::error::{Error, Result};
use crate::exec;
use serde::Deserialize;
use std::path::{Path, PathBuf};

// why: 聊天回放由yt-dlp按字幕规则补名，模板与成品名在此定死，调用方只管读回同一个路径。
const CHAT_TEMPLATE: &str = "chat";
const CHAT_LOG: &str = "chat.live_chat.json";

// why: 元数据只挑与判定和几何有关的字段，投影成一行JSON，上游加字段不会打断解析。
const PROBE_TEMPLATE: &str = "%(.{live_status,was_live,id,title,duration,width,height,fps})#j";

/// why: YouTube的登录态与JS运行时对探测、抓取、下载三件事都生效，参数收成一组一起走。
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// why: 签名求解要用外部JS运行时，未指定时交给yt-dlp自己挑。
    pub js_runtime: Option<String>,
    pub cookies: Option<PathBuf>,
}

/// why: 下载参数随版本漂移，构造集中成纯函数后才能用快照测试盯住命令行。
#[derive(Debug, Clone)]
pub struct Download {
    pub url: String,
    pub output: PathBuf,
    pub format: Option<String>,
    pub ffmpeg: Option<PathBuf>,
    pub options: Options,
}

impl Download {
    pub fn new(url: impl Into<String>, output: impl Into<PathBuf>) -> Self {
        Self {
            url: url.into(),
            output: output.into(),
            format: None,
            ffmpeg: None,
            options: Options::default(),
        }
    }

    pub fn with_options(mut self, options: Options) -> Self {
        self.options = options;
        self
    }
}

/// why: 聊天回放落在调用方给的目录里，一次抓取只产出一个文件，不必猜yt-dlp的命名规则。
#[derive(Debug, Clone)]
pub struct ChatLog {
    pub url: String,
    pub dir: PathBuf,
    pub options: Options,
}

impl ChatLog {
    pub fn new(url: impl Into<String>, dir: impl Into<PathBuf>) -> Self {
        Self {
            url: url.into(),
            dir: dir.into(),
            options: Options::default(),
        }
    }

    pub fn with_options(mut self, options: Options) -> Self {
        self.options = options;
        self
    }

    /// why: 输出模板不能带扩展名，否则yt-dlp会替换掉它再补live_chat.json，成品名就对不上。
    pub fn template(&self) -> PathBuf {
        self.dir.join(CHAT_TEMPLATE)
    }

    pub fn log(&self) -> PathBuf {
        self.dir.join(CHAT_LOG)
    }
}

/// why: 已结束直播的元数据，状态决定能不能抓聊天回放，时长与尺寸可给渲染兜底。
#[derive(Debug, Clone, Deserialize)]
pub struct Video {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub live_status: Option<String>,
    #[serde(default)]
    pub was_live: Option<bool>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub fps: Option<f64>,
}

pub fn run(ytdlp: &Path, request: &Download) -> Result<String> {
    let args = args::build(request);
    let out = exec::capture(ytdlp, &args)?;
    out.into_message("yt-dlp")
}

/// why: 判定直播状态要先读元数据，这一趟不落盘，失败时给出yt-dlp自己的说法。
pub fn probe(ytdlp: &Path, url: &str, options: &Options) -> Result<Video> {
    let out = exec::capture(ytdlp, &args::probe(url, options))?;
    let text = out.into_message("yt-dlp")?;
    let line = text
        .lines()
        .rev()
        .find(|line| line.trim_start().starts_with('{'))
        .ok_or_else(|| Error::Probe(String::from("yt-dlp 没有输出元数据")))?;
    serde_json::from_str(line).map_err(|err| Error::Probe(format!("yt-dlp 元数据无法解析: {err}")))
}

/// why: 只有成品文件真的落盘才算抓取成功，yt-dlp在无聊天回放时退出码依旧是0。
pub fn chat(ytdlp: &Path, request: &ChatLog) -> Result<PathBuf> {
    exec::capture(ytdlp, &args::chat(request))?;
    require_log(request)
}

/// why: 直播回放常有数小时，调用方要能边下边报进度，为此把子进程留在手上轮询。
pub struct ChatRun {
    pipe: exec::Pipe,
    request: ChatLog,
}

impl ChatRun {
    pub fn start(ytdlp: &Path, request: &ChatLog) -> Result<Self> {
        std::fs::create_dir_all(&request.dir).map_err(|err| Error::io(&request.dir, err))?;
        let pipe = exec::Pipe::quiet(ytdlp, &args::chat(request))?;
        Ok(Self {
            pipe,
            request: request.clone(),
        })
    }

    pub fn log(&self) -> PathBuf {
        self.request.log()
    }

    /// why: yt-dlp把一个片段写完就追加到文件，字节数就是当前唯一可得的进度。
    pub fn written(&self) -> u64 {
        std::fs::metadata(self.log())
            .map(|meta| meta.len())
            .unwrap_or(0)
    }

    pub fn running(&mut self) -> bool {
        self.pipe.running()
    }

    pub fn finish(self) -> Result<PathBuf> {
        self.pipe.finish("yt-dlp")?;
        require_log(&self.request)
    }
}

// why: 抓取到场但没有聊天回放时，给出比找不到文件更有用的说法。
fn require_log(request: &ChatLog) -> Result<PathBuf> {
    let path = request.log();
    if path.is_file() {
        return Ok(path);
    }
    Err(Error::io(
        &path,
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "yt-dlp 没有写出聊天回放，可能该直播未开启聊天回放",
        ),
    ))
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

#[cfg(test)]
mod tests {
    use super::{ChatLog, Options, Video};
    use std::path::PathBuf;

    #[test]
    fn names_the_chat_log_inside_the_given_directory() {
        let request = ChatLog::new("https://example.invalid/v", PathBuf::from("/tmp/chat"));
        assert_eq!(
            request.log(),
            PathBuf::from("/tmp/chat/chat.live_chat.json")
        );
        assert_eq!(request.template(), PathBuf::from("/tmp/chat/chat"));
    }

    #[test]
    fn carries_network_options_when_configured() {
        let request = ChatLog::new("u", "/tmp/chat").with_options(Options {
            js_runtime: Some(String::from("node")),
            cookies: Some(PathBuf::from("cookies.txt")),
        });
        assert_eq!(request.options.js_runtime.as_deref(), Some("node"));
        assert_eq!(request.options.cookies, Some(PathBuf::from("cookies.txt")));
    }

    #[test]
    fn reads_a_probe_projection_without_optional_fields() {
        let video: Video =
            serde_json::from_str(r#"{"id":"abc","live_status":"was_live"}"#).unwrap();
        assert_eq!(video.id, "abc");
        assert!(video.duration.is_none());
        assert_eq!(video.was_live, None);
    }

    #[test]
    fn reads_duration_and_geometry_from_the_projection() {
        let video: Video = serde_json::from_str(
            r#"{"id":"abc","title":"回放","live_status":"was_live","was_live":true,"duration":3723.5,"width":1920,"height":1080,"fps":30}"#,
        )
        .unwrap();
        assert_eq!(video.title, "回放");
        assert_eq!(video.was_live, Some(true));
        assert_eq!(video.width, Some(1920));
        assert_eq!(video.duration, Some(3723.5));
    }
}
