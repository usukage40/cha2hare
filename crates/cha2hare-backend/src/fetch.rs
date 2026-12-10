//! why: 直播回放要先把聊天记录抓成本地文件，再转成core认识的JSONL，两步共用同一套解析。
use crate::cache::{Cache, Fetcher, Http};
use crate::error::{Error, Result};
use crate::source;
use cha2hare_toolchain::{ChatLog, ChatRun, Options, Spec, Tool, Toolchain, Video};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

// why: yt-dlp把片段追加写盘，轮询间隔只要够看，太密只会白耗CPU。
const POLL: Duration = Duration::from_millis(500);

// why: 缓存文件统一叫`.img`，清单要还原真实扩展名才能被按名查找的表情目录直接命中。
const SIGNATURES: [(&[u8], &str); 4] = [
    (b"\x89PNG\r\n\x1a\n", "png"),
    (b"GIF8", "gif"),
    (b"\xff\xd8\xff", "jpg"),
    (b"RIFF", "webp"),
];

/// why: 状态决定能不能抓，三种非回放状态各有各的说法，不能合并成一句失败。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Live {
    WasLive,
    IsLive,
    Upcoming,
    PostLive,
    NotLive,
}

impl Live {
    pub fn parse(status: &str) -> Self {
        match status {
            "was_live" => Self::WasLive,
            "is_live" => Self::IsLive,
            "is_upcoming" => Self::Upcoming,
            "post_live" => Self::PostLive,
            _ => Self::NotLive,
        }
    }

    /// why: 只有已结束且回放已就绪的直播才有聊天记录可抓。
    pub fn harvestable(self) -> bool {
        matches!(self, Self::WasLive)
    }

    /// why: 只有回放可抓，其余状态各给一句能照着办的说法。
    pub fn complaint(self) -> &'static str {
        match self {
            Self::WasLive => "直播已结束，可以抓取聊天回放",
            Self::IsLive => "直播仍在进行，结束后再抓取",
            Self::Upcoming => "直播尚未开始",
            Self::PostLive => "直播已结束但回放尚未处理完，稍后重试",
            Self::NotLive => "不是直播视频，没有聊天回放",
        }
    }
}

/// why: 抓取前的判定结果，先给一次确认机会，不必为了看一眼状态就落盘。
#[derive(Debug, Clone)]
pub struct Pending {
    pub video: Video,
    pub live: Live,
}

impl Pending {
    pub fn status(&self) -> &str {
        self.video.live_status.as_deref().unwrap_or("unknown")
    }
}

/// why: 一次抓取的成品，调用方要能直接报告条数、表情数与文件位置。
#[derive(Debug, Clone)]
pub struct Harvest {
    pub pending: Pending,
    pub danmaku: PathBuf,
    pub raw: PathBuf,
    pub messages: usize,
    pub icons: usize,
}

/// why: 抓取参数随调用场景变化，收成一个结构，命令行与将来的界面都能各自填。
#[derive(Debug, Clone, Default)]
pub struct Request {
    pub url: String,
    pub output: PathBuf,
    pub dir: PathBuf,
    pub options: Options,
}

/// why: 抓取分三步，前端只需把每一步映射成提示。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Checking,
    Confirmed,
    Downloading,
}

/// why: 成品名与命令行的`--output`缺省值保持一致，图形界面不必另造一套。
pub const DANMAKU_FILE: &str = "danmaku.jsonl";

/// why: 界面只需要一次调用就能跑完判定、确认、下载，步骤与进度都由回调带出去。
pub fn collect(url: &str, dir: &Path, on_stage: &mut dyn FnMut(Stage)) -> Result<Harvest> {
    if dir.as_os_str().is_empty() {
        return Err(Error::Usage(String::from("缺少保存目录")));
    }
    let tools = Toolchain::resolve(&Spec::default())?;
    (on_stage)(Stage::Checking);
    let pending = inspect(&tools, url, &Options::default())?;
    if !pending.live.harvestable() {
        return Err(Error::live(pending.status(), pending.live.complaint()));
    }
    (on_stage)(Stage::Confirmed);
    let request = Request {
        url: url.to_owned(),
        output: dir.join(DANMAKU_FILE),
        dir: dir.to_path_buf(),
        options: Options::default(),
    };
    harvest(&tools, &cache(), &http(), &pending, &request, &mut |_| {
        (on_stage)(Stage::Downloading)
    })
}

