//! why: 启动界面逐工具给红绿灯，四项全绿后停留片刻再淡出淡入到空的主界面。
use cha2hare_backend::fetch::{self, Stage as FetchStage};
use cha2hare_backend::tools::{self, Mark, Tool, ToolReport};
use gpui::{
    Animation, AnimationExt as _, AnyElement, Bounds, BoxShadow, ColorExt as _, Context, Div,
    Entity, PathPromptOptions, QuitMode, Render, Rgba, Task, TitlebarOptions, Window, WindowBounds,
    WindowOptions, colors::Colors, div, point, prelude::*, px, relative, rgb, rgb_to_hsla, rgba,
    size,
};
use gpui_elements::editable_text::{
    EditableTextElement, EditableTextState, StringStorage,
    actions::{DEFAULT_INPUT_CONTEXT, default_bindings},
    text_input,
};
use std::path::Path;
use std::time::Duration;

const WINDOW_WIDTH: f32 = 960.0;

const WINDOW_HEIGHT: f32 = 600.0;

const ROW_WIDTH: f32 = 460.0;

const LAMP_SIZE: f32 = 12.0;

const TOP_BAR_HEIGHT: f32 = 48.0;

const FORM_WIDTH: f32 = 520.0;

const FIELD_LABEL_WIDTH: f32 = 92.0;

const FIELD_HEIGHT: f32 = 34.0;

const PICK_BUTTON_WIDTH: f32 = 84.0;

const TRACK_HEIGHT: f32 = 6.0;

const SWEEP: Duration = Duration::from_millis(1200);

const SWEEP_SPAN: f32 = 0.3;

const SCRIM: u32 = 0x00000059;

const SHADOW: u32 = 0x00000040;

const PASSED: u32 = 0x34c759;

const FAILED: u32 = 0xff3b30;

const POLL_INTERVAL: Duration = Duration::from_millis(40);

const HOLD: Duration = Duration::from_millis(400);

const FADE: Duration = Duration::from_millis(250);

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
}

// why: `Invalid`留在表单里改输入，`Failed`才切到进度视图给原因。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    Form,
    Invalid(String),
    Checking,
    Confirmed,
    Downloading,
    Done,
    Failed(String),
}

impl Phase {
    fn message(&self) -> &str {
        match self {
            Self::Form | Self::Invalid(_) => "",
            Self::Checking => "检查是否为已结束的直播",
            Self::Confirmed => "确认为已结束的直播",
            Self::Downloading => "下载中",
            Self::Done => "下载完成",
            Self::Failed(reason) => reason,
        }
    }

    fn tone(&self, colors: &Colors) -> Rgba {
        match self {
            Self::Failed(_) => rgb(FAILED),
            Self::Done => rgb(PASSED),
            _ => colors.text,
        }
    }

    fn editable(&self) -> bool {
        matches!(self, Self::Form | Self::Invalid(_))
    }
}

// why: 工作线程只回报阶段与最终结果，界面按序落到`Phase`上。
#[derive(Debug)]
enum Signal {
    Stage(FetchStage),
    Finished(std::result::Result<(), String>),
}

// why: 加载弹窗要记住两条路径与上一次确认留下的失败原因。
struct Loading {
    video: Entity<EditableTextState>,
    danmaku: Entity<EditableTextState>,
    error: Option<&'static str>,
}

struct Prepare {
    url: Entity<EditableTextState>,
    dir: Entity<EditableTextState>,
    id: String,
    phase: Phase,
    task: Option<Task<()>>,
}

pub struct Cha2HareApp {
    rows: Vec<Row>,
    stage: Stage,
    modal: Option<Modal>,
    check_task: Option<Task<()>>,
    reveal_task: Option<Task<()>>,
}

impl Default for Cha2HareApp {
    fn default() -> Self {
        Self {
            rows: Tool::ALL.into_iter().map(Row::new).collect(),
            stage: Stage::Checking,
            modal: None,
            check_task: None,
            reveal_task: None,
        }
    }
}

impl Cha2HareApp {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    fn open_load(&mut self, cx: &mut Context<Self>) {
        self.close_modal();
        let video = cx.new(|cx| EditableTextState::new(StringStorage::default(), cx));
        let danmaku = cx.new(|cx| EditableTextState::new(StringStorage::default(), cx));
        self.modal = Some(Modal::Loading(Loading {
            video,
            danmaku,
            error: None,
        }));
    }

