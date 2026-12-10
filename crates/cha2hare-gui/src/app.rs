//! why: 启动界面逐工具给红绿灯，四项全绿后停留片刻再淡出淡入到空的主界面。
use cha2hare_backend::fetch::{self, Stage as FetchStage};
use cha2hare_backend::job::{self, Input, Source, Task as JobTask};
use cha2hare_backend::preview::{self, Policy, Sources};
use cha2hare_backend::tools::{self, Mark, Tool, ToolReport};
use cha2hare_backend::{
    Cache, Config, Control, Error as BackendError, FontFace, Geometry, Progress, Settings,
    SystemFont, SystemFonts, source,
};
use cha2hare_player::{VideoPlayer, video_view};
use gpui::{
    Animation, AnimationExt as _, AnyElement, AsyncApp, Bounds, BoxShadow, ColorExt as _, Context,
    DispatchPhase, Div, Entity, MouseButton, PaintQuad, PathBuilder, PathPromptOptions, Pixels,
    Point, QuitMode, Render, Rgba, Subscription, Task, TitlebarOptions, Window, WindowBounds,
    WindowOptions, anchored, canvas, colors::Colors, deferred, div, point, prelude::*, px,
    relative, rgb, rgb_to_hsla, rgba, size,
};
use gpui_elements::editable_text::{
    EditableTextElement, EditableTextState, StringStorage,
    actions::{DEFAULT_INPUT_CONTEXT, default_bindings},
    text_input,
};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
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

const CONTROL_BAR_HEIGHT: f32 = 56.0;

const PLAY_BUTTON_SIZE: f32 = 34.0;

const PLAY_ICON_SIZE: f32 = 16.0;

const SCRUB_HEIGHT: f32 = 22.0;

const RAIL_HEIGHT: f32 = 4.0;

const RAIL_HEIGHT_ACTIVE: f32 = 6.0;

const KNOB_SIZE: f32 = 12.0;

const KNOB_SIZE_ACTIVE: f32 = 16.0;

const KNOB_SHADOW: u32 = 0x0000002e;

const TIME_LABEL_WIDTH: f32 = 92.0;

const TIME_LABEL_OPACITY: f32 = 0.55;

const FONT_MENU_HEIGHT: f32 = 220.0;

const FONT_ROW_HEIGHT: f32 = 26.0;

const MENU_GAP: f32 = 4.0;

const SWEEP: Duration = Duration::from_millis(1200);

const SWEEP_SPAN: f32 = 0.3;

const SCRIM: u32 = 0x00000059;

const SHADOW: u32 = 0x00000040;

const PASSED: u32 = 0x34c759;

const FAILED: u32 = 0xff3b30;

const POLL_INTERVAL: Duration = Duration::from_millis(40);

const DANMAKU_FILE: &str = "danmaku.jsonl";

const SIZE_POLL: Duration = Duration::from_millis(50);

const SIZE_ATTEMPTS: usize = 200;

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
    Render(RenderJob),
    Settings(SettingsForm),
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

// why: 拖动期间只更新预览，松手才提交跳转，避免每次移动都打断解码。
struct Scrub {
    bounds: Bounds<Pixels>,
    fraction: f32,
}

impl Scrub {
    fn new(bounds: Bounds<Pixels>, position: Point<Pixels>) -> Self {
        Self {
            bounds,
            fraction: track_fraction(bounds, position),
        }
    }

    fn drag(&mut self, position: Point<Pixels>) -> bool {
        let fraction = track_fraction(self.bounds, position);
        if fraction == self.fraction {
            return false;
        }
        self.fraction = fraction;
        true
    }

    fn target(&self, duration: Duration) -> Duration {
        duration.mul_f32(self.fraction)
    }
}

struct Prepare {
    url: Entity<EditableTextState>,
    dir: Entity<EditableTextState>,
    id: String,
    phase: Phase,
    task: Option<Task<()>>,
}

// why: 渲染要先选成品目录与文件名再开跑，阶段与百分比都由工作线程回报，表单与进度共用同一个框。
struct RenderJob {
    dir: Entity<EditableTextState>,
    name: Entity<EditableTextState>,
    output: PathBuf,
    control: Control,
    phase: RenderPhase,
    task: Option<Task<()>>,
}

// why: 只有部分阶段带得出百分比，进度条据此在确定条与扫描条之间切换。
#[derive(Debug, Clone)]
enum RenderPhase {
    Form,
    Invalid(String),
    Running(Progress),
    Cancelling,
    Cancelled,
    Done,
    Failed(String),
}

impl RenderPhase {
    fn message(&self) -> String {
        match self {
            Self::Form | Self::Invalid(_) => String::new(),
            Self::Running(progress) => match progress.fraction() {
                Some(fraction) => format!("{} {:.0}%", progress.label(), fraction * 100.0),
                None => String::from(progress.label()),
            },
            Self::Cancelling => String::from("正在取消"),
            Self::Cancelled => String::from("已取消"),
            Self::Done => String::from("渲染完成"),
            Self::Failed(reason) => reason.clone(),
        }
    }

    fn tone(&self, colors: &Colors) -> Rgba {
        match self {
            Self::Failed(_) => rgb(FAILED),
            Self::Done => rgb(PASSED),
            Self::Cancelled => colors.disabled,
            _ => colors.text,
        }
    }

