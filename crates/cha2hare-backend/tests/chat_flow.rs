#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        reason = "测试中失败应立即 panic"
    )
)]

use cha2hare_backend::cache::{Cache, Fetcher};
use cha2hare_backend::error::{Error, Result};
use cha2hare_backend::fetch::{self, Live, Request};
use cha2hare_toolchain::{Options, Spec, Tool, Toolchain};
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/fixtures")
        .join(name)
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cha2hare-chat-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

// why: 桩脚本替掉yt-dlp，probe回一行元数据，抓取时把真实回放拷到模板路径。
#[cfg(unix)]
fn stub(dir: &Path, status: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("yt-dlp");
    let script = format!(
        "#!/bin/sh\n\
         mode=chat\n\
         out=\n\
         prev=\n\
         for arg in \"$@\"; do\n\
           if [ \"$arg\" = --print ]; then mode=print; fi\n\
           if [ \"$prev\" = -o ]; then out=\"$arg\"; fi\n\
           prev=\"$arg\"\n\
         done\n\
         if [ \"$mode\" = print ]; then\n\
           echo '{{\"live_status\": \"{status}\", \"was_live\": true, \"id\": \"abc\", \"title\": \"回放\", \"duration\": 3723.5, \"width\": 1920, \"height\": 1080, \"fps\": 30}}'\n\
           exit 0\n\
         fi\n\
         cp '{}' \"$out.live_chat.json\"\n",
        fixture("live_chat.jsonl").display()
    );
    std::fs::write(&path, script).unwrap();
    let mut permissions = std::fs::metadata(&path).unwrap().permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&path, permissions).unwrap();
    path
}

#[cfg(unix)]
fn chain(stub: &Path) -> Toolchain {
    let spec = Spec::default()
        .with_root(Some(std::env::temp_dir().join("cha2hare-chat-tools")))
        .with_search_path(Some(std::ffi::OsString::new()))
        .with_override(Tool::YtDlp, stub);
    Toolchain::resolve(&spec).unwrap()
}

struct Images;

impl Fetcher for Images {
    fn fetch(&self, _url: &str) -> Result<Vec<u8>> {
        Ok(PNG.to_vec())
    }
}

struct Offline;

impl Fetcher for Offline {
    fn fetch(&self, url: &str) -> Result<Vec<u8>> {
        Err(Error::Emoji {
            id: url.to_owned(),
            detail: String::from("连接被重置"),
        })
    }
}

// why: 取图必须能用真图验证，文件头截断的伪PNG会被解码器拒绝，那才是正确行为。
const PNG: [u8; 70] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
    0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

#[cfg(unix)]
#[test]
fn reports_the_status_without_downloading() {
    let dir = scratch("inspect");
    let tools = chain(&stub(&dir, "was_live"));
    let pending = fetch::inspect(&tools, "https://example.invalid/live", &Options::default())
        .expect("元数据应当可读");
    assert_eq!(pending.live, Live::WasLive);
    assert!(pending.live.harvestable());
    assert_eq!(pending.video.duration, Some(3723.5));
    assert_eq!(pending.video.width, Some(1920));
}

#[cfg(unix)]
#[test]
fn refuses_a_live_stream_that_has_not_ended() {
    let dir = scratch("running");
    let tools = chain(&stub(&dir, "is_live"));
    let pending = fetch::inspect(&tools, "https://example.invalid/live", &Options::default())
        .expect("元数据应当可读");
    assert_eq!(pending.live, Live::IsLive);
    let request = Request {
        url: String::from("https://example.invalid/live"),
        output: dir.join("danmaku.jsonl"),
        dir: dir.clone(),
        options: Options::default(),
    };
    let err = fetch::harvest(
        &tools,
        &Cache::new(dir.join("cache")),
        &Images,
        &pending,
        &request,
        &mut |_| {},
    )
    .unwrap_err();
    assert!(format!("{err}").contains("进行"), "{err}");
    assert!(!request.output.exists());
}

