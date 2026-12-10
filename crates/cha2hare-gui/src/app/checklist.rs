//! why: 启动检查逐工具给红绿灯，红灯就地更新并重查，全绿才放行主界面。
use super::widgets::{LAMP_SIZE, TOOL_NAME_WIDTH, ghost_button, lamp, update_track};
use super::{Cha2HareApp, FADE, HOLD, POLL_INTERVAL, Stage};
use cha2hare_backend::tools::{self, InstallEvent, InstallPhase, Mark, Tool, ToolReport};
use gpui::{AnyElement, Context, Rgba, colors::Colors, div, prelude::*, px};

const ROW_WIDTH: f32 = 460.0;

/// why: 行内灯色只由检查结论决定，灰色留在还没查完的时候；更新时同一行还要带出下载进度。
#[derive(Debug, Clone)]
pub struct Row {
    pub tool: Tool,
    pub mark: Mark,
    pub detail: String,
    pub running: bool,
    pub fraction: Option<f32>,
}

impl Row {
    pub fn new(tool: Tool) -> Self {
        Self {
            tool,
            mark: Mark::Pending,
            detail: String::new(),
            running: false,
            fraction: None,
        }
    }

    fn from_report(report: ToolReport) -> Self {
        Self {
            tool: report.tool,
            mark: report.mark,
            detail: report.detail,
            running: false,
            fraction: None,
        }
    }

    pub fn label(&self) -> &'static str {
        self.tool.name()
    }

    fn lamp(&self, colors: &Colors) -> Rgba {
        lamp(self.mark, colors)
    }

    pub fn reset(&mut self) {
        self.mark = Mark::Pending;
        self.detail.clear();
        self.running = false;
        self.fraction = None;
    }

    pub fn fail(&mut self, reason: String) {
        self.mark = Mark::Failed;
        self.detail = reason;
        self.running = false;
        self.fraction = None;
    }

    pub fn apply(&mut self, event: &InstallEvent) {
        match event.phase {
            InstallPhase::Installed | InstallPhase::Current => {
                self.mark = Mark::Passed;
                self.detail = event.detail.clone().unwrap_or_default();
            }
            InstallPhase::Failed => {
                self.mark = Mark::Failed;
                self.detail = event.detail.clone().unwrap_or_default();
            }
            InstallPhase::Preparing
            | InstallPhase::Downloading
            | InstallPhase::Verifying
            | InstallPhase::Extracting
            | InstallPhase::Activating => self.mark = Mark::Pending,
        }
        self.running = event.phase.running();
        self.fraction = event.fraction.map(|value| value as f32);
    }
}

pub type UpdateSignal = std::result::Result<InstallEvent, String>;

impl Cha2HareApp {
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

