//! why: 先只搭一个可运行的空窗口，验证gpui依赖与事件循环接通，界面内容留待后续实现。
use crate::error::{Error, Result};
use gpui::{
    App, Bounds, Context, QuitMode, TitlebarOptions, Window, WindowBounds, WindowOptions,
    colors::Colors, div, prelude::*, px, size,
};
use std::cell::RefCell;
use std::rc::Rc;

const WINDOW_WIDTH: f32 = 960.0;

const WINDOW_HEIGHT: f32 = 600.0;

pub struct Cha2HareApp;

impl Render for Cha2HareApp {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::for_appearance(window);
        let version = env!("CARGO_PKG_VERSION");

        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .bg(colors.background)
            .text_color(colors.text)
            .child(div().text_3xl().child("cha2hare"))
            .child(
                div()
                    .text_color(colors.disabled)
                    .child(format!("v{version} · GPUI")),
            )
    }
}

/// why: 窗口创建失败时事件循环里仍会继续跑，失败要带出到调用方只能先记下再主动退出。
pub fn run() -> Result<()> {
    let failure: Rc<RefCell<Option<Error>>> = Rc::new(RefCell::new(None));
    let recorder = Rc::clone(&failure);

    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)), cx);
            let options = WindowOptions::default()
                .window_bounds(WindowBounds::Windowed(bounds))
                .titlebar(TitlebarOptions {
                    title: Some("cha2hare".into()),
                    ..Default::default()
                });
            let window = cx
                .open_window(options, |_window, cx| cx.new(|_cx| Cha2HareApp))
                .map_err(|error| Error::OpenWindow(error.to_string()));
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