    fn editable(&self) -> bool {
        matches!(self, Self::Form | Self::Invalid(_))
    }
}

// why: 工作线程只回报进度与最终结果，取消是独立结果，界面才能与失败区别对待。
#[derive(Debug)]
enum RenderSignal {
    Progress(Progress),
    Finished(std::result::Result<(), String>),
    Cancelled,
}

// why: 字体既是设置项又是预览的必需输入，弹窗只负责从系统字体名里挑一个。
struct SettingsForm {
    fonts: Vec<SystemFont>,
    selected: Option<usize>,
    open: bool,
    filter: Entity<EditableTextState>,
    _filter_sub: Subscription,
    anchor: Rc<Cell<Option<Bounds<Pixels>>>>,
    error: Option<&'static str>,
}

impl SettingsForm {
    fn new(filter: Entity<EditableTextState>, subscription: Subscription) -> Self {
        Self {
            fonts: Vec::new(),
            selected: None,
            open: false,
            filter,
            _filter_sub: subscription,
            anchor: Rc::new(Cell::new(None)),
            error: None,
        }
    }

    fn fill(&mut self, fonts: &[SystemFont], family: Option<&str>) {
        self.fonts = fonts.to_vec();
        self.selected =
            family.and_then(|name| self.fonts.iter().position(|font| font.family == name));
    }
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

    // why: 默认落在源视频所在目录，文件名另带后缀，不会覆盖原片。
    fn open_render(&mut self, cx: &mut Context<Self>) {
        self.close_modal();
        let dir = cx.new(|cx| EditableTextState::new(StringStorage::default(), cx));
        let name = cx.new(|cx| EditableTextState::new(StringStorage::default(), cx));
        if let Some(video) = self.video.as_deref() {
            if let Some(parent) = video.parent() {
                dir.update(cx, |state, cx| state.emplace(&parent.to_string_lossy(), cx));
            }
            name.update(cx, |state, cx| state.emplace(&output_name(video), cx));
        }
        self.modal = Some(Modal::Render(RenderJob {
            dir,
            name,
            output: PathBuf::new(),
            control: Control::new(),
            phase: RenderPhase::Form,
            task: None,
        }));
    }

    fn open_video(&mut self, path: PathBuf, danmaku: Option<PathBuf>, cx: &mut Context<Self>) {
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
    fn start_preview(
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

    // why: 打开时把当前字体对应的字体名选上，用户不必在几百个名字里再找一遍。
    fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.close_modal();
        let filter = cx.new(|cx| EditableTextState::new(StringStorage::default(), cx));
        let subscription = cx.observe(&filter, |_, _, cx| cx.notify());
        let form = SettingsForm::new(filter, subscription);
        self.modal = Some(Modal::Settings(form));
        if let Some(fonts) = self.fonts.as_ref() {
            let family = self.font.as_ref().and_then(|face| fonts.family_of(face));
            if let Some(Modal::Settings(form)) = self.modal.as_mut() {
                form.fill(fonts.families(), family);
            }
        } else {
            self.scan_fonts(cx);
        }
    }

    // why: 列全部系统字体要读几百个文件头，放后台扫，界面先开着等结果填进来。
    fn scan_fonts(&mut self, cx: &mut Context<Self>) {
        if self.fonts_task.is_some() {
            return;
        }
        let current = self.font.clone();
        self.fonts_task = Some(cx.spawn(async move |this, cx| {
            let (fonts, family) = cx
                .background_executor()
                .spawn(async move {
                    let fonts = SystemFonts::installed();
                    let family = current
                        .as_ref()
                        .and_then(|face| fonts.family_of(face))
                        .map(str::to_owned);
                    (fonts, family)
                })
                .await;
            this.update(cx, |app, cx| {
                if let Some(Modal::Settings(form)) = app.modal.as_mut() {
                    form.fill(fonts.families(), family.as_deref());
                }
                app.fonts = Some(fonts);
                app.fonts_task = None;
                cx.notify();
            })
            .ok();
        }));
    }

    fn toggle_font_menu(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Settings(form)) = self.modal.as_mut() else {
            return;
        };
        form.open = !form.open;
        if form.open {
            form.error = None;
        } else {
            form.filter.update(cx, |state, cx| state.emplace("", cx));
        }
        cx.notify();
    }

