//! why: 启动界面逐工具给红绿灯，检查与安装都在后台执行，界面只持有一份可重绘的快照。
use cha2hare_backend::Cache;
use cha2hare_backend::tools::{self, InstallEvent, InstallPhase, Mark, Tool, ToolReport};
use gpui::{
    AnyElement, Bounds, Context, QuitMode, Render, Rgba, Task, TitlebarOptions, Window,
    WindowBounds, WindowOptions, colors::Colors, div, prelude::*, px, rgb, rgba, size,
};
use std::path::PathBuf;
use std::time::Duration;

const WINDOW_WIDTH: f32 = 960.0;

const WINDOW_HEIGHT: f32 = 600.0;

const ROW_WIDTH: f32 = 460.0;

const LAMP_SIZE: f32 = 12.0;

const PASSED: u32 = 0x34c759;

const FAILED: u32 = 0xff3b30;

const ACCENT: u32 = 0x2a63d9;

const ACCENT_HOVER: u32 = 0x1d4ed8;

const POLL_INTERVAL: Duration = Duration::from_millis(40);

const INSTALL_LABEL: &str = "安装工具链";

const REINSTALL_LABEL: &str = "重新安装工具链";

/// why: 行内灯色只由检查结论决定，灰色留在还没查完的时候。
#[derive(Debug, Clone)]
pub struct Row {
    pub tool: Tool,
    pub mark: Mark,
    pub detail: String,
}

impl Row {
    fn new(tool: Tool) -> Self {
        Self {
            tool,
            mark: Mark::Pending,
            detail: String::new(),
        }
    }

    fn from_report(report: ToolReport) -> Self {
        Self {
            tool: report.tool,
            mark: report.mark,
            detail: report.detail,
        }
    }