    fn open_prepare(&mut self, cx: &mut Context<Self>) {
        self.close_modal();
        let url = cx.new(|cx| EditableTextState::new(StringStorage::default(), cx));
        let dir = cx.new(|cx| EditableTextState::new(StringStorage::default(), cx));
        self.modal = Some(Modal::Prepare(Prepare {
            url,
            dir,
            id: String::new(),
            phase: Phase::Form,
            task: None,
        }));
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

    fn pick_video(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Loading(load)) = self.modal.as_ref() else {
            return;
        };
        let field = load.video.clone();
        self.pick_path(field, false, cx);
    }

    fn pick_danmaku(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Loading(load)) = self.modal.as_ref() else {
            return;
        };
        let field = load.danmaku.clone();
        self.pick_path(field, true, cx);
    }

    fn pick_dir(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Prepare(prepare)) = self.modal.as_ref() else {
            return;
        };
        let field = prepare.dir.clone();
        self.pick_path(field, true, cx);
    }

    // why: 两条路径都合法才收起弹窗，否则把第一处问题留在表单里。
    fn confirm_load(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Loading(load)) = self.modal.as_ref() else {
            return;
        };
        let video = load.video.read(cx).as_str().trim().to_owned();
        let danmaku = load.danmaku.read(cx).as_str().trim().to_owned();
        match invalid_reason(Path::new(&video), Path::new(&danmaku)) {
            None => self.close_modal(),
            Some(reason) => {
                if let Some(Modal::Loading(load)) = self.modal.as_mut() {
                    load.error = Some(reason);
                }
            }
        }
        cx.notify();
    }

    // why: 判定与下载都在工作线程里跑，界面只按到达的阶段切换提示，不阻塞绘制。
    fn confirm_prepare(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Prepare(prepare)) = self.modal.as_mut() else {
            return;
        };
        if !prepare.phase.editable() {
            return;
        }
        let url = prepare.url.read(cx).as_str().trim().to_owned();
        let dir = prepare.dir.read(cx).as_str().trim().to_owned();
        let Some(id) = fetch::youtube_id(&url) else {
            prepare.phase = Phase::Invalid(String::from("地址里没有YouTube ID"));
            cx.notify();
            return;
        };
        if dir.is_empty() {
            prepare.phase = Phase::Invalid(String::from("缺少保存目录"));
            cx.notify();
            return;
        }
        prepare.id = id;
        prepare.phase = Phase::Checking;
        let (sender, receiver) = std::sync::mpsc::channel::<Signal>();
        let worker = std::thread::spawn(move || {
            let outcome = fetch::collect(&url, Path::new(&dir), &mut |stage| {
                let _ = sender.send(Signal::Stage(stage));
            })
            .map(|_| ())
            .map_err(|err| err.to_string());
            let _ = sender.send(Signal::Finished(outcome));
        });
        prepare.task = Some(cx.spawn(async move |this, cx| {
            loop {
                while let Ok(signal) = receiver.try_recv() {
                    this.update(cx, |app, cx| {
                        app.apply_signal(signal);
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
                    app.apply_signal(signal);
                    cx.notify();
                })
                .ok();
            }
        }));
        cx.notify();
    }

    fn apply_signal(&mut self, signal: Signal) {
        let Some(Modal::Prepare(prepare)) = self.modal.as_mut() else {
            return;
        };
        match signal {
            Signal::Stage(FetchStage::Checking) => prepare.phase = Phase::Checking,
            Signal::Stage(FetchStage::Confirmed) => prepare.phase = Phase::Confirmed,
            Signal::Stage(FetchStage::Downloading) => prepare.phase = Phase::Downloading,
            Signal::Finished(Ok(())) => prepare.phase = Phase::Done,
            Signal::Finished(Err(reason)) => prepare.phase = Phase::Failed(reason),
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

    /// why: 检查要跑四个子进程，放后台并发执行，界面主线程只等结果落地再重绘。
    pub fn start_check(&mut self, cx: &mut Context<Self>) {
        self.rows = Tool::ALL.into_iter().map(Row::new).collect();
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
            this.update(cx, |app, cx| app.begin_reveal(cx)).ok();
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
}

impl Render for Cha2HareApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            Stage::Checking => shell.child(self.checklist(&colors)).into_any_element(),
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
                        .child(self.checklist(&colors)),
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

impl Cha2HareApp {
    fn homepage(&self, colors: &Colors, cx: &mut Context<Self>) -> AnyElement {
        let mut page = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(self.top_bar(colors, cx))
            .child(div().flex_1());
        if self.modal_open() {
            page = page.child(self.modal(colors, cx));
        }
        page.into_any_element()
    }

    fn top_bar(&self, colors: &Colors, cx: &mut Context<Self>) -> AnyElement {
        div()
            .h(px(TOP_BAR_HEIGHT))
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .border_b_1()
            .border_color(colors.border)
            .child(ghost_button("设置", colors).id("open-settings"))
            .child(
                ghost_button("准备弹幕", colors)
                    .id("open-prepare")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_prepare(cx);
                        cx.notify();
                    })),
            )
            .child(
                primary_button("加载", colors)
                    .id("open-load")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_load(cx);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    fn modal(&self, colors: &Colors, cx: &mut Context<Self>) -> AnyElement {
        match self.modal.as_ref() {
            Some(Modal::Loading(load)) => self.loading_modal(load, colors, cx),
            Some(Modal::Prepare(prepare)) => self.prepare_modal(prepare, colors, cx),
            None => div().into_any_element(),
        }
    }

    fn scrim(&self, card: AnyElement) -> AnyElement {
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(SCRIM))
            .child(card)
            .into_any_element()
    }

    fn card(&self, width: f32, colors: &Colors) -> Div {
        div()
            .w(px(width))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded_lg()
            .bg(colors.container)
            .border_1()
            .border_color(colors.border)
            .shadow(vec![BoxShadow {
                color: rgba(SHADOW).into(),
                offset: point(px(0.0), px(16.0)),
                blur_radius: px(40.0),
                spread_radius: px(0.0),
                inset: false,
            }])
    }

    fn footer(&self, colors: &Colors, buttons: Vec<AnyElement>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .justify_end()
            .gap_2()
            .px_4()
            .py_3()
            .border_t_1()
            .border_color(colors.border)
            .children(buttons)
            .into_any_element()
    }

    fn loading_modal(&self, load: &Loading, colors: &Colors, cx: &mut Context<Self>) -> AnyElement {
        let buttons = vec![
            ghost_button("取消", colors)
                .id("cancel-load")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.close_modal();
                    cx.notify();
                }))
                .into_any_element(),
            primary_button("确认", colors)
                .id("confirm-load")
                .on_click(cx.listener(|this, _, _, cx| this.confirm_load(cx)))
                .into_any_element(),
        ];
        let card = self
            .card(FORM_WIDTH, colors)
            .child(self.loading_form(load, colors, cx))
            .child(self.footer(colors, buttons));
        self.scrim(card.into_any_element())
    }

    fn loading_form(&self, load: &Loading, colors: &Colors, cx: &mut Context<Self>) -> AnyElement {
        let mut body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(field_label("视频", colors))
                    .child(text_field(
                        "load-video",
                        &load.video,
                        "/path/to/source",
                        colors,
                    ))
                    .child(
                        pick_button("选择文件", colors)
                            .id("pick-video")
                            .on_click(cx.listener(|this, _, _, cx| this.pick_video(cx))),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(field_label("弹幕资源目录", colors))
                    .child(text_field(
                        "load-danmaku",
                        &load.danmaku,
                        "/path/to/danmaku",
                        colors,
                    ))
                    .child(
                        pick_button("选择目录", colors)
                            .id("pick-danmaku")
                            .on_click(cx.listener(|this, _, _, cx| this.pick_danmaku(cx))),
                    ),
            );
        if let Some(reason) = load.error {
            body = body.child(div().text_xs().text_color(rgb(FAILED)).child(reason));
        }
        body.into_any_element()
    }

    fn prepare_modal(
        &self,
        prepare: &Prepare,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let body = if prepare.phase.editable() {
            self.prepare_form(prepare, colors, cx)
        } else {
            self.prepare_progress(prepare, colors)
        };
        let buttons = self.prepare_buttons(prepare, colors, cx);
        let mut card = self.card(FORM_WIDTH, colors).child(body);
        if !buttons.is_empty() {
            card = card.child(self.footer(colors, buttons));
        }
        self.scrim(card.into_any_element())
    }

    fn prepare_form(
        &self,
        prepare: &Prepare,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(field_label("Youtube URL", colors))
                    .child(text_field(
                        "prepare-url",
                        &prepare.url,
                        "https://www.youtube.com/watch?v=...",
                        colors,
                    )),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(field_label("保存目录", colors))
                    .child(text_field(
                        "prepare-dir",
                        &prepare.dir,
                        "/path/to/save",
                        colors,
                    ))
                    .child(
                        ghost_button("选择", colors)
                            .id("pick-dir")
                            .flex_shrink_0()
                            .on_click(cx.listener(|this, _, _, cx| this.pick_dir(cx))),
                    ),
            );
        if let Phase::Invalid(reason) = &prepare.phase {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(rgb(FAILED))
                    .child(reason.clone()),
            );
        }
        body.into_any_element()
    }

    fn prepare_progress(&self, prepare: &Prepare, colors: &Colors) -> AnyElement {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_4()
            .child(div().text_sm().child(format!("Youtube ID: {}", prepare.id)))
            .child(self.progress_track(&prepare.phase, colors))
            .child(
                div()
                    .text_sm()
                    .text_color(prepare.phase.tone(colors))
                    .child(prepare.phase.message().to_owned()),
            )
            .into_any_element()
    }

    fn progress_track(&self, phase: &Phase, colors: &Colors) -> AnyElement {
        let track = div()
            .relative()
            .h(px(TRACK_HEIGHT))
            .w_full()
            .rounded_full()
            .overflow_hidden()
            .bg(colors.separator);
        match phase {
            Phase::Done => track
                .child(div().size_full().rounded_full().bg(rgb(PASSED)))
                .into_any_element(),
            Phase::Failed(_) => track.into_any_element(),
            _ => track
                .child(
                    div()
                        .absolute()
                        .top(px(0.0))
                        .h(px(TRACK_HEIGHT))
                        .w(relative(SWEEP_SPAN))
                        .rounded_full()
                        .bg(colors.selected)
                        .with_animation(
                            "prepare-sweep",
                            Animation::new(SWEEP).repeat(),
                            |bar, delta| bar.left(relative(delta * (1.0 - SWEEP_SPAN))),
                        ),
                )
                .into_any_element(),
        }
    }

    fn prepare_buttons(
        &self,
        prepare: &Prepare,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        match &prepare.phase {
            Phase::Form | Phase::Invalid(_) => vec![
                ghost_button("取消", colors)
                    .id("cancel-prepare")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close_modal();
                        cx.notify();
                    }))
                    .into_any_element(),
                primary_button("确认", colors)
                    .id("confirm-prepare")
                    .on_click(cx.listener(|this, _, _, cx| this.confirm_prepare(cx)))
                    .into_any_element(),
            ],
            Phase::Done | Phase::Failed(_) => vec![
                primary_button("关闭", colors)
                    .id("close-prepare")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close_modal();
                        cx.notify();
                    }))
                    .into_any_element(),
            ],
            Phase::Checking | Phase::Confirmed | Phase::Downloading => Vec::new(),
        }
    }
}