    fn dismiss_font_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(Modal::Settings(form)) = self.modal.as_mut() else {
            return;
        };
        if form
            .anchor
            .get()
            .is_some_and(|anchor| anchor.contains(&position))
        {
            return;
        }
        form.open = false;
        cx.notify();
    }

    fn choose_font(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(Modal::Settings(form)) = self.modal.as_mut() else {
            return;
        };
        form.selected = Some(at);
        form.open = false;
        form.filter.update(cx, |state, cx| state.emplace("", cx));
        cx.notify();
    }

    // why: 没选字体就是清空，选中的文件必须还在，否则停在表单里等用户改。
    fn confirm_settings(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Settings(form)) = self.modal.as_ref() else {
            return;
        };
        let chosen = form
            .selected
            .and_then(|at| form.fonts.get(at))
            .map(|font| font.face.clone());
        if chosen.is_none() && self.fonts.is_none() {
            self.close_modal();
            return;
        }
        if let Some(reason) = chosen.as_ref().and_then(|face| font_reason(&face.path)) {
            if let Some(Modal::Settings(form)) = self.modal.as_mut() {
                form.error = Some(reason);
            }
            cx.notify();
            return;
        }
        self.font = chosen;
        self.store_font();
        self.close_modal();
        if self.font.is_some()
            && let (Some(player), Some(chats)) = (self.player.clone(), self.chats.clone())
        {
            self.preview_error = None;
            self.start_preview(player, chats, cx);
        }
        cx.notify();
    }

    // why: 字体是唯一要跨启动记住的设置，写失败不拦界面，下次打开只是回到未设置。
    fn store_font(&self) {
        let Some(path) = Settings::path() else {
            return;
        };
        let settings = Settings {
            font: self.font.clone(),
        };
        let _ = settings.save(&path);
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

    fn pick_render_dir(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Render(render)) = self.modal.as_ref() else {
            return;
        };
        let field = render.dir.clone();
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
            None => {
                self.close_modal();
                self.open_video(PathBuf::from(&video), Some(PathBuf::from(&danmaku)), cx);
            }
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

    // why: 目录与输入都在开跑前一次校验，成品名由源视频派生，输出不会覆盖原片。
    fn confirm_render(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Render(render)) = self.modal.as_ref() else {
            return;
        };
        if !render.phase.editable() {
            return;
        }
        let dir = render.dir.read(cx).as_str().trim().to_owned();
        let name = render.name.read(cx).as_str().trim().to_owned();
        let (input, output) = match self.render_input(&dir, &name) {
            Ok(pair) => pair,
            Err(reason) => {
                if let Some(Modal::Render(render)) = self.modal.as_mut() {
                    render.phase = RenderPhase::Invalid(reason);
                }
                cx.notify();
                return;
            }
        };
        let task = JobTask::video(input, output.clone());
        let cache = self.cache.clone().unwrap_or_else(|| Cache::new("."));
        let (sender, receiver) = std::sync::mpsc::channel::<RenderSignal>();
        let Some(Modal::Render(render)) = self.modal.as_mut() else {
            return;
        };
        let control = render.control.clone();
        render.output = output;
        render.phase = RenderPhase::Running(Progress::Probing);
        let worker = std::thread::spawn(move || {
            let outcome = match job::run(task, cache, control, &mut |progress| {
                let _ = sender.send(RenderSignal::Progress(progress));
            }) {
                Ok(_) => RenderSignal::Finished(Ok(())),
                Err(BackendError::Cancelled) => RenderSignal::Cancelled,
                Err(err) => RenderSignal::Finished(Err(err.to_string())),
            };
            let _ = sender.send(outcome);
        });
        render.task = Some(cx.spawn(async move |this, cx| {
            loop {
                while let Ok(signal) = receiver.try_recv() {
                    this.update(cx, |app, cx| {
                        app.apply_render_signal(signal);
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
                    app.apply_render_signal(signal);
                    cx.notify();
                })
                .ok();
            }
        }));
        cx.notify();
    }

    fn render_input(&self, dir: &str, name: &str) -> std::result::Result<(Input, PathBuf), String> {
        if dir.is_empty() {
            return Err(String::from("缺少输出目录"));
        }
        if let Some(reason) = file_name_reason(name) {
            return Err(reason.to_owned());
        }
        let dir = Path::new(dir);
        if !dir.exists() {
            return Err(String::from("输出目录不存在"));
        }
        if !dir.is_dir() {
            return Err(String::from("输出目录不是目录"));
        }
        let Some(video) = self.video.clone() else {
            return Err(String::from("没有可渲染的视频"));
        };
        let Some(font) = self.font.clone() else {
            return Err(String::from("字体未设置"));
        };
        let Some(chats) = self.chats.clone() else {
            return Err(String::from("缺少弹幕记录"));
        };
        let output = dir.join(name);
        let input = Input {
            chats,
            font,
            source: Source::Video(video),
            emoji: None,
            subtitle: None,
            config: Config::default(),
        };
        Ok((input, output))
    }

    fn cancel_render(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Render(render)) = self.modal.as_mut() else {
            return;
        };
        if !matches!(render.phase, RenderPhase::Running(_)) {
            return;
        }
        render.control.cancel();
        render.phase = RenderPhase::Cancelling;
        cx.notify();
    }

    fn apply_render_signal(&mut self, signal: RenderSignal) {
        let Some(Modal::Render(render)) = self.modal.as_mut() else {
            return;
        };
        match signal {
            RenderSignal::Progress(progress) => {
                if !matches!(render.phase, RenderPhase::Cancelling) {
                    render.phase = RenderPhase::Running(progress);
                }
            }
            RenderSignal::Cancelled => render.phase = RenderPhase::Cancelled,
            RenderSignal::Finished(Ok(())) => render.phase = RenderPhase::Done,
            RenderSignal::Finished(Err(reason)) => render.phase = RenderPhase::Failed(reason),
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
            .child(self.stage_area(colors, cx));
        if self.modal_open() {
            page = page.child(self.modal(colors, cx));
        }
        page.into_any_element()
    }

    fn stage_area(&self, colors: &Colors, cx: &mut Context<Self>) -> AnyElement {
        let Some(player) = self.player.clone() else {
            return div().flex_1().into_any_element();
        };
        div()
            .flex_1()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(0x000000))
                    .child(video_view(player).size_full()),
            )
            .child(self.playback(colors, cx))
            .into_any_element()
    }

    fn playback(&self, colors: &Colors, cx: &mut Context<Self>) -> AnyElement {
        let Some(player) = &self.player else {
            return div().into_any_element();
        };
        let (playing, position, progress, duration, problem) = {
            let player = player.read(cx);
            (
                player.is_playing(),
                player.position(),
                player.progress(),
                player.duration(),
                player.error().or(player.warning()).map(str::to_owned),
            )
        };
        let fraction = self.scrub.as_ref().map_or(progress, |scrub| scrub.fraction);
        let active = self.track_hovered || self.scrub.is_some();
        let mut bar = div()
            .h(px(CONTROL_BAR_HEIGHT))
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_4()
            .px_5()
            .bg(colors.container)
            .border_t_1()
            .border_color(colors.border);
        if let Some(problem) = problem {
            bar = bar.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(rgb(FAILED))
                    .child(problem),
            );
        }
        if let Some(error) = &self.preview_error {
            bar = bar.child(
                div()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(rgb(FAILED))
                    .child(error.clone()),
            );
        }
        bar.child(
            transport_button(playing, colors)
                .id("toggle-play")
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(player) = &this.player {
                        player.update(cx, |player, cx| player.toggle(cx));
                    }
                })),
        )
        .child(self.scrub_track(fraction, active, duration.is_some(), colors, cx))
        .child(self.time_label(position, duration, colors))
        .into_any_element()
    }

    fn time_label(
        &self,
        position: Duration,
        duration: Option<Duration>,
        colors: &Colors,
    ) -> AnyElement {
        let Some(duration) = duration else {
            return div().into_any_element();
        };
        let current = self
            .scrub
            .as_ref()
            .map_or(position, |scrub| scrub.target(duration));
        let tone = if self.scrub.is_some() {
            colors.text
        } else {
            colors.text.opacity(TIME_LABEL_OPACITY)
        };
        div()
            .min_w(px(TIME_LABEL_WIDTH))
            .flex_shrink_0()
            .text_right()
            .text_xs()
            .text_color(tone)
            .child(format!(
                "{} / {}",
                format_time(current),
                format_time(duration)
            ))
            .into_any_element()
    }

    fn scrub_track(
        &self,
        fraction: f32,
        active: bool,
        enabled: bool,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rail = if active {
            RAIL_HEIGHT_ACTIVE
        } else {
            RAIL_HEIGHT
        };
        let knob = if active { KNOB_SIZE_ACTIVE } else { KNOB_SIZE };
        let mut track = div()
            .id("scrub-track")
            .relative()
            .flex_1()
            .min_w(px(80.0))
            .h(px(SCRUB_HEIGHT))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px((SCRUB_HEIGHT - rail) * 0.5))
                    .h(px(rail))
                    .rounded_full()
                    .bg(colors.disabled.opacity(0.5)),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px((SCRUB_HEIGHT - rail) * 0.5))
                    .h(px(rail))
                    .w(relative(fraction))
                    .rounded_full()
                    .bg(colors.selected),
            );
        if !enabled {
            return track.into_any_element();
        }
        let app = cx.entity().downgrade();
        track = track
            .cursor_pointer()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.track_hovered != *hovered {
                    this.track_hovered = *hovered;
                    cx.notify();
                }
            }))
            .on_mouse_down_all({
                let app = app.clone();
                move |event, phase, hitbox, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && event.button == MouseButton::Left
                        && hitbox.is_hovered(window)
                    {
                        let bounds = hitbox.bounds;
                        let position = event.position;
                        app.update(cx, |this, cx| this.begin_scrub(bounds, position, cx))
                            .ok();
                    }
                }
            })
            .on_mouse_move_all(move |event, phase, _, _, cx| {
                if phase == DispatchPhase::Bubble && event.pressed_button == Some(MouseButton::Left)
                {
                    let position = event.position;
                    app.update(cx, |this, cx| this.move_scrub(position, cx))
                        .ok();
                }
            });
        track = track
            .on_mouse_up_all({
                let app = cx.entity().downgrade();
                move |event, phase, _, _, cx| {
                    if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                        let position = event.position;
                        app.update(cx, |this, cx| this.finish_scrub(position, cx))
                            .ok();
                    }
                }
            })
            .child(
                div()
                    .absolute()
                    .left(relative(fraction))
                    .top(px((SCRUB_HEIGHT - knob) * 0.5))
                    .ml(px(-knob * 0.5))
                    .size(px(knob))
                    .rounded_full()
                    .bg(colors.selected_text)
                    .shadow(vec![BoxShadow {
                        color: rgba(KNOB_SHADOW).into(),
                        offset: point(px(0.0), px(1.0)),
                        blur_radius: px(4.0),
                        spread_radius: px(0.0),
                        inset: false,
                    }])
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .size(px(knob * 0.55))
                            .rounded_full()
                            .bg(colors.selected),
                    ),
            );
        track.into_any_element()
    }

    fn begin_scrub(
        &mut self,
        bounds: Bounds<Pixels>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let seekable = self
            .player
            .as_ref()
            .is_some_and(|player| player.read(cx).duration().is_some());
        if !seekable {
            return;
        }
        self.scrub = Some(Scrub::new(bounds, position));
        cx.notify();
    }

    fn move_scrub(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(scrub) = self.scrub.as_mut() else {
            return;
        };
        if scrub.drag(position) {
            cx.notify();
        }
    }

    fn finish_scrub(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(mut scrub) = self.scrub.take() else {
            return;
        };
        let Some(player) = self.player.clone() else {
            return;
        };
        let Some(duration) = player.read(cx).duration() else {
            return;
        };
        scrub.drag(position);
        player.update(cx, |player, cx| {
            player.seek(scrub.target(duration), cx);
        });
        cx.notify();
    }

    fn top_bar(&self, colors: &Colors, cx: &mut Context<Self>) -> AnyElement {
        let loaded = self.loaded(cx);
        let load = if loaded {
            secondary_button("加载", colors)
        } else {
            primary_button("加载", colors)
        };
        let mut bar = div()
            .h(px(TOP_BAR_HEIGHT))
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .border_b_1()
            .border_color(colors.border)
            .child(
                ghost_button("设置", colors)
                    .id("open-settings")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_settings(cx);
                        cx.notify();
                    })),
            )
            .child(
                ghost_button("准备弹幕", colors)
                    .id("open-prepare")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_prepare(cx);
                        cx.notify();
                    })),
            )
            .child(load.id("open-load").on_click(cx.listener(|this, _, _, cx| {
                this.open_load(cx);
                cx.notify();
            })));
        if loaded {
            bar = bar.child(primary_button("渲染", colors).id("open-render").on_click(
                cx.listener(|this, _, _, cx| {
                    this.open_render(cx);
                    cx.notify();
                }),
            ));
        }
        bar.into_any_element()
    }

    // why: 视频解码就绪且弹幕可用时，主操作才从加载移到渲染。
    fn loaded(&self, cx: &Context<Self>) -> bool {
        let Some(player) = &self.player else {
            return false;
        };
        let player = player.read(cx);
        self.chats.is_some()
            && self.preview_error.is_none()
            && player.error().is_none()
            && player.duration().is_some()
    }

    fn modal(&self, colors: &Colors, cx: &mut Context<Self>) -> AnyElement {
        match self.modal.as_ref() {
            Some(Modal::Loading(load)) => self.loading_modal(load, colors, cx),
            Some(Modal::Prepare(prepare)) => self.prepare_modal(prepare, colors, cx),
            Some(Modal::Render(render)) => self.render_modal(render, colors, cx),
            Some(Modal::Settings(settings)) => self.settings_modal(settings, colors, cx),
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

    fn settings_modal(
        &self,
        settings: &SettingsForm,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .child(self.font_row(settings, colors, cx));
        if let Some(reason) = settings.error {
            body = body.child(div().text_xs().text_color(rgb(FAILED)).child(reason));
        }
        let buttons = vec![
            ghost_button("取消", colors)
                .id("cancel-settings")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.close_modal();
                    cx.notify();
                }))
                .into_any_element(),
            primary_button("确定", colors)
                .id("confirm-settings")
                .on_click(cx.listener(|this, _, _, cx| this.confirm_settings(cx)))
                .into_any_element(),
        ];
        let card = self
            .card(FORM_WIDTH, colors)
            .child(body)
            .child(self.footer(colors, buttons));
        self.scrim(card.into_any_element())
    }

    fn font_row(
        &self,
        settings: &SettingsForm,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = settings
            .selected
            .and_then(|at| settings.fonts.get(at))
            .map(|font| font.family.clone());
        let anchor = settings.anchor.clone();
        let field = div()
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .child(field_label("字体", colors))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h(px(FIELD_HEIGHT))
                    .items_center()
                    .gap_2()
                    .px_2()
                    .rounded_md()
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.background)
                    .cursor_pointer()
                    .hover_style(move |style| style.border_color(colors.selected))
                    .id("font-trigger")
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_font_menu(cx)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .child(current.unwrap_or_default()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_sm()
                            .text_color(colors.disabled)
                            .child("▾"),
                    )
                    .child(
                        canvas(
                            move |bounds, _, _| anchor.set(Some(bounds)),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    ),
            );
        let mut row = div().relative().w_full().child(field);
        if settings.open
            && let Some(anchor) = settings.anchor.get()
        {
            row = row.child(self.font_menu(settings, anchor, colors, cx));
        }
        row.into_any_element()
    }

    fn font_menu(
        &self,
        settings: &SettingsForm,
        anchor: Bounds<Pixels>,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let query = settings.filter.read(cx).as_str().trim().to_lowercase();
        let visible: Vec<usize> = settings
            .fonts
            .iter()
            .enumerate()
            .filter(|(_, font)| query.is_empty() || font.family.to_lowercase().contains(&query))
            .map(|(at, _)| at)
            .collect();
        let list_height = (visible.len() as f32 * FONT_ROW_HEIGHT).min(FONT_MENU_HEIGHT);
        let options: Vec<AnyElement> = visible
            .into_iter()
            .map(|at| self.font_option(settings, at, colors, cx))
            .collect();
        let menu = div()
            .w(anchor.size.width)
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .bg(colors.container)
            .occlude()
            .shadow(vec![BoxShadow {
                color: rgba(SHADOW).into(),
                offset: point(px(0.0), px(8.0)),
                blur_radius: px(24.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .on_mouse_down_out(cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                this.dismiss_font_menu(event.position, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .p_2()
                    .border_b_1()
                    .border_color(colors.separator)
                    .child(text_field(
                        "font-filter",
                        &settings.filter,
                        "搜索字体",
                        colors,
                    )),
            )
            .child(
                div()
                    .id("font-list")
                    .h(px(list_height))
                    .w_full()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .children(options),
            );
        deferred(
            anchored()
                .position(point(
                    anchor.origin.x,
                    anchor.origin.y + anchor.size.height + px(MENU_GAP),
                ))
                .snap_to_window()
                .child(menu),
        )
        .priority(1)
        .into_any_element()
    }

    fn font_option(
        &self,
        settings: &SettingsForm,
        at: usize,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(font) = settings.fonts.get(at) else {
            return div().into_any_element();
        };
        let label = font.family.clone();
        let row = div()
            .id(gpui::ElementId::named_usize("font-option", at))
            .w_full()
            .h(px(FONT_ROW_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .px_2()
            .text_sm()
            .cursor_pointer()
            .hover_style(move |style| style.bg(colors.container))
            .child(div().min_w_0().truncate().child(label));
        let row = if settings.selected == Some(at) {
            row.bg(colors.selected.opacity(0.18))
        } else {
            row
        };
        row.on_click(cx.listener(move |this, _, _, cx| this.choose_font(at, cx)))
            .into_any_element()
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

    fn render_modal(
        &self,
        render: &RenderJob,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let body = if render.phase.editable() {
            self.render_form(render, colors, cx)
        } else {
            self.render_progress(render, colors)
        };
        let buttons = self.render_buttons(&render.phase, colors, cx);
        let mut card = self.card(FORM_WIDTH, colors).child(body);
        if !buttons.is_empty() {
            card = card.child(self.footer(colors, buttons));
        }
        self.scrim(card.into_any_element())
    }

    fn render_form(
        &self,
        render: &RenderJob,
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
                    .child(field_label("输出目录", colors))
                    .child(text_field(
                        "render-dir",
                        &render.dir,
                        "/path/to/output",
                        colors,
                    ))
                    .child(
                        ghost_button("选择", colors)
                            .id("pick-render-dir")
                            .flex_shrink_0()
                            .on_click(cx.listener(|this, _, _, cx| this.pick_render_dir(cx))),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(field_label("文件名", colors))
                    .child(text_field(
                        "render-name",
                        &render.name,
                        "source.cha2hare.mp4",
                        colors,
                    )),
            );
        if let RenderPhase::Invalid(reason) = &render.phase {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(rgb(FAILED))
                    .child(reason.clone()),
            );
        }
        body.into_any_element()
    }

    fn render_progress(&self, render: &RenderJob, colors: &Colors) -> AnyElement {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_4()
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .child(render.output.display().to_string()),
            )
            .child(self.render_track(&render.phase, colors))
            .child(
                div()
                    .text_sm()
                    .text_color(render.phase.tone(colors))
                    .child(render.phase.message()),
            )
            .into_any_element()
    }

    fn render_track(&self, phase: &RenderPhase, colors: &Colors) -> AnyElement {
        let track = div()
            .relative()
            .h(px(TRACK_HEIGHT))
            .w_full()
            .rounded_full()
            .overflow_hidden()
            .bg(colors.separator);
        match phase {
            RenderPhase::Done => track
                .child(div().size_full().rounded_full().bg(rgb(PASSED)))
                .into_any_element(),
            RenderPhase::Failed(_)
            | RenderPhase::Cancelled
            | RenderPhase::Form
            | RenderPhase::Invalid(_) => track.into_any_element(),
            RenderPhase::Running(progress) => match progress.fraction() {
                Some(fraction) => track
                    .child(
                        div()
                            .h(px(TRACK_HEIGHT))
                            .w(relative(fraction as f32))
                            .rounded_full()
                            .bg(colors.selected),
                    )
                    .into_any_element(),
                None => track.child(self.render_sweep(colors)).into_any_element(),
            },
            RenderPhase::Cancelling => track.child(self.render_sweep(colors)).into_any_element(),
        }
    }

    fn render_sweep(&self, colors: &Colors) -> AnyElement {
        div()
            .absolute()
            .top(px(0.0))
            .h(px(TRACK_HEIGHT))
            .w(relative(SWEEP_SPAN))
            .rounded_full()
            .bg(colors.selected)
            .with_animation(
                "render-sweep",
                Animation::new(SWEEP).repeat(),
                |bar, delta| bar.left(relative(delta * (1.0 - SWEEP_SPAN))),
            )
            .into_any_element()
    }

    fn render_buttons(
        &self,
        phase: &RenderPhase,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        match phase {
            RenderPhase::Form | RenderPhase::Invalid(_) => vec![
                ghost_button("取消", colors)
                    .id("dismiss-render")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close_modal();
                        cx.notify();
                    }))
                    .into_any_element(),
                primary_button("确认", colors)
                    .id("confirm-render")
                    .on_click(cx.listener(|this, _, _, cx| this.confirm_render(cx)))
                    .into_any_element(),
            ],
            RenderPhase::Running(_) => vec![
                ghost_button("取消渲染", colors)
                    .id("cancel-render")
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_render(cx)))
                    .into_any_element(),
            ],
            RenderPhase::Done | RenderPhase::Cancelled | RenderPhase::Failed(_) => vec![
                primary_button("关闭", colors)
                    .id("close-render")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close_modal();
                        cx.notify();
                    }))
                    .into_any_element(),
            ],
            RenderPhase::Cancelling => Vec::new(),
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

