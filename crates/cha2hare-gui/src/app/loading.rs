//! why: 加载弹窗只收两条路径，合法就收起并交主界面播，不合法就把原因留在表单里。
use super::modal::FORM_WIDTH;
use super::widgets::{FAILED, field_label, ghost_button, pick_button, primary_button, text_field};
use super::{Cha2HareApp, Modal};
use gpui::{AnyElement, Context, Entity, colors::Colors, div, prelude::*, rgb};
use gpui_elements::editable_text::{EditableTextState, StringStorage};
use std::path::{Path, PathBuf};

// why: 加载弹窗要记住两条路径与上一次确认留下的失败原因。
pub struct Loading {
    video: Entity<EditableTextState>,
    danmaku: Entity<EditableTextState>,
    error: Option<&'static str>,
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

impl Cha2HareApp {
    pub fn open_load(&mut self, cx: &mut Context<Self>) {
        self.close_modal();
        let video = cx.new(|cx| EditableTextState::new(StringStorage::default(), cx));
        let danmaku = cx.new(|cx| EditableTextState::new(StringStorage::default(), cx));
        self.modal = Some(Modal::Loading(Loading {
            video,
            danmaku,
            error: None,
        }));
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
}

impl Cha2HareApp {
    pub fn loading_modal(
        &self,
        load: &Loading,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "测试中失败应立即panic")]
    use super::invalid_reason;
    use std::path::Path;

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
