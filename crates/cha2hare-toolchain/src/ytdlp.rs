pub mod args;
mod login;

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
    /// why: 直接读浏览器数据库省掉导出文件这一步，取值形如`firefox`或`chrome:Profile 1`。
    pub cookies_from_browser: Option<String>,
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
    into_message(out)
}

/// why: 判定直播状态要先读元数据，这一趟不落盘，失败时给出yt-dlp自己的说法。
pub fn probe(ytdlp: &Path, url: &str, options: &Options) -> Result<Video> {
    let out = exec::capture(ytdlp, &args::probe(url, options))?;
    let text = into_message(out)?;
    let object =
        object_block(&text).ok_or_else(|| Error::Probe(String::from("yt-dlp 没有输出元数据")))?;
    serde_json::from_str(object)
        .map_err(|err| Error::Probe(format!("yt-dlp 元数据无法解析: {err}")))
}

// why: `--print #j`输出的是缩进过的多行JSON，按行取会只剩一个左括号，必须把整块花括号抽出来。
fn object_block(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, ch) in text[start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[start..=start + offset]);
                }
            }
            _ => {}
        }
    }
    None
}

/// why: 只有成品文件真的落盘才算抓取成功，yt-dlp在无聊天回放时退出码依旧是0。
pub fn chat(ytdlp: &Path, request: &ChatLog) -> Result<PathBuf> {
    let out = exec::capture(ytdlp, &args::chat(request))?;
    into_message(out)?;
    require_log(request)
}

// why: 抓取要边下边报进度，失败时stderr由Pipe保留，这里只负责把可照办的失败换成对应提示。
fn explain(status: &str, stderr: &str) -> Error {
    if login::challenge_failed(stderr) {
        return Error::Challenge {
            tool: String::from("yt-dlp"),
            detail: String::from("签名脚本没能求解，通常是yt-dlp版本过旧或缺少JS运行时"),
        };
    }
    match login::classify(stderr) {
        Some(reason) => Error::SignIn {
            tool: String::from("yt-dlp"),
            reason,
        },
        None => Error::Process {
            program: String::from("yt-dlp"),
            status: status.to_owned(),
            stderr: stderr.to_owned(),
        },
    }
}

// why: 所有yt-dlp调用都要把登录限制归成一类，只在成功路径分支上放一处，调用处不必各写一遍。
fn into_message(out: exec::Captured) -> Result<String> {
    match out.into_message("yt-dlp") {
        Ok(text) => Ok(text),
        Err(Error::Process { status, stderr, .. }) => Err(explain(&status, &stderr)),
        Err(other) => Err(other),
    }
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
        match self.pipe.finish("yt-dlp") {
            Ok(_) => require_log(&self.request),
            Err(Error::Process { status, stderr, .. }) => Err(explain(&status, &stderr)),
            Err(other) => Err(other),
        }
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
            cookies_from_browser: Some(String::from("firefox")),
        });
        assert_eq!(request.options.js_runtime.as_deref(), Some("node"));
        assert_eq!(request.options.cookies, Some(PathBuf::from("cookies.txt")));
        assert_eq!(
            request.options.cookies_from_browser.as_deref(),
            Some("firefox")
        );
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

    // why: `--print #j`实测是缩进多行，这里用同样的形状确认整块被抽出来反序列化成功。
    #[test]
    fn lifts_a_pretty_printed_projection_out_of_the_stream() {
        let text = concat!(
            "{\n    \"live_status\": \"was_live\",\n    \"id\": \"abc\",\n",
            "    \"title\": \"含 } 与 { 的标题\",\n    \"was_live\": true\n}\n",
        );
        let video: Video = serde_json::from_str(super::object_block(text).unwrap()).unwrap();
        assert_eq!(video.id, "abc");
        assert_eq!(video.title, "含 } 与 { 的标题");
        assert_eq!(video.was_live, Some(true));
    }

    #[test]
    fn ignores_leading_noise_before_the_projection() {
        let text = "WARNING: 无关提示\n{\n  \"id\": \"abc\"\n}\n";
        let video: Video = serde_json::from_str(super::object_block(text).unwrap()).unwrap();
        assert_eq!(video.id, "abc");
    }

    #[test]
    fn reports_nothing_when_the_projection_never_closes() {
        assert!(super::object_block("WARNING: 没有元数据\n").is_none());
        assert!(super::object_block("{\"id\": \"abc\"").is_none());
    }
}