    pub fn label(&self) -> &'static str {
        self.tool.name()
    }

    fn lamp(&self, colors: &Colors) -> Rgba {
        match self.mark {
            Mark::Pending => colors.disabled,
            Mark::Passed => rgb(PASSED),
            Mark::Failed => rgb(FAILED),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Busy {
    Idle,
    Checking,
    Installing,
}

pub struct Cha2HareApp {
    cache: Cache,
    rows: Vec<Row>,
    busy: Busy,
    check_task: Option<Task<()>>,
    install_task: Option<Task<()>>,
}

impl Default for Cha2HareApp {
    fn default() -> Self {
        Self::with_cache_root(Cache::default_root().unwrap_or_else(|| PathBuf::from(".")))
    }
}

impl Cha2HareApp {
    /// why: 缓存目录由启动参数指定，界面只把它原样交给backend，自己不参与下载判定。
    pub fn with_cache_root(root: impl Into<PathBuf>) -> Self {
        Self {
            cache: Cache::new(root),
            rows: Tool::ALL.into_iter().map(Row::new).collect(),
            busy: Busy::Idle,
            check_task: None,
            install_task: None,
        }
    }

    pub fn new() -> Self {
        Self::default()
    }

    pub fn cache(&self) -> &Cache {
        &self.cache
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    fn all_passed(&self) -> bool {
        self.rows.iter().all(|row| row.mark == Mark::Passed)
    }

    fn install_label(&self) -> &'static str {
        if self.all_passed() {
            REINSTALL_LABEL
        } else {
            INSTALL_LABEL
        }
    }

    pub fn missing(&self) -> Vec<Tool> {
        self.rows
            .iter()
            .filter(|row| matches!(row.mark, Mark::Failed))
            .map(|row| row.tool)
            .collect()
    }

    pub fn apply_report(&mut self, report: ToolReport) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.tool == report.tool) {
            *row = Row::from_report(report);
        }
    }

    pub fn apply_install(&mut self, event: InstallEvent) {
        match event.phase {
            InstallPhase::Failed => {
                if let Some(row) = self.rows.iter_mut().find(|row| row.tool == event.tool) {
                    row.mark = Mark::Failed;
                    row.detail = event.detail.unwrap_or_default();
                }
                self.busy = Busy::Installing;
            }
            InstallPhase::Installed => {
                if let Some(row) = self.rows.iter_mut().find(|row| row.tool == event.tool) {
                    row.detail.clear();
                }
                self.busy = Busy::Checking;
            }
            _ => self.busy = Busy::Installing,
        }
    }

    /// why: 检查要跑四个子进程，放后台执行，界面主线程只等结果落地再重绘。
    pub fn start_check(&mut self, cx: &mut Context<Self>) {
        self.busy = Busy::Checking;
        self.rows = Tool::ALL.into_iter().map(Row::new).collect();
        let (sender, receiver) = std::sync::mpsc::channel::<ToolReport>();
        let worker = std::thread::spawn(move || {
            for tool in Tool::ALL {
                if sender.send(tools::check(tool)).is_err() {
                    break;
                }
            }
        });
        let task = cx.spawn(async move |this, cx| {
            loop {
                while let Ok(report) = receiver.try_recv() {
                    this.update(cx, |app, cx| {
                        app.apply_report(report);
                        cx.notify();
                    })
                    .ok();
                }
                if worker.is_finished() {
                    break;
                }
                cx.background_executor().timer(POLL_INTERVAL).await;
            }
            let _ = worker.join();
            while let Ok(report) = receiver.try_recv() {
                this.update(cx, |app, cx| {
                    app.apply_report(report);
                    cx.notify();
                })
                .ok();
            }
            this.update(cx, |app, cx| {
                app.busy = Busy::Idle;
                cx.notify();
            })
            .ok();
        });
        self.check_task = Some(task);
    }

    // why: 安装会联网下载上百MB，只能由点击显式触发，检查失败的工具先补。
    fn start_install(&mut self, cx: &mut Context<Self>) {
        if matches!(self.busy, Busy::Installing | Busy::Checking) {
            return;
        }
        let batch = match self.missing() {
            missing if missing.is_empty() => Tool::ALL.to_vec(),
            missing => missing,
        };
        self.busy = Busy::Installing;
        let task = cx.spawn(async move |this, cx| {
            let (sender, receiver) = std::sync::mpsc::channel::<InstallEvent>();
            let worker = std::thread::spawn(move || {
                let mut report = |event: InstallEvent| {
                    let _ = sender.send(event);
                };
                tools::install(&batch, &mut report)
            });
            loop {
                drain(&receiver, &this, cx);
                if worker.is_finished() {
                    break;
                }
                cx.background_executor().timer(POLL_INTERVAL).await;
            }
            let _ = worker.join();
            drain(&receiver, &this, cx);
            this.update(cx, |app, cx| app.start_check(cx)).ok();
        });
        self.install_task = Some(task);
    }
}

fn drain(
    receiver: &std::sync::mpsc::Receiver<InstallEvent>,
    this: &gpui::WeakEntity<Cha2HareApp>,
    cx: &mut gpui::AsyncApp,
) {
    while let Ok(event) = receiver.try_recv() {
        this.update(cx, |app, cx| {
            app.apply_install(event);
            cx.notify();
        })
        .ok();
    }
}

impl Render for Cha2HareApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::for_appearance(window);
        let rows: Vec<AnyElement> = self.rows.iter().map(|row| self.row(row, &colors)).collect();
        let button = self.install_button(cx, &colors);

        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .bg(colors.background)
            .text_color(colors.text)
            .child(div().w(px(ROW_WIDTH)).flex().flex_col().children(rows))
            .child(div().w(px(ROW_WIDTH)).mt_6().flex().child(button))
    }
}

