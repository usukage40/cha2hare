//! why: 主界面只放播放画面与播放条，路径与渲染入口都在顶栏。
use super::Cha2HareApp;
use super::widgets::{FAILED, ghost_button, primary_button, secondary_button};
use cha2hare_player::video_view;
use gpui::{
    AnyElement, Bounds, BoxShadow, ColorExt as _, Context, DispatchPhase, Div, MouseButton,
    PaintQuad, PathBuilder, Pixels, Point, Rgba, canvas, colors::Colors, div, point, prelude::*,
    px, relative, rgb, rgba, size,
};
use std::time::Duration;

const TOP_BAR_HEIGHT: f32 = 48.0;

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

// why: 拖动期间只更新预览，松手才提交跳转，避免每次移动都打断解码。
pub struct Scrub {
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

impl Cha2HareApp {
    pub fn homepage(&self, colors: &Colors, cx: &mut Context<Self>) -> AnyElement {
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
}

impl Cha2HareApp {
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "测试中失败应立即panic")]
    use super::{Scrub, format_time, track_fraction};
    use gpui::{Bounds, point, px, size};
    use std::time::Duration;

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
}