impl Cha2HareApp {
    fn checklist(&self, colors: &Colors) -> AnyElement {
        let rows: Vec<AnyElement> = self.rows.iter().map(|row| self.row(row, colors)).collect();
        div()
            .w(px(ROW_WIDTH))
            .flex()
            .flex_col()
            .children(rows)
            .into_any_element()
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
}

fn ghost_button(label: &'static str, colors: &Colors) -> Div {
    let hover = colors.container;
    div()
        .px_3()
        .py_1p5()
        .rounded_md()
        .text_sm()
        .cursor_pointer()
        .hover_style(move |style| style.bg(hover))
        .child(label)
}

// why: 固定宽度让两行路径的选择按钮右边缘对齐。
fn pick_button(label: &'static str, colors: &Colors) -> Div {
    ghost_button(label, colors)
        .flex()
        .items_center()
        .justify_center()
        .w(px(PICK_BUTTON_WIDTH))
        .flex_shrink_0()
}

fn primary_button(label: &'static str, colors: &Colors) -> Div {
    let selected = colors.selected;
    div()
        .px_3()
        .py_1p5()
        .rounded_md()
        .text_sm()
        .bg(selected)
        .text_color(colors.selected_text)
        .cursor_pointer()
        .hover_style(move |style| style.bg(selected.opacity(0.85)))
        .child(label)
}

fn field_label(label: &'static str, colors: &Colors) -> Div {
    div()
        .w(px(FIELD_LABEL_WIDTH))
        .flex_shrink_0()
        .text_sm()
        .text_color(colors.text)
        .child(label)
}

// why: 两条路径都须指向已存在的对象，按检查顺序返回第一处不满足的原因。
fn invalid_reason(video: &Path, danmaku: &Path) -> Option<&'static str> {
    if video.as_os_str().is_empty() {
        return Some("缺少视频路径");
    }
    if !video.exists() {
        return Some("视频文件不存在");
    }
    if !video.is_file() {
        return Some("视频路径不是文件");
    }
    if danmaku.as_os_str().is_empty() {
        return Some("缺少弹幕资源目录");
    }
    if !danmaku.exists() {
        return Some("弹幕资源目录不存在");
    }
    if !danmaku.is_dir() {
        return Some("弹幕资源目录不是目录");
    }
    None
}

