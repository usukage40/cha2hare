#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        reason = "测试中失败应立即 panic"
    )
)]

use cha2hare_backend::cache::Cache;
use cha2hare_backend::source::{self, Kind};
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/fixtures")
        .join(name)
}
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cha2hare-it-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const LIVE_CHAT: &str = r#"{"replayChatItemAction":{"actions":[{"addChatItemAction":{"item":{"liveChatTextMessageRenderer":{"id":"m1","message":{"runs":[{"text":"早"},{"emoji":{"emojiId":"UCtUPMdTy_lRonu43mjOg3vg/TGoXaq3eHdqys8IP5YL0sQk","image":{"thumbnails":[{"url":"https://example.invalid/24.png","width":24,"height":24},{"url":"https://example.invalid/48.png","width":48,"height":48}]}}}]}}}}}],"videoOffsetTimeMsec":"1200"}}
"#;

#[test]
fn detects_a_real_live_chat_export() {
    let text = std::fs::read_to_string(fixture("live_chat.jsonl")).unwrap();
    assert_eq!(Kind::detect(&text), Kind::LiveChat);
}

#[test]
fn parses_every_renderer_kind_in_a_real_export() {
    let text = std::fs::read_to_string(fixture("live_chat.jsonl")).unwrap();
    let loaded = source::load_text(&text, Path::new("live_chat.jsonl")).unwrap();
    assert!(!loaded.pack.messages.is_empty());
    assert!(!loaded.icons.is_empty());
    assert!(
        loaded
            .pack
            .messages
            .iter()
            .all(|message| !message.runs.is_empty())
    );
}

#[test]
fn parses_live_chat_runs_and_collects_icon_urls() {
    let loaded = source::load_text(LIVE_CHAT, Path::new("chat.json")).unwrap();
    assert_eq!(loaded.pack.messages.len(), 1);
    assert_eq!(loaded.pack.messages[0].at_ms, 1200);
    assert_eq!(
        loaded
            .icons
            .get("UCtUPMdTy_lRonu43mjOg3vg/TGoXaq3eHdqys8IP5YL0sQk")
            .map(String::as_str),
        Some("https://example.invalid/48.png")
    );
}

#[test]
fn pinned_icon_lands_in_the_cache_directory() {
    let dir = scratch("pin");
    let cache = Cache::new(&dir);
    let path = cache.store("smile", b"fake-image").unwrap();
    assert!(path.starts_with(&dir));
    assert!(path.is_file());
    assert_eq!(cache.get("smile"), Some(path));
}

#[test]
fn cache_reuse_keeps_the_same_path_across_instances() {
    let dir = scratch("reuse");
    let first = Cache::new(&dir);
    let stored = first.store("smile", b"fake-image").unwrap();
    let second = Cache::new(&dir);
    assert_eq!(second.get("smile"), Some(stored));
}

#[test]
fn cache_root_is_created_lazily_and_reported() {
    let dir = scratch("lazy").join("nested").join("emoji");
    let cache = Cache::new(&dir);
    assert!(cache.get("smile").is_none());
    assert!(cache.store("smile", b"x").is_ok());
    assert!(dir.is_dir());
}

#[test]
fn real_export_feeds_the_layout_without_dropping_everything() {
    let text = std::fs::read_to_string(fixture("live_chat.jsonl")).unwrap();
    let loaded = source::load_text(&text, Path::new("live_chat.jsonl")).unwrap();
    let config = cha2hare_backend::config::Config::default();
    let geometry =
        cha2hare_backend::geometry::Geometry::resolve(&config, 1920, 1080, 30.0).unwrap();
    let bytes = std::fs::read(fixture("ZCOOLXiaoWei.ttf")).unwrap();
    let core_font = cha2hare_core::text::Font::from_bytes(&bytes, 0, geometry.font_px).unwrap();
    let report = cha2hare_core::layout::build(&loaded.pack.messages, &geometry.metrics, &core_font);
    assert!(!report.events.is_empty());
    assert!(report.dropped.len() < report.events.len());
}
