//! why: 四个弹窗共用同一层遮罩、卡片与页脚，只有内容与按钮各自不同。
use super::{Cha2HareApp, Modal};
use gpui::{AnyElement, BoxShadow, Context, Div, colors::Colors, div, point, prelude::*, px, rgba};

pub const FORM_WIDTH: f32 = 520.0;

const SCRIM: u32 = 0x00000059;

pub const SHADOW: u32 = 0x00000040;

impl Cha2HareApp {
    pub fn modal(&self, colors: &Colors, cx: &mut Context<Self>) -> AnyElement {
        match self.modal.as_ref() {
            Some(Modal::Loading(load)) => self.loading_modal(load, colors, cx),
            Some(Modal::Prepare(prepare)) => self.prepare_modal(prepare, colors, cx),
            Some(Modal::Render(render)) => self.render_modal(render, colors, cx),
            Some(Modal::Settings(settings)) => self.settings_modal(settings, colors, cx),
            None => div().into_any_element(),
        }
    }

    pub fn scrim(&self, card: AnyElement) -> AnyElement {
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

    pub fn card(&self, width: f32, colors: &Colors) -> Div {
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

    pub fn footer(&self, colors: &Colors, buttons: Vec<AnyElement>) -> AnyElement {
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
}