fn text_field(
    id: &'static str,
    state: &Entity<EditableTextState>,
    hint: &'static str,
    colors: &Colors,
) -> EditableTextElement {
    text_input(id)
        .state(state.downgrade())
        .placeholder(hint)
        .flex_1()
        .min_w_0()
        .h(px(FIELD_HEIGHT))
        .px_2()
        .py(px(5.0))
        .rounded_md()
        .border_1()
        .border_color(colors.border)
        .bg(colors.background)
        .text_sm()
        .text_color(colors.text)
        .placeholder_color(colors.disabled)
        .selection_color(rgb_to_hsla(colors.selected.opacity(0.35)))
        .caret_color(rgb_to_hsla(colors.selected))
        .whitespace_nowrap()
        .overflow_x_scroll()
}

/// why: 窗口创建失败时事件循环里仍会继续跑，失败要带出到调用方只能先记下再主动退出。
pub fn run() -> crate::Result<()> {
    let failure: std::rc::Rc<std::cell::RefCell<Option<crate::Error>>> =
        std::rc::Rc::new(std::cell::RefCell::new(None));
    let recorder = std::rc::Rc::clone(&failure);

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
    use super::{Cha2HareApp, Phase, Row, Stage, invalid_reason};
    use cha2hare_backend::tools::{Mark, Tool, ToolReport};
    use std::path::Path;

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
    fn names_every_prepare_state() {
        assert_eq!(Phase::Checking.message(), "检查是否为已结束的直播");
        assert_eq!(Phase::Confirmed.message(), "确认为已结束的直播");
        assert_eq!(Phase::Downloading.message(), "下载中");
        assert_eq!(Phase::Done.message(), "下载完成");
        assert_eq!(
            Phase::Failed(String::from("直播仍在进行")).message(),
            "直播仍在进行"
        );
        assert!(Phase::Form.editable());
        assert!(Phase::Invalid(String::from("地址里没有YouTube ID")).editable());
        assert!(!Phase::Checking.editable());
        assert!(!Phase::Failed(String::from("失败")).editable());
    }

    #[test]
    fn starts_without_a_modal() {
        let app = Cha2HareApp::new();
        assert!(!app.modal_open());
    }

    #[test]
    fn rejects_an_empty_path() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(
            invalid_reason(Path::new(""), manifest),
            Some("缺少视频路径")
        );
        assert_eq!(
            invalid_reason(&manifest.join("Cargo.toml"), Path::new("")),
            Some("缺少弹幕资源目录")
        );
    }

    #[test]
    fn rejects_video_paths_that_are_missing_or_not_files() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(
            invalid_reason(&manifest.join("missing-source.mp4"), manifest),
            Some("视频文件不存在")
        );
        assert_eq!(invalid_reason(manifest, manifest), Some("视频路径不是文件"));
    }

    #[test]
    fn rejects_danmaku_paths_that_are_missing_or_not_directories() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let video = manifest.join("Cargo.toml");
        assert_eq!(
            invalid_reason(&video, &manifest.join("missing-danmaku")),
            Some("弹幕资源目录不存在")
        );
        assert_eq!(invalid_reason(&video, &video), Some("弹幕资源目录不是目录"));
    }

    #[test]
    fn accepts_an_existing_video_and_danmaku_directory() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(invalid_reason(&manifest.join("Cargo.toml"), manifest), None);
    }
}