/// why: 界面开跑前就要显示ID，ID只从地址取，保证显示与实际抓取同源。
pub fn youtube_id(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let (authority, tail) = rest.split_once('/').unwrap_or((rest, ""));
    let host = authority
        .trim_start_matches("www.")
        .trim_start_matches("m.");
    if !(host == "youtu.be" || host == "youtube.com" || host.ends_with(".youtube.com")) {
        return None;
    }
    let (path, rest) = tail.split_once('?').unwrap_or((tail, ""));
    let query = rest.split('#').next().unwrap_or_default();
    if host == "youtu.be" {
        return path
            .split('/')
            .next()
            .filter(|id| valid_id(id))
            .map(str::to_owned);
    }
    if let Some(id) = query.split('&').find_map(|pair| pair.strip_prefix("v=")) {
        return valid_id(id).then(|| id.to_owned());
    }
    ["live/", "shorts/", "embed/", "v/"]
        .iter()
        .find_map(|prefix| {
            let id = path.strip_prefix(prefix)?.split('/').next()?;
            valid_id(id).then(|| id.to_owned())
        })
}

fn valid_id(id: &str) -> bool {
    id.len() == 11
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

// why: 表情清单沿用目录约定的emoji.json，渲染时按清单找图，抓取阶段就写齐。
#[derive(Debug, Serialize)]
struct Manifest {
    items: Vec<Item>,
}

#[derive(Debug, Serialize)]
struct Item {
    key: String,
    icon: String,
}

/// why: 只判状态不下载，给调用方在真正联网抓取前一次确认的机会。
pub fn inspect(tools: &Toolchain, url: &str, options: &Options) -> Result<Pending> {
    Ok(judge(probe(tools, url, options)?))
}

/// why: 下载、转换、落清单三步连做，中途任一步失败都不留下半成品JSONL。
pub fn harvest(
    tools: &Toolchain,
    cache: &Cache,
    fetch: &dyn Fetcher,
    pending: &Pending,
    request: &Request,
    on_progress: &mut dyn FnMut(&ChatRun),
) -> Result<Harvest> {
    if !pending.live.harvestable() {
        return Err(Error::live(pending.status(), pending.live.complaint()));
    }
    std::fs::create_dir_all(&request.dir).map_err(|err| Error::io(&request.dir, err))?;
    let raw = download(tools, request, on_progress)?;
    let loaded = source::load(&raw)?;
    let text = loaded.pack.to_jsonl(&raw)?;
    let icons = store_icons(cache, fetch, &request.dir, &loaded.icons)?;
    std::fs::write(&request.output, text).map_err(|err| Error::io(&request.output, err))?;
    Ok(Harvest {
        pending: pending.clone(),
        danmaku: request.output.clone(),
        raw,
        messages: loaded.pack.messages.len(),
        icons,
    })
}

// why: 抓取可能跑上几十分钟，调用方靠回调决定要不要继续等。
fn download(
    tools: &Toolchain,
    request: &Request,
    on_progress: &mut dyn FnMut(&ChatRun),
) -> Result<PathBuf> {
    let chat = ChatLog::new(&request.url, &request.dir).with_options(request.options.clone());
    let mut run = ChatRun::start(tools.path(Tool::YtDlp)?, &chat)?;
    while run.running() {
        (on_progress)(&run);
        std::thread::sleep(POLL);
    }
    Ok(run.finish()?)
}

// why: 判定只读一次元数据，供上面两条路径共用，避免两处各写一套状态分支。
fn probe(tools: &Toolchain, url: &str, options: &Options) -> Result<Video> {
    if url.trim().is_empty() {
        return Err(Error::Usage(String::from("缺少直播地址")));
    }
    Ok(cha2hare_toolchain::ytdlp::probe(
        tools.path(Tool::YtDlp)?,
        url,
        options,
    )?)
}

fn judge(video: Video) -> Pending {
    let status = video.live_status.clone().unwrap_or_default();
    Pending {
        video,
        live: Live::parse(&status),
    }
}

// why: 图标按id落盘并登记到emoji.json，渲染时清单优先于缓存，离线也能重放。
fn store_icons(
    cache: &Cache,
    fetch: &dyn Fetcher,
    dir: &Path,
    icons: &BTreeMap<String, String>,
) -> Result<usize> {
    if icons.is_empty() {
        return Ok(0);
    }
    let icons_dir = dir.join("emoji");
    std::fs::create_dir_all(&icons_dir).map_err(|err| Error::io(&icons_dir, err))?;
    let mut items = Vec::with_capacity(icons.len());
    for (id, url) in icons {
        let path = cache.require(id, url, fetch)?;
        let bytes = std::fs::read(&path).map_err(|err| Error::io(&path, err))?;
        let name = cha2hare_render::icon::safe_file_name(id, extension(&bytes));
        let destination = icons_dir.join(&name);
        std::fs::copy(&path, &destination).map_err(|err| Error::io(&destination, err))?;
        items.push(Item {
            key: id.clone(),
            icon: name,
        });
    }
    let manifest = dir.join("emoji.json");
    let count = items.len();
    let text = serde_json::to_string_pretty(&Manifest { items })
        .map_err(|err| Error::io(&manifest, std::io::Error::other(err)))?;
    std::fs::write(&manifest, text).map_err(|err| Error::io(&manifest, err))?;
    Ok(count)
}

// why: 缓存文件不带真实扩展名，清单里补回去，按名查找的表情目录才不必猜格式。
fn extension(bytes: &[u8]) -> &'static str {
    SIGNATURES
        .iter()
        .find(|(signature, _)| bytes.starts_with(signature))
        .map(|(_, extension)| *extension)
        .unwrap_or("img")
}