#[cfg(unix)]
#[test]
fn converts_a_finished_replay_into_danmaku_jsonl() {
    let dir = scratch("harvest");
    let tools = chain(&stub(&dir, "was_live"));
    let pending = fetch::inspect(&tools, "https://example.invalid/live", &Options::default())
        .expect("元数据应当可读");
    let request = Request {
        url: String::from("https://example.invalid/live"),
        output: dir.join("danmaku.jsonl"),
        dir: dir.clone(),
        options: Options::default(),
    };
    let harvest = fetch::harvest(
        &tools,
        &Cache::new(dir.join("cache")),
        &Images,
        &pending,
        &request,
        &mut |_| {},
    )
    .expect("已结束的回放应当能抓取");
    assert!(harvest.messages > 0);
    let text = std::fs::read_to_string(&harvest.danmaku).unwrap();
    assert_eq!(text.lines().count(), harvest.messages);
    assert!(text.contains("\"at_ms\""));
    assert!(harvest.raw.ends_with("chat.live_chat.json"));
}

#[cfg(unix)]
#[test]
fn writes_an_emoji_manifest_next_to_the_icons() {
    let dir = scratch("emoji");
    let tools = chain(&stub(&dir, "was_live"));
    let pending = fetch::inspect(&tools, "https://example.invalid/live", &Options::default())
        .expect("元数据应当可读");
    let request = Request {
        url: String::from("https://example.invalid/live"),
        output: dir.join("danmaku.jsonl"),
        dir: dir.clone(),
        options: Options::default(),
    };
    let harvest = fetch::harvest(
        &tools,
        &Cache::new(dir.join("cache")),
        &Images,
        &pending,
        &request,
        &mut |_| {},
    )
    .expect("已结束的回放应当能抓取");
    assert!(harvest.icons > 0);
    let manifest = std::fs::read_to_string(dir.join("emoji.json")).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    let items = parsed["items"].as_array().expect("清单应当是数组");
    assert_eq!(items.len(), harvest.icons);
    for item in items {
        let name = item["icon"].as_str().expect("每项都要有文件名");
        let path = dir.join("emoji").join(name);
        assert!(path.is_file(), "{}", path.display());
    }
}

#[cfg(unix)]
#[test]
fn fails_loudly_when_an_icon_cannot_be_downloaded() {
    let dir = scratch("offline");
    let tools = chain(&stub(&dir, "was_live"));
    let pending = fetch::inspect(&tools, "https://example.invalid/live", &Options::default())
        .expect("元数据应当可读");
    let request = Request {
        url: String::from("https://example.invalid/live"),
        output: dir.join("danmaku.jsonl"),
        dir: dir.clone(),
        options: Options::default(),
    };
    let err = fetch::harvest(
        &tools,
        &Cache::new(dir.join("cache")),
        &Offline,
        &pending,
        &request,
        &mut |_| {},
    )
    .unwrap_err();
    let text = format!("{err}");
    assert!(text.contains("无法取得"), "{text}");
    assert!(!request.output.exists(), "取图失败不该留下danmaku.jsonl");
}

#[cfg(unix)]
#[test]
fn names_the_emoji_that_failed_instead_of_the_url() {
    let dir = scratch("named");
    let tools = chain(&stub(&dir, "was_live"));
    let pending = fetch::inspect(&tools, "https://example.invalid/live", &Options::default())
        .expect("元数据应当可读");
    let request = Request {
        url: String::from("https://example.invalid/live"),
        output: dir.join("danmaku.jsonl"),
        dir: dir.clone(),
        options: Options::default(),
    };
    let err = fetch::harvest(
        &tools,
        &Cache::new(dir.join("cache")),
        &Offline,
        &pending,
        &request,
        &mut |_| {},
    )
    .unwrap_err();
    let text = format!("{err}");
    assert!(text.contains("表情 "), "{text}");
    assert!(
        !text.contains("表情 https://"),
        "报错应给出表情id而不是图源地址: {text}"
    );
}
