//! why: 打开视频只起播放器，弹幕布局等引擎报出尺寸后在后台准备，界面先播空画面。
use super::Cha2HareApp;
use cha2hare_backend::preview::{self, Policy, Sources};
use cha2hare_backend::{Config, Geometry, source};
use cha2hare_player::VideoPlayer;
use gpui::{AsyncApp, Context, Entity, prelude::*};
use std::path::PathBuf;
use std::time::Duration;

const DANMAKU_FILE: &str = "danmaku.jsonl";

const SIZE_POLL: Duration = Duration::from_millis(50);

const SIZE_ATTEMPTS: usize = 200;

impl Cha2HareApp {
    pub fn open_video(&mut self, path: PathBuf, danmaku: Option<PathBuf>, cx: &mut Context<Self>) {
        let player = cx.new(|_| VideoPlayer::new());
        cx.observe(&player, |_, _, cx| cx.notify()).detach();
        player.update(cx, |player, cx| player.open(path.clone(), cx));
        self.video = Some(path);
        self.player = Some(player.clone());
        self.preview_error = None;
        self.chats = danmaku
            .map(|dir| dir.join(DANMAKU_FILE))
            .filter(|path| path.is_file());
        if let Some(chats) = self.chats.clone() {
            self.start_preview(player, chats, cx);
        }
        cx.notify();
    }

    // why: 布局与字体加载都在后台跑，尺寸要等引擎打开后才定下来，界面先按空弹幕播着。
    pub fn start_preview(
        &mut self,
        player: Entity<VideoPlayer>,
        chats: PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.preview_epoch += 1;
        let epoch = self.preview_epoch;
        let Some(font) = self.font.clone() else {
            self.preview_error = Some(String::from("字体未设置"));
            return;
        };
        let config = Config::default();
        let cache = self.cache.clone();
        cx.spawn(async move |this, cx| {
            let Some((width, height)) = wait_for_size(&player, cx).await else {
                return;
            };
            let geometry = match Geometry::preview(&config, width, height) {
                Ok(geometry) => geometry,
                Err(error) => {
                    this.update(cx, |app, cx| {
                        if app.player.as_ref() == Some(&player) && app.preview_epoch == epoch {
                            app.preview_error = Some(error.to_string());
                            cx.notify();
                        }
                    })
                    .ok();
                    return;
                }
            };
            let prepared = cx
                .background_executor()
                .spawn(async move {
                    let loaded = source::load(&chats)?;
                    let sources = Sources {
                        chats: &chats,
                        font: &font,
                        emoji: None,
                        config: &config,
                    };
                    preview::prepare(&loaded, &sources, &geometry, Policy::Cached(cache.as_ref()))
                })
                .await;
            match prepared {
                Ok(preview) => {
                    let current = this.update(cx, |app, _| {
                        app.player.as_ref() == Some(&player) && app.preview_epoch == epoch
                    });
                    if current.ok().unwrap_or(false) {
                        player.update(cx, |player, cx| player.attach(preview, cx));
                    }
                }
                Err(error) => {
                    this.update(cx, |app, cx| {
                        if app.player.as_ref() == Some(&player) && app.preview_epoch == epoch {
                            app.preview_error = Some(error.to_string());
                            cx.notify();
                        }
                    })
                    .ok();
                }
            }
        })
        .detach();
    }
}

// why: 尺寸由引擎在打开后报出，弹幕布局等它定下来，等不到就放弃，不阻塞界面。
async fn wait_for_size(player: &Entity<VideoPlayer>, cx: &mut AsyncApp) -> Option<(u32, u32)> {
    for _ in 0..SIZE_ATTEMPTS {
        if let Some(size) = player.read_with(cx, |player, _| player.video_size()) {
            return Some(size);
        }
        if player.read_with(cx, |player, _| player.error().is_some()) {
            return None;
        }
        cx.background_executor().timer(SIZE_POLL).await;
    }
    None
}
