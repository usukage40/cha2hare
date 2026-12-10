//! why: 按钮、字段与进度条只按配色出样式，文案与行为都留给调用方。
use cha2hare_backend::tools::Mark;
use gpui::{
    Animation, AnimationExt as _, AnyElement, ColorExt as _, Div, Entity, Rgba, colors::Colors,
    div, prelude::*, px, relative, rgb, rgb_to_hsla,
};
use gpui_elements::editable_text::{EditableTextElement, EditableTextState, text_input};
use std::time::Duration;

pub const TRACK_HEIGHT: f32 = 6.0;

const SWEEP: Duration = Duration::from_millis(1200);

const SWEEP_SPAN: f32 = 0.3;

pub const PASSED: u32 = 0x34c759;

pub const FAILED: u32 = 0xff3b30;

pub const LAMP_SIZE: f32 = 12.0;

const FIELD_LABEL_WIDTH: f32 = 92.0;

pub const TOOL_NAME_WIDTH: f32 = 96.0;

pub const FIELD_HEIGHT: f32 = 34.0;

const PICK_BUTTON_WIDTH: f32 = 84.0;

pub fn lamp(mark: Mark, colors: &Colors) -> Rgba {
    match mark {
        Mark::Pending => colors.disabled,
        Mark::Passed => rgb(PASSED),
        Mark::Failed => rgb(FAILED),
    }
}

pub fn update_track(running: bool, fraction: Option<f32>, colors: &Colors) -> AnyElement {
    if !running {
        return div().flex_1().min_w_0().into_any_element();
    }
    let track = div()
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(TRACK_HEIGHT))
        .rounded_full()
        .overflow_hidden()
        .bg(colors.separator);
    match fraction {
        Some(fraction) => track
            .child(
                div()
                    .h_full()
                    .w(relative(fraction))
                    .rounded_full()
                    .bg(colors.selected),
            )
            .into_any_element(),
        None => track.child(sweep(colors)).into_any_element(),
    }
}

pub fn sweep(colors: &Colors) -> AnyElement {
    div()
        .absolute()
        .top(px(0.0))
        .h(px(TRACK_HEIGHT))
        .w(relative(SWEEP_SPAN))
        .rounded_full()
        .bg(colors.selected)
        .with_animation(
            "track-sweep",
            Animation::new(SWEEP).repeat(),
            |bar, delta| bar.left(relative(delta * (1.0 - SWEEP_SPAN))),
        )
        .into_any_element()
}

pub fn ghost_button(label: &'static str, colors: &Colors) -> Div {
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
pub fn pick_button(label: &'static str, colors: &Colors) -> Div {
    ghost_button(label, colors)
        .flex()
        .items_center()
        .justify_center()
        .w(px(PICK_BUTTON_WIDTH))
        .flex_shrink_0()
}

// why: 中性底色，和主按钮并排时退到次要位置。
pub fn secondary_button(label: &'static str, colors: &Colors) -> Div {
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

pub fn primary_button(label: &'static str, colors: &Colors) -> Div {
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

pub fn field_label(label: &'static str, colors: &Colors) -> Div {
    div()
        .w(px(FIELD_LABEL_WIDTH))
        .flex_shrink_0()
        .text_sm()
        .text_color(colors.text)
        .child(label)
}

pub fn text_field(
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