    /// why: 检查要跑四个子进程，放后台并发执行，界面主线程只等结果落地再重绘。
    pub fn start_check(&mut self, cx: &mut Context<Self>) {
        self.rows = Tool::ALL.into_iter().map(Row::new).collect();
        self.checked = false;
        let (sender, receiver) = std::sync::mpsc::channel::<ToolReport>();
        let worker = std::thread::spawn(move || {
            tools::check_all(|report| {
                let _ = sender.send(report);
            });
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
                app.checked = true;
                app.begin_reveal(cx);
            })
            .ok();
        });
        self.check_task = Some(task);
    }

    // why: 全绿才进主界面，停留时间让最后一盏灯有被看见的机会，淡出淡入各占一半时长。
    fn begin_reveal(&mut self, cx: &mut Context<Self>) {
        if !self.reveal_ready() {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOLD).await;
            this.update(cx, |app, cx| {
                app.stage = Stage::FadingOut;
                cx.notify();
            })
            .ok();
            cx.background_executor().timer(FADE).await;
            this.update(cx, |app, cx| {
                app.stage = Stage::Main;
                cx.notify();
            })
            .ok();
        });
        self.reveal_task = Some(task);
    }

    fn reveal_ready(&self) -> bool {
        self.stage == Stage::Checking && self.rows.iter().all(|row| row.mark == Mark::Passed)
    }

    // why: 只有查完且有红灯才给更新入口，检查途中不抢先出现，全绿时也没必要。
    fn can_update(&self) -> bool {
        self.checked && !self.updating && self.rows.iter().any(|row| row.mark == Mark::Failed)
    }

    // why: 检查页的红灯要能就地修，下载在后台跑，灯行显示进度，修完再查一遍决定能不能放行。
    fn start_tool_update(&mut self, cx: &mut Context<Self>) {
        if !self.can_update() {
            return;
        }
        self.updating = true;
        for row in &mut self.rows {
            row.reset();
        }
        let (sender, receiver) = std::sync::mpsc::channel::<UpdateSignal>();
        let worker = std::thread::spawn(move || {
            let outcome = tools::update(&mut |event| {
                let _ = sender.send(Ok(event));
            })
            .map_err(|err| err.to_string());
            if let Err(reason) = outcome {
                let _ = sender.send(Err(reason));
            }
        });
        cx.spawn(async move |this, cx| {
            loop {
                while let Ok(signal) = receiver.try_recv() {
                    this.update(cx, |app, cx| {
                        app.apply_tool_signal(signal);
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
            while let Ok(signal) = receiver.try_recv() {
                this.update(cx, |app, cx| {
                    app.apply_tool_signal(signal);
                    cx.notify();
                })
                .ok();
            }
            this.update(cx, |app, cx| app.finish_tool_update(cx)).ok();
        })
        .detach();
        cx.notify();
    }

    fn apply_tool_signal(&mut self, signal: UpdateSignal) {
        match signal {
            Ok(event) => {
                if let Some(row) = self.rows.iter_mut().find(|row| row.tool == event.tool) {
                    row.apply(&event);
                }
            }
            Err(reason) => {
                for row in &mut self.rows {
                    if row.mark == Mark::Pending {
                        row.fail(reason.clone());
                    }
                }
            }
        }
    }

    // why: 全部修好就重查一遍，让灯与主界面放行都建立在真实的探测结果上；还有红灯则留着原因等重试。
    fn finish_tool_update(&mut self, cx: &mut Context<Self>) {
        self.updating = false;
        if self.rows.iter().all(|row| row.mark == Mark::Passed) {
            self.start_check(cx);
            return;
        }
        cx.notify();
    }
}

impl Cha2HareApp {
    pub fn checklist(&self, colors: &Colors, cx: &mut Context<Self>) -> AnyElement {
        let rows: Vec<AnyElement> = self.rows.iter().map(|row| self.row(row, colors)).collect();
        let mut list = div().w(px(ROW_WIDTH)).flex().flex_col().children(rows);
        if self.can_update() {
            list = list.child(
                div().w_full().flex().justify_end().pt_3().child(
                    ghost_button("更新", colors)
                        .id("update-tools")
                        .on_click(cx.listener(|this, _, _, cx| this.start_tool_update(cx))),
                ),
            );
        }
        list.into_any_element()
    }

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
                    .w(px(TOOL_NAME_WIDTH))
                    .flex_shrink_0()
                    .text_sm()
                    .child(String::from(row.label())),
            );
        if row.running {
            line = line.child(update_track(true, row.fraction, colors));
        } else if row.mark == Mark::Failed && !row.detail.is_empty() {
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
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "测试中失败应立即panic")]
    use super::{Cha2HareApp, Row, Stage};
    use cha2hare_backend::tools::{InstallEvent, InstallPhase, Mark, Tool, ToolReport};

    #[test]
    fn lists_every_tool_once_in_order() {
        let app = Cha2HareApp::new();
        assert_eq!(app.rows().len(), Tool::ALL.len());
        let names: Vec<&str> = app.rows().iter().map(Row::label).collect();
        assert_eq!(names, ["ffmpeg", "ffprobe", "yt-dlp", "node"]);
        assert!(app.rows().iter().all(|row| row.mark == Mark::Pending));
        assert!(app.rows().iter().all(|row| row.detail.is_empty()));
        assert_eq!(app.stage, Stage::Checking);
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
    fn waits_for_every_lamp_before_revealing() {
        let mut app = Cha2HareApp::new();
        for tool in Tool::ALL {
            assert!(!app.reveal_ready());
            app.apply_report(ToolReport {
                tool,
                mark: Mark::Passed,
                detail: String::new(),
            });
        }
        assert!(app.reveal_ready());
    }

    #[test]
    fn keeps_the_checklist_when_a_lamp_stays_red() {
        let mut app = Cha2HareApp::new();
        app.apply_report(ToolReport::failed(Tool::Ffmpeg, "未找到"));
        for tool in Tool::ALL.into_iter().filter(|tool| *tool != Tool::Ffmpeg) {
            app.apply_report(ToolReport {
                tool,
                mark: Mark::Passed,
                detail: String::new(),
            });
        }
        assert!(!app.reveal_ready());
    }

    #[test]
    fn never_reveals_twice() {
        let mut app = Cha2HareApp::new();
        for tool in Tool::ALL {
            app.apply_report(ToolReport {
                tool,
                mark: Mark::Passed,
                detail: String::new(),
            });
        }
        app.stage = Stage::Main;
        assert!(!app.reveal_ready());
    }

    #[test]
    fn offers_the_update_only_after_a_tool_fails() {
        let mut app = Cha2HareApp::new();
        assert!(!app.can_update());
        app.checked = true;
        assert!(!app.can_update());
        app.apply_report(ToolReport::failed(Tool::YtDlp, "未安装"));
        assert!(app.can_update());
        app.updating = true;
        assert!(!app.can_update());
        app.updating = false;
        for tool in Tool::ALL {
            app.apply_report(ToolReport {
                tool,
                mark: Mark::Passed,
                detail: String::new(),
            });
        }
        assert!(!app.can_update());
    }

    #[test]
    fn walks_a_row_through_the_update() {
        let mut row = Row::new(Tool::Ffmpeg);
        row.mark = Mark::Passed;
        row.reset();
        assert_eq!(row.mark, Mark::Pending);
        assert!(!row.running);
        row.apply(&InstallEvent {
            tool: Tool::Ffmpeg,
            phase: InstallPhase::Downloading,
            fraction: Some(0.42),
            detail: None,
        });
        assert_eq!(row.mark, Mark::Pending);
        assert!(row.running);
        assert_eq!(row.fraction, Some(0.42));
        row.apply(&InstallEvent {
            tool: Tool::Ffmpeg,
            phase: InstallPhase::Installed,
            fraction: None,
            detail: Some(String::from("6.0（GPL）")),
        });
        assert_eq!(row.mark, Mark::Passed);
        assert!(!row.running);
        assert_eq!(row.fraction, None);
        assert_eq!(row.detail, "6.0（GPL）");
    }

    #[test]
    fn marks_a_tool_that_is_already_current_as_passed() {
        let mut row = Row::new(Tool::Node);
        row.apply(&InstallEvent {
            tool: Tool::Node,
            phase: InstallPhase::Current,
            fraction: None,
            detail: None,
        });
        assert_eq!(row.mark, Mark::Passed);
        assert!(!row.running);
        assert!(row.detail.is_empty());
    }

    #[test]
    fn keeps_the_reason_of_a_failed_tool_and_clears_it_on_the_next_run() {
        let mut row = Row::new(Tool::YtDlp);
        row.apply(&InstallEvent {
            tool: Tool::YtDlp,
            phase: InstallPhase::Failed,
            fraction: None,
            detail: Some(String::from("网络中断")),
        });
        assert_eq!(row.mark, Mark::Failed);
        assert_eq!(row.detail, "网络中断");
        assert!(!row.running);
        row.reset();
        assert_eq!(row.mark, Mark::Pending);
        assert!(row.detail.is_empty());
        row.fail(String::from("无法定位用户数据目录"));
        assert_eq!(row.mark, Mark::Failed);
        assert_eq!(row.detail, "无法定位用户数据目录");
    }
}