// why: 中性底色，和主按钮并排时退到次要位置。
fn secondary_button(label: &'static str, colors: &Colors) -> Div {
    let hover = colors.selected.opacity(0.18);
    div()
        .px_3()
        .py_1p5()
        .rounded_md()
        .text_sm()
        .bg(colors.container)
        .cursor_pointer()
        .hover_style(move |style| style.bg(hover))
        .child(label)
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

fn transport_button(playing: bool, colors: &Colors) -> Div {
    let accent = colors.selected;
    div()
        .size(px(PLAY_BUTTON_SIZE))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(accent)
        .cursor_pointer()
        .hover_style(move |style| style.bg(accent.opacity(0.85)))
        .child(transport_icon(playing, colors.selected_text))
}

// why: 图标用矢量绘制，小尺寸下比字形更锐利。
fn transport_icon(playing: bool, color: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let origin = bounds.origin;
            let width = bounds.size.width;
            let height = bounds.size.height;
            if playing {
                let bar = width * 0.3;
                let gap = width * 0.18;
                let left = origin.x + (width - bar * 2.0 - gap) * 0.5;
                for offset in [px(0.0), bar + gap] {
                    window.paint_quad(
                        PaintQuad::new(Bounds::new(
                            point(left + offset, origin.y),
                            size(bar, height),
                        ))
                        .background(color)
                        .corner_radii(bar * 0.35),
                    );
                }
            } else {
                let mut path = PathBuilder::fill();
                path.move_to(point(origin.x + width * 0.22, origin.y));
                path.line_to(point(origin.x + width * 0.22, origin.y + height));
                path.line_to(point(origin.x + width * 0.86, origin.y + height * 0.5));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .size(px(PLAY_ICON_SIZE))
}

fn track_fraction(bounds: Bounds<Pixels>, position: Point<Pixels>) -> f32 {
    if bounds.size.width <= px(0.0) {
        return 0.0;
    }
    ((position.x - bounds.origin.x) / bounds.size.width).clamp(0.0, 1.0)
}

fn format_time(time: Duration) -> String {
    let total = time.as_secs();
    let (hours, minutes, seconds) = (total / 3600, total % 3600 / 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

fn field_label(label: &'static str, colors: &Colors) -> Div {
    div()
        .w(px(FIELD_LABEL_WIDTH))
        .flex_shrink_0()
        .text_sm()
        .text_color(colors.text)
        .child(label)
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

// why: 字体只在这里校验路径，能否解析留给载入字体时的错误处理。
fn font_reason(font: &Path) -> Option<&'static str> {
    if font.as_os_str().is_empty() {
        return None;
    }
    if !font.exists() {
        return Some("字体文件不存在");
    }
    if !font.is_file() {
        return Some("字体路径不是文件");
    }
    None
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

// why: 默认文件名由源文件名派生并加后缀，选到源视频所在目录时不会覆盖原片。
fn output_name(video: &Path) -> String {
    let stem = video.file_stem().map_or_else(
        || String::from("output"),
        |stem| stem.to_string_lossy().into_owned(),
    );
    format!("{stem}.cha2hare.mp4")
}

// why: 文件名只允许落在所选目录里，后缀写死为mp4，避免ffmpeg按容器猜错格式。
fn file_name_reason(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return Some("缺少文件名");
    }
    let path = Path::new(name);
    if path.components().count() != 1 || path.file_name().is_none() {
        return Some("文件名不能包含路径");
    }
    if !path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("mp4"))
    {
        return Some("文件名需以 .mp4 结尾");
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
    #![allow(clippy::unwrap_used, reason = "测试中失败应立即panic")]
    use super::{
        Cha2HareApp, Phase, RenderPhase, Row, Scrub, Stage, file_name_reason, font_reason,
        format_time, invalid_reason, output_name, track_fraction,
    };
    use cha2hare_backend::FontFace;
    use cha2hare_backend::Progress;
    use cha2hare_backend::tools::{Mark, Tool, ToolReport};
    use gpui::{Bounds, point, px, size};
    use std::path::Path;
    use std::time::Duration;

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
    fn names_every_render_state() {
        assert!(RenderPhase::Form.message().is_empty());
        assert_eq!(RenderPhase::Running(Progress::Probing).message(), "探测");
        assert_eq!(
            RenderPhase::Running(Progress::Rendering {
                frames: 25,
                total: 100,
                seconds: 1.0,
                fps: 30.0,
            })
            .message(),
            "渲染 25%"
        );
        assert_eq!(RenderPhase::Cancelling.message(), "正在取消");
        assert_eq!(RenderPhase::Cancelled.message(), "已取消");
        assert_eq!(RenderPhase::Done.message(), "渲染完成");
        assert_eq!(
            RenderPhase::Failed(String::from("编码失败")).message(),
            "编码失败"
        );
        assert!(RenderPhase::Form.editable());
        assert!(RenderPhase::Invalid(String::from("缺少输出目录")).editable());
        assert!(!RenderPhase::Running(Progress::Probing).editable());
        assert!(!RenderPhase::Cancelling.editable());
        assert!(!RenderPhase::Cancelled.editable());
        assert!(!RenderPhase::Done.editable());
    }

    #[test]
    fn derives_the_default_output_name_from_the_source_video() {
        assert_eq!(
            output_name(Path::new("/media/直播一.mp4")),
            "直播一.cha2hare.mp4"
        );
        assert_eq!(output_name(Path::new("/")), "output.cha2hare.mp4");
    }

    #[test]
    fn accepts_mp4_names_that_stay_inside_the_output_directory() {
        assert_eq!(file_name_reason("正片.mp4"), None);
        assert_eq!(file_name_reason("clip.MP4"), None);
    }

    #[test]
    fn rejects_file_names_that_are_empty_or_escape_the_directory() {
        assert_eq!(file_name_reason(""), Some("缺少文件名"));
        assert_eq!(file_name_reason("../clip.mp4"), Some("文件名不能包含路径"));
        assert_eq!(file_name_reason("sub/clip.mp4"), Some("文件名不能包含路径"));
        assert_eq!(file_name_reason("."), Some("文件名不能包含路径"));
        assert_eq!(file_name_reason("clip"), Some("文件名需以 .mp4 结尾"));
    }

    #[test]
    fn rejects_an_empty_render_directory() {
        let app = Cha2HareApp::new();
        assert_eq!(
            app.render_input("", "clip.mp4").unwrap_err(),
            "缺少输出目录"
        );
    }

    #[test]
    fn rejects_render_directories_that_are_missing_or_not_directories() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let app = Cha2HareApp::new();
        assert_eq!(
            app.render_input(
                &manifest.join("missing-output").to_string_lossy(),
                "clip.mp4"
            )
            .unwrap_err(),
            "输出目录不存在"
        );
        assert_eq!(
            app.render_input(&manifest.join("Cargo.toml").to_string_lossy(), "clip.mp4")
                .unwrap_err(),
            "输出目录不是目录"
        );
    }

    #[test]
    fn builds_a_render_input_from_the_loaded_video() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut app = Cha2HareApp::new();
        app.video = Some(manifest.join("source.mp4"));
        app.font = Some(FontFace::new(manifest.join("font.ttf")));
        app.chats = Some(manifest.join("danmaku.jsonl"));
        let name = output_name(manifest.join("source.mp4").as_path());
        let (input, output) = app
            .render_input(&manifest.to_string_lossy(), &name)
            .unwrap();
        assert_eq!(output, manifest.join("source.cha2hare.mp4"));
        assert_eq!(input.chats, manifest.join("danmaku.jsonl"));
        assert_eq!(
            input.source.video(),
            Some(manifest.join("source.mp4").as_path())
        );
    }

    #[test]
    fn maps_pointer_positions_onto_the_track() {
        let bounds = Bounds::new(point(px(10.0), px(0.0)), size(px(200.0), px(20.0)));
        assert_eq!(track_fraction(bounds, point(px(10.0), px(5.0))), 0.0);
        assert_eq!(track_fraction(bounds, point(px(110.0), px(5.0))), 0.5);
        assert_eq!(track_fraction(bounds, point(px(210.0), px(5.0))), 1.0);
    }

    #[test]
    fn clamps_pointer_positions_outside_the_track() {
        let bounds = Bounds::new(point(px(10.0), px(0.0)), size(px(200.0), px(20.0)));
        assert_eq!(track_fraction(bounds, point(px(-40.0), px(5.0))), 0.0);
        assert_eq!(track_fraction(bounds, point(px(420.0), px(5.0))), 1.0);
        assert_eq!(
            track_fraction(
                Bounds::new(point(px(10.0), px(0.0)), size(px(0.0), px(20.0))),
                point(px(10.0), px(5.0)),
            ),
            0.0
        );
    }

    #[test]
    fn scrub_previews_until_the_drag_ends() {
        let bounds = Bounds::new(point(px(10.0), px(0.0)), size(px(200.0), px(20.0)));
        let mut scrub = Scrub::new(bounds, point(px(60.0), px(5.0)));
        assert_eq!(scrub.fraction, 0.25);
        assert!(scrub.drag(point(px(160.0), px(5.0))));
        assert_eq!(scrub.fraction, 0.75);
        assert!(!scrub.drag(point(px(160.0), px(5.0))));
        assert_eq!(
            scrub.target(Duration::from_secs(40)),
            Duration::from_secs(30)
        );
    }

    #[test]
    fn formats_timecodes_with_and_without_hours() {
        assert_eq!(format_time(Duration::ZERO), "00:00");
        assert_eq!(format_time(Duration::from_secs(65)), "01:05");
        assert_eq!(format_time(Duration::from_secs(3599)), "59:59");
        assert_eq!(format_time(Duration::from_secs(3661)), "1:01:01");
        assert_eq!(format_time(Duration::from_secs(36000)), "10:00:00");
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

    #[test]
    fn leaves_the_font_unset_for_an_empty_path() {
        assert_eq!(font_reason(Path::new("")), None);
    }

    #[test]
    fn rejects_font_paths_that_are_missing_or_not_files() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(
            font_reason(&manifest.join("missing.ttf")),
            Some("字体文件不存在")
        );
        assert_eq!(font_reason(manifest), Some("字体路径不是文件"));
        assert_eq!(font_reason(&manifest.join("Cargo.toml")), None);
    }
}
