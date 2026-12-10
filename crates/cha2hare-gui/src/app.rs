//! why: 启动界面逐工具给红绿灯，四项全绿后停留片刻再淡出淡入到空的主界面。
pub mod checklist;
pub mod home;
pub mod loading;
pub mod modal;
pub mod prepare;
pub mod preview;
pub mod render;
pub mod settings;
pub mod widgets;

use cha2hare_backend::tools::Tool;
use cha2hare_backend::{Cache, FontFace, Settings, SystemFonts};
use cha2hare_player::VideoPlayer;
use checklist::Row;
use gpui::{
    Animation, AnimationExt as _, Bounds, Context, Entity, PathPromptOptions, QuitMode, Render,
    Task, TitlebarOptions, Window, WindowBounds, WindowOptions, colors::Colors, div, prelude::*,
    px, size,
};
use gpui_elements::editable_text::{
    EditableTextState,
    actions::{DEFAULT_INPUT_CONTEXT, default_bindings},
};
use home::Scrub;
use loading::Loading;
use prepare::Prepare;
use render::RenderJob;
use settings::SettingsForm;
use std::path::PathBuf;
use std::time::Duration;

const WINDOW_WIDTH: f32 = 960.0;

const WINDOW_HEIGHT: f32 = 600.0;

const HOLD: Duration = Duration::from_millis(400);

const FADE: Duration = Duration::from_millis(250);

const POLL_INTERVAL: Duration = Duration::from_millis(40);

// why: 三态驱动整屏重绘，淡出期间仍要保留灯列，换成主界面后不再回头。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Checking,
    FadingOut,
    Main,
}

enum Modal {
    Loading(Loading),
    Prepare(Prepare),
    Render(RenderJob),
    Settings(SettingsForm),
}

pub struct Cha2HareApp {
    rows: Vec<Row>,
    stage: Stage,
    modal: Option<Modal>,
    player: Option<Entity<VideoPlayer>>,
    scrub: Option<Scrub>,
    track_hovered: bool,
    font: Option<FontFace>,
    fonts: Option<SystemFonts>,
    fonts_task: Option<Task<()>>,
    cache: Option<Cache>,
    chats: Option<PathBuf>,
    video: Option<PathBuf>,
    preview_epoch: u64,
    preview_error: Option<String>,
    pending: Option<PathBuf>,
    check_task: Option<Task<()>>,
    reveal_task: Option<Task<()>>,
    checked: bool,
    updating: bool,
}

impl Default for Cha2HareApp {
    fn default() -> Self {
        Self {
            rows: Tool::ALL.into_iter().map(Row::new).collect(),
            stage: Stage::Checking,
            modal: None,
            player: None,
            scrub: None,
            track_hovered: false,
            font: None,
            fonts: None,
            fonts_task: None,
            cache: Cache::default_root().map(Cache::new),
            chats: None,
            video: None,
            preview_epoch: 0,
            preview_error: None,
            pending: None,
            check_task: None,
            reveal_task: None,
            checked: false,
            updating: false,
        }
    }
}

impl Cha2HareApp {
    pub fn new() -> Self {
        Self::default()
    }

    /// why: 命令行给了视频就在主界面直接打开，省掉每次手填路径。
    pub fn with_video(video: Option<PathBuf>) -> Self {
        Self {
            pending: video,
            ..Self::default()
        }
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    fn close_modal(&mut self) {
        self.modal = None;
    }

    fn modal_open(&self) -> bool {
        self.modal.is_some()
    }

    // why: 路径由系统面板挑选，返回时再写回输入框，用户仍可手改。
    fn pick_path(
        &mut self,
        field: Entity<EditableTextState>,
        directories: bool,
        cx: &mut Context<Self>,
    ) {
        let options = PathPromptOptions {
            files: !directories,
            directories,
            multiple: false,
            prompt: None,
        };
        let receiver = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            field.update(cx, |state, cx| state.emplace(&path.to_string_lossy(), cx));
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }
}

impl Render for Cha2HareApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(path) = self.pending.take() {
            self.open_video(path, None, cx);
        }
        let colors = Colors::for_appearance(window);
        let shell = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .bg(colors.background)
            .text_color(colors.text);
        match self.stage {
            Stage::Checking => shell.child(self.checklist(&colors, cx)).into_any_element(),
            Stage::FadingOut => shell
                .child(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .with_animation("check-fade-out", Animation::new(FADE), |line, delta| {
                            line.opacity(1.0 - delta)
                        })
                        .child(self.checklist(&colors, cx)),
                )
                .into_any_element(),
            Stage::Main => shell
                .child(
                    div()
                        .size_full()
                        .with_animation("main-fade-in", Animation::new(FADE), |screen, delta| {
                            screen.opacity(delta)
                        })
                        .child(self.homepage(&colors, cx)),
                )
                .into_any_element(),
        }
    }
}

/// why: 窗口创建失败时事件循环里仍会继续跑，失败要带出到调用方只能先记下再主动退出。
pub fn run() -> crate::Result<()> {
    let failure: std::rc::Rc<std::cell::RefCell<Option<crate::Error>>> =
        std::rc::Rc::new(std::cell::RefCell::new(None));
    let recorder = std::rc::Rc::clone(&failure);
    let initial = std::env::args().nth(1).map(PathBuf::from);

    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut gpui::App| {
            cx.bind_keys(default_bindings().as_keybindings(Some(DEFAULT_INPUT_CONTEXT)));
            let bounds = Bounds::centered(None, size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)), cx);
            let options = WindowOptions::default()
                .window_bounds(WindowBounds::Windowed(bounds))
                .titlebar(TitlebarOptions {
                    title: Some("cha2hare".into()),
                    ..Default::default()
                });
            let window = cx
                .open_window(options, |_window, cx| {
                    cx.new(|cx| {
                        let stored = Settings::path()
                            .map(|path| Settings::load(&path))
                            .unwrap_or_default();
                        let mut app = Cha2HareApp::with_video(initial.clone());
                        app.font = stored.font;
                        app.start_check(cx);
                        app
                    })
                })
                .map_err(|error| crate::Error::OpenWindow(error.to_string()));
            match window {
                Ok(_) => cx.activate(true),
                Err(error) => {
                    recorder.borrow_mut().replace(error);
                    cx.quit();
                }
            }
        });

    match failure.borrow_mut().take() {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::Cha2HareApp;

    #[test]
    fn starts_without_a_modal() {
        let app = Cha2HareApp::new();
        assert!(!app.modal_open());
    }
}