/// why: 缓存根缺省落在用户数据目录，测试与便携场景可以整体挪走。
pub fn cache() -> Cache {
    Cache::new(Cache::default_root().unwrap_or_else(|| PathBuf::from(".")))
}

/// why: 抓取只走公开地址，与渲染共用同一个Http实现，超时与体积上限一并继承。
pub fn http() -> Http {
    Http
}

#[cfg(test)]
mod tests {
    use super::{Live, extension, youtube_id};

    #[test]
    fn reads_the_id_from_every_watch_form() {
        for (url, expected) in [
            (
                "https://www.youtube.com/watch?v=T0TaUuzlRJk",
                Some("T0TaUuzlRJk"),
            ),
            (
                "https://www.youtube.com/watch?v=T0TaUuzlRJk&t=10s",
                Some("T0TaUuzlRJk"),
            ),
            (
                "https://m.youtube.com/watch?app=desktop&v=T0TaUuzlRJk",
                Some("T0TaUuzlRJk"),
            ),
            ("https://youtu.be/T0TaUuzlRJk", Some("T0TaUuzlRJk")),
            ("https://youtu.be/T0TaUuzlRJk?t=42", Some("T0TaUuzlRJk")),
            (
                "https://www.youtube.com/live/T0TaUuzlRJk",
                Some("T0TaUuzlRJk"),
            ),
            (
                "https://www.youtube.com/live/T0TaUuzlRJk?feature=share",
                Some("T0TaUuzlRJk"),
            ),
            (
                "https://www.youtube.com/shorts/T0TaUuzlRJk",
                Some("T0TaUuzlRJk"),
            ),
        ] {
            assert_eq!(youtube_id(url).as_deref(), expected, "{url}");
        }
    }

    #[test]
    fn refuses_addresses_that_carry_no_id() {
        for url in [
            "",
            "https://example.com/watch?v=T0TaUuzlRJk",
            "https://www.youtube.com/watch?v=short",
            "https://www.youtube.com/@channel",
            "https://youtu.be/",
        ] {
            assert_eq!(youtube_id(url), None, "{url}");
        }
    }

    #[test]
    fn reads_every_live_status_yt_dlp_reports() {
        for (status, expected) in [
            ("was_live", Live::WasLive),
            ("is_live", Live::IsLive),
            ("is_upcoming", Live::Upcoming),
            ("post_live", Live::PostLive),
            ("not_live", Live::NotLive),
            ("unknown", Live::NotLive),
        ] {
            assert_eq!(Live::parse(status), expected, "{status}");
        }
    }

    #[test]
    fn only_a_finished_live_is_harvestable() {
        assert!(Live::WasLive.harvestable());
        for live in [Live::IsLive, Live::Upcoming, Live::PostLive, Live::NotLive] {
            assert!(!live.harvestable(), "{live:?}");
        }
    }

    #[test]
    fn explains_each_state_in_one_line() {
        assert!(Live::IsLive.complaint().contains("进行"));
        assert!(Live::PostLive.complaint().contains("稍后"));
        assert!(Live::NotLive.complaint().contains("不是直播"));
    }

    #[test]
    fn recovers_the_real_extension_from_the_bytes() {
        assert_eq!(extension(b"\x89PNG\r\n\x1a\nrest"), "png");
        assert_eq!(extension(b"GIF89a"), "gif");
        assert_eq!(extension(b"\xff\xd8\xff\xe0"), "jpg");
        assert_eq!(extension(b"RIFF0000WEBP"), "webp");
        assert_eq!(extension(b"unknown"), "img");
    }
}
