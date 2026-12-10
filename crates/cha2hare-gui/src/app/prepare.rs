//! why: 准备弹幕弹窗先判直播是否结束再下载，阶段由工作线程回报，成品落到保存目录。
use super::POLL_INTERVAL;
use super::modal::FORM_WIDTH;
use super::widgets::{
    FAILED, PASSED, TRACK_HEIGHT, field_label, ghost_button, primary_button, sweep, text_field,
};
use super::{Cha2HareApp, Modal};
use cha2hare_backend::fetch::{self, Stage as FetchStage};
use gpui::{AnyElement, Context, Entity, Rgba, Task, colors::Colors, div, prelude::*, px, rgb};
use gpui_elements::editable_text::{EditableTextState, StringStorage};
use std::path::Path;

pub struct Prepare {
    url: Entity<EditableTextState>,
    dir: Entity<EditableTextState>,
    id: String,
    phase: Phase,
    task: Option<Task<()>>,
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

impl Cha2HareApp {
    pub fn open_prepare(&mut self, cx: &mut Context<Self>) {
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

    fn pick_dir(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Prepare(prepare)) = self.modal.as_ref() else {
            return;
        };
        let field = prepare.dir.clone();
        self.pick_path(field, true, cx);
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
}

impl Cha2HareApp {
    pub fn prepare_modal(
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
            _ => track.child(sweep(colors)).into_any_element(),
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "测试中失败应立即panic")]
    use super::Phase;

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
}
