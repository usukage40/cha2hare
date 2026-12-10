//! why: 渲染弹窗先选目录与文件名再开跑，进度与取消都由工作线程回报，成品只写进所选目录。
use super::POLL_INTERVAL;
use super::modal::FORM_WIDTH;
use super::widgets::{
    FAILED, PASSED, TRACK_HEIGHT, field_label, ghost_button, primary_button, sweep, text_field,
};
use super::{Cha2HareApp, Modal};
use cha2hare_backend::job::{self, Input, Source, Task as JobTask};
use cha2hare_backend::{Cache, Config, Control, Error as BackendError, Progress};
use gpui::{
    AnyElement, Context, Entity, Rgba, Task, colors::Colors, div, prelude::*, px, relative, rgb,
};
use gpui_elements::editable_text::{EditableTextState, StringStorage};
use std::path::{Path, PathBuf};

// why: 渲染要先选成品目录与文件名再开跑，阶段与百分比都由工作线程回报，表单与进度共用同一个框。
pub struct RenderJob {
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

impl Cha2HareApp {
    // why: 默认落在源视频所在目录，文件名另带后缀，不会覆盖原片。
    pub fn open_render(&mut self, cx: &mut Context<Self>) {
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

    fn pick_render_dir(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Render(render)) = self.modal.as_ref() else {
            return;
        };
        let field = render.dir.clone();
        self.pick_path(field, true, cx);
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
}

impl Cha2HareApp {
    pub fn render_modal(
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
                None => track.child(sweep(colors)).into_any_element(),
            },
            RenderPhase::Cancelling => track.child(sweep(colors)).into_any_element(),
        }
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "测试中失败应立即panic")]
    use super::{Cha2HareApp, RenderPhase, file_name_reason, output_name};
    use cha2hare_backend::FontFace;
    use cha2hare_backend::Progress;
    use std::path::Path;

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
}
