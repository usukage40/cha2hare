//! why: 设置弹窗同时管字体与工具链，字体跨启动记住，工具链只能由用户主动更新。
use super::POLL_INTERVAL;
use super::checklist::{Row, UpdateSignal};
use super::modal::{FORM_WIDTH, SHADOW};
use super::widgets::{
    FAILED, FIELD_HEIGHT, LAMP_SIZE, TOOL_NAME_WIDTH, field_label, ghost_button, lamp,
    primary_button, text_field, update_track,
};
use super::{Cha2HareApp, Modal};
use cha2hare_backend::tools::{self, Mark};
use cha2hare_backend::{Settings, SystemFont, SystemFonts};
use gpui::{
    AnyElement, Bounds, BoxShadow, ColorExt as _, Context, Entity, Pixels, Point, Subscription,
    Task, anchored, canvas, colors::Colors, deferred, div, point, prelude::*, px, rgb, rgba,
};
use gpui_elements::editable_text::{EditableTextState, StringStorage};
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

const FONT_MENU_HEIGHT: f32 = 220.0;

const FONT_ROW_HEIGHT: f32 = 26.0;

const MENU_GAP: f32 = 4.0;

// why: 字体既是设置项又是预览的必需输入，弹窗只负责从系统字体名里挑一个。
pub struct SettingsForm {
    fonts: Vec<SystemFont>,
    selected: Option<usize>,
    open: bool,
    filter: Entity<EditableTextState>,
    _filter_sub: Subscription,
    anchor: Rc<Cell<Option<Bounds<Pixels>>>>,
    error: Option<&'static str>,
    tools: Vec<Row>,
    updating: bool,
    update_task: Option<Task<()>>,
}

impl SettingsForm {
    fn new(filter: Entity<EditableTextState>, subscription: Subscription, tools: Vec<Row>) -> Self {
        Self {
            fonts: Vec::new(),
            selected: None,
            open: false,
            filter,
            _filter_sub: subscription,
            anchor: Rc::new(Cell::new(None)),
            error: None,
            tools,
            updating: false,
            update_task: None,
        }
    }

    fn fill(&mut self, fonts: &[SystemFont], family: Option<&str>) {
        self.fonts = fonts.to_vec();
        self.selected =
            family.and_then(|name| self.fonts.iter().position(|font| font.family == name));
    }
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

impl Cha2HareApp {
    // why: 打开时把当前字体对应的字体名选上，用户不必在几百个名字里再找一遍。
    pub fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.close_modal();
        let filter = cx.new(|cx| EditableTextState::new(StringStorage::default(), cx));
        let subscription = cx.observe(&filter, |_, _, cx| cx.notify());
        let tools = self.rows.clone();
        let form = SettingsForm::new(filter, subscription, tools);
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

    // why: 更新要联网下载，工作线程只回事件，界面按事件推进每个工具的进度，收尾后再交回可操作状态。
    fn start_update(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Settings(form)) = self.modal.as_mut() else {
            return;
        };
        if form.updating {
            return;
        }
        form.updating = true;
        for row in &mut form.tools {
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
        form.update_task = Some(cx.spawn(async move |this, cx| {
            loop {
                while let Ok(signal) = receiver.try_recv() {
                    this.update(cx, |app, cx| {
                        app.apply_update_signal(signal);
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
                    app.apply_update_signal(signal);
                    cx.notify();
                })
                .ok();
            }
            this.update(cx, |app, cx| app.finish_update(cx)).ok();
        }));
        cx.notify();
    }

    fn apply_update_signal(&mut self, signal: UpdateSignal) {
        let Some(Modal::Settings(form)) = self.modal.as_mut() else {
            return;
        };
        match signal {
            Ok(event) => {
                if let Some(row) = form.tools.iter_mut().find(|row| row.tool == event.tool) {
                    row.apply(&event);
                }
            }
            Err(reason) => {
                for row in &mut form.tools {
                    if row.mark == Mark::Pending {
                        row.fail(reason.clone());
                    }
                }
            }
        }
    }

    fn finish_update(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Settings(form)) = self.modal.as_mut() else {
            return;
        };
        form.updating = false;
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
}

impl Cha2HareApp {
    pub fn settings_modal(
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
            .child(self.font_row(settings, colors, cx))
            .child(self.toolchain_row(settings, colors, cx));
        if let Some(reason) = settings.error {
            body = body.child(div().text_xs().text_color(rgb(FAILED)).child(reason));
        }
        let buttons = if settings.updating {
            vec![
                ghost_button("关闭", colors)
                    .id("close-settings")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close_modal();
                        cx.notify();
                    }))
                    .into_any_element(),
            ]
        } else {
            vec![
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
            ]
        };
        let card = self
            .card(FORM_WIDTH, colors)
            .child(body)
            .child(self.footer(colors, buttons));
        self.scrim(card.into_any_element())
    }

    // why: 工具链的更新入口放在设置里，逐个工具给灯与进度，失败的只留原因。
    fn toolchain_row(
        &self,
        settings: &SettingsForm,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows: Vec<AnyElement> = settings
            .tools
            .iter()
            .map(|row| self.tool_row(row, colors))
            .collect();
        let failures: Vec<AnyElement> = settings
            .tools
            .iter()
            .filter(|row| row.mark == Mark::Failed && !row.detail.is_empty())
            .map(|row| {
                div()
                    .w_full()
                    .text_xs()
                    .text_color(rgb(FAILED))
                    .child(format!("{} {}", row.tool.name(), row.detail))
                    .into_any_element()
            })
            .collect();
        let mut column = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap_2()
            .children(rows)
            .children(failures);
        if !settings.updating {
            column = column.child(
                div().w_full().flex().justify_end().child(
                    ghost_button("更新", colors)
                        .id("update-tools")
                        .on_click(cx.listener(|this, _, _, cx| this.start_update(cx))),
                ),
            );
        }
        div()
            .w_full()
            .flex()
            .items_start()
            .gap_2()
            .pt_3()
            .border_t_1()
            .border_color(colors.separator)
            .child(
                div()
                    .h(px(FIELD_HEIGHT))
                    .flex()
                    .items_center()
                    .child(field_label("工具链", colors)),
            )
            .child(column)
            .into_any_element()
    }

    fn tool_row(&self, row: &Row, colors: &Colors) -> AnyElement {
        div()
            .w_full()
            .h(px(FIELD_HEIGHT))
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .w(px(TOOL_NAME_WIDTH))
                    .flex_shrink_0()
                    .text_sm()
                    .child(String::from(row.tool.name())),
            )
            .child(
                div()
                    .size(px(LAMP_SIZE))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(lamp(row.mark, colors)),
            )
            .child(update_track(row.running, row.fraction, colors))
            .into_any_element()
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
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "测试中失败应立即panic")]
    use super::font_reason;
    use std::path::Path;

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