impl Cha2HareApp {
    fn row(&self, row: &Row, colors: &Colors) -> AnyElement {
        let lamp = row.lamp(colors);
        let mut line = div()
            .w_full()
            .py_2()
            .flex()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(colors.separator)
            .child(
                div()
                    .size(px(LAMP_SIZE))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(lamp),
            )
            .child(
                div()
                    .w(px(96.0))
                    .flex_shrink_0()
                    .text_sm()
                    .child(String::from(row.label())),
            );
        if row.mark == Mark::Failed && !row.detail.is_empty() {
            line = line.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(colors.disabled)
                    .child(row.detail.clone()),
            );
        }
        line.into_any_element()
    }

    fn install_button(&self, cx: &mut Context<Self>, colors: &Colors) -> AnyElement {
        let enabled = self.busy == Busy::Idle;
        let background = if enabled {
            rgb(ACCENT)
        } else {
            colors.disabled
        };
        let mut button = div()
            .id("install-tools")
            .px_4()
            .py_2()
            .rounded_md()
            .bg(background)
            .text_color(rgb(0xffffff))
            .text_sm()
            .child(self.install_label());
        if enabled {
            button = button
                .cursor_pointer()
                .hover_style(|style| style.bg(rgba((ACCENT_HOVER << 8) | 0xff)))
                .on_click(cx.listener(|app, _event, _window, cx| app.start_install(cx)));
        }
        button.into_any_element()
    }
}

/// why: 窗口创建失败时事件循环里仍会继续跑，失败要带出到调用方只能先记下再主动退出。
pub fn run() -> crate::Result<()> {
    let failure: std::rc::Rc<std::cell::RefCell<Option<crate::Error>>> =
        std::rc::Rc::new(std::cell::RefCell::new(None));
    let recorder = std::rc::Rc::clone(&failure);

    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut gpui::App| {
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
                        let mut app = Cha2HareApp::new();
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
    use super::{Busy, Cha2HareApp, Row};
    use cha2hare_backend::tools::{InstallEvent, InstallPhase, Mark, Tool, ToolReport};

    #[test]
    fn lists_every_tool_once_in_order() {
        let app = Cha2HareApp::new();
        assert_eq!(app.rows().len(), Tool::ALL.len());
        let names: Vec<&str> = app.rows().iter().map(Row::label).collect();
        assert_eq!(names, ["ffmpeg", "ffprobe", "yt-dlp", "node"]);
        assert!(app.rows().iter().all(|row| row.mark == Mark::Pending));
        assert!(app.rows().iter().all(|row| row.detail.is_empty()));
    }

    #[test]
    fn turns_the_matching_lamp_green() {
        let mut app = Cha2HareApp::new();
        app.apply_report(ToolReport {
            tool: Tool::Ffmpeg,
            mark: Mark::Passed,
            detail: String::from("6.0"),
        });
        let ffmpeg = app.rows().iter().find(|row| row.tool == Tool::Ffmpeg);
        assert_eq!(ffmpeg.map(|row| row.mark), Some(Mark::Passed));
        assert_eq!(ffmpeg.map(|row| row.detail.as_str()), Some("6.0"));
        assert!(app.missing().is_empty());
    }

    #[test]
    fn collects_the_tools_that_failed() {
        let mut app = Cha2HareApp::new();
        app.apply_report(ToolReport::failed(Tool::YtDlp, "未找到"));
        assert_eq!(app.missing(), vec![Tool::YtDlp]);
    }

    #[test]
    fn turns_install_failure_into_a_red_lamp() {
        let mut app = Cha2HareApp::new();
        app.apply_install(InstallEvent {
            tool: Tool::Ffmpeg,
            phase: InstallPhase::Failed,
            fraction: None,
            detail: Some(String::from("网络中断")),
        });
        let row = app.rows().iter().find(|row| row.tool == Tool::Ffmpeg);
        assert_eq!(row.map(|row| row.mark), Some(Mark::Failed));
        assert_eq!(row.map(|row| row.detail.as_str()), Some("网络中断"));
        assert_eq!(app.busy, Busy::Installing);
    }

    #[test]
    fn keeps_in_progress_events_text_free() {
        let mut app = Cha2HareApp::new();
        app.apply_install(InstallEvent {
            tool: Tool::YtDlp,
            phase: InstallPhase::Downloading,
            fraction: Some(0.5),
            detail: None,
        });
        assert_eq!(app.busy, Busy::Installing);
        let row = app.rows().iter().find(|row| row.tool == Tool::YtDlp);
        assert_eq!(row.map(|row| row.detail.as_str()), Some(""));
    }
}
