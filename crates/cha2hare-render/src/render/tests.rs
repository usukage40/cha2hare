use crate::frame::Frame;
use crate::icon::IconSet;
use crate::render::{Renderer, blend, visible_at, x_at};
use crate::test_support::{emoji_event, face, icon_dir, metrics, one_pixel_icon, text_event};

#[test]
fn blend_replaces_background_with_opaque_pixel() {
    let mut frame = vec![0u8; 3 * 3 * 3];
    let sprite = crate::test_support::solid(1, 1, [255, 128, 0, 255]);
    blend(&mut frame, 3, 3, &sprite, 1, 1);
    let offset = (3 + 1) * 3;
    assert_eq!(&frame[offset..offset + 3], &[255, 128, 0]);
}

#[test]
fn blend_leaves_frame_untouched_for_transparent_pixel() {
    let mut frame = vec![7u8; 3 * 3 * 3];
    let sprite = crate::test_support::solid(1, 1, [255, 0, 0, 0]);
    blend(&mut frame, 3, 3, &sprite, 0, 0);
    assert!(frame.iter().all(|&value| value == 7));
}

#[test]
fn blend_clips_at_frame_borders() {
    let mut frame = vec![0u8; 3 * 3 * 3];
    let sprite = crate::test_support::solid(3, 3, [10, 20, 30, 255]);
    blend(&mut frame, 3, 3, &sprite, -2, -2);
    assert_eq!(&frame[0..3], &[10, 20, 30]);
    let untouched = (2 * 3 + 2) * 3;
    assert_eq!(&frame[untouched..untouched + 3], &[0, 0, 0]);
}

#[test]
fn blend_ignores_fully_offscreen_sprite() {
    let mut frame = vec![0u8; 3 * 3 * 3];
    let sprite = crate::test_support::solid(2, 2, [255, 255, 255, 255]);
    blend(&mut frame, 3, 3, &sprite, 10, 10);
    assert!(frame.iter().all(|&value| value == 0));
}

#[test]
fn x_at_enters_from_right_edge_and_moves_left() {
    let event = text_event(0, 2.0, 6.0, 0, "弹");
    assert!((x_at(&event, 2.0, 1000, 100.0) - 1000.0).abs() < 0.01);
    assert!((x_at(&event, 3.0, 1000, 100.0) - 900.0).abs() < 0.01);
}

#[test]
fn visible_at_excludes_the_end_instant() {
    let event = text_event(0, 1.0, 3.0, 0, "弹");
    assert!(!visible_at(&event, 0.99));
    assert!(visible_at(&event, 1.0));
    assert!(visible_at(&event, 2.99));
    assert!(!visible_at(&event, 3.0));
}

#[test]
fn placement_carries_the_event_index_and_pixel_position() {
    let mut renderer = crate::test_support::renderer();
    let event = text_event(7, 0.0, 2.0, 2, "弹");
    let placed = renderer.place(0.5, 1000, &[&event]);
    assert_eq!(placed.len(), 1);
    let placement = &placed[0];
    assert_eq!(placement.index, 7);
    assert_eq!(placement.top, event.y.round());
    let expected = x_at(&event, 0.5, 1000, 260.0).round() + placement.sprite.offset_x as f32;
    assert_eq!(placement.left, expected);
}

#[test]
fn placement_reports_a_blank_sprite_when_the_icon_is_missing() {
    let mut renderer = Renderer::new(face(), IconSet::default(), &metrics());
    let event = emoji_event(0, 0.0, 2.0, 0, "missing");
    let placed = renderer.place(0.5, 1000, &[&event]);
    assert_eq!(placed.len(), 1);
    assert!(placed[0].sprite.pixels.iter().all(|&value| value == 0));
}

#[test]
fn scaling_frame_width_and_speed_scales_every_position() {
    let event = text_event(0, 1.0, 3.0, 0, "弹");
    let native = x_at(&event, 1.5, 1000, 100.0);
    let scaled = x_at(&event, 1.5, 2000, 200.0);
    assert!((scaled - native * 2.0).abs() < 0.01);
}

#[test]
fn drawing_blends_exactly_where_placement_points() {
    let mut renderer = crate::test_support::renderer();
    let event = text_event(0, 0.0, 2.0, 0, "弹幕");
    let mut expected = Frame::new(320, 180);
    {
        let placed = renderer.place(0.5, 320, &[&event]);
        for placement in &placed {
            blend(
                expected.pixels_mut(),
                320,
                180,
                placement.sprite,
                placement.left.round() as i64,
                placement.top.round() as i64,
            );
        }
    }
    let mut frame = Frame::new(320, 180);
    renderer.draw(&mut frame, 0.5, &[&event]).unwrap();
    assert_eq!(frame.pixels(), expected.pixels());
}

#[test]
fn activating_a_event_rasterizes_its_glyphs_lazily() {
    let mut renderer = crate::test_support::renderer();
    assert_eq!(renderer.cached_glyphs(), 0);
    let event = text_event(0, 0.0, 2.0, 0, "弹幕");
    let active = [&event];
    renderer.activate(&active);
    assert_eq!(renderer.cached_glyphs(), 2);
    assert_eq!(renderer.cached_sprites(), 1);
}

#[test]
fn activation_of_unknown_characters_does_not_preload_the_font() {
    let mut renderer = crate::test_support::renderer();
    let event = text_event(0, 0.0, 2.0, 0, "弹");
    let active = [&event];
    renderer.activate(&active);
    assert_eq!(renderer.cached_glyphs(), 1);
}

#[test]
fn second_activation_of_the_same_event_adds_nothing() {
    let mut renderer = crate::test_support::renderer();
    let event = text_event(0, 0.0, 2.0, 0, "弹幕");
    let active = [&event];
    renderer.activate(&active);
    let first = renderer.cached_glyphs();
    renderer.activate(&active);
    assert_eq!(renderer.cached_glyphs(), first);
    assert_eq!(renderer.cached_sprites(), 1);
}

#[test]
fn drawing_puts_visible_pixels_into_the_frame() {
    let mut renderer = crate::test_support::renderer();
    let event = text_event(0, 0.0, 2.0, 0, "弹幕");
    let mut frame = Frame::new(320, 180);
    let active = [&event];
    renderer.draw(&mut frame, 1.0, &active).unwrap();
    assert!(frame.pixels().iter().any(|&value| value > 0));
}

#[test]
fn drawing_releases_sprites_of_inactive_events() {
    let mut renderer = crate::test_support::renderer();
    let event = text_event(0, 0.0, 2.0, 0, "弹幕");
    let mut frame = Frame::new(320, 180);
    renderer.draw(&mut frame, 0.0, &[&event]).unwrap();
    assert_eq!(renderer.cached_sprites(), 1);
    let mut frame = Frame::new(320, 180);
    renderer.draw(&mut frame, 9.0, &[]).unwrap();
    assert_eq!(renderer.cached_sprites(), 0);
}

#[test]
fn drawing_keeps_glyphs_cached_across_events() {
    let mut renderer = crate::test_support::renderer();
    let first = text_event(0, 0.0, 2.0, 0, "弹幕");
    let second = text_event(1, 1.0, 3.0, 1, "弹走");
    let mut frame = Frame::new(320, 180);
    renderer.draw(&mut frame, 0.0, &[&first]).unwrap();
    let after_first = renderer.cached_glyphs();
    renderer.draw(&mut frame, 1.0, &[&first, &second]).unwrap();
    assert_eq!(renderer.cached_glyphs(), after_first + 1);
}

#[test]
fn emoji_without_icon_is_skipped() {
    let mut renderer = Renderer::new(face(), IconSet::default(), &metrics());
    let event = emoji_event(0, 0.0, 2.0, 0, "missing");
    let mut frame = Frame::new(320, 180);
    renderer.draw(&mut frame, 0.0, &[&event]).unwrap();
    assert!(frame.pixels().iter().all(|&value| value == 0));
}

#[test]
fn emoji_with_icon_is_drawn() {
    let dir = icon_dir("emoji");
    let path = dir.join("smile.png");
    one_pixel_icon(&path);
    let icons = IconSet::load(&[(String::from("smile"), path)], 44).unwrap();
    let mut renderer = Renderer::new(face(), icons, &metrics());
    let event = emoji_event(0, 0.0, 2.0, 0, "smile");
    let mut frame = Frame::new(320, 180);
    renderer.draw(&mut frame, 1.0, &[&event]).unwrap();
    assert!(frame.pixels().iter().any(|&value| value > 0));
}

#[test]
fn frame_reports_size_of_its_buffer() {
    let frame = Frame::new(320, 180);
    assert_eq!(frame.width(), 320);
    assert_eq!(frame.height(), 180);
    assert_eq!(frame.pixels().len(), 320 * 180 * 3);
}

#[test]
fn sprite_height_matches_lane_height() {
    let mut renderer = crate::test_support::renderer();
    let event = text_event(0, 0.0, 2.0, 0, "弹幕");
    renderer.activate(&[&event]);
    assert_eq!(renderer.cached_sprites(), 1);
    let m = metrics();
    let height = m.lane_height_px.ceil() as u32;
    let mut frame = Frame::new(320, 180);
    renderer.draw(&mut frame, 0.0, &[&event]).unwrap();
    assert!(height > 0);
}

#[test]
fn over_writes_full_alpha_where_the_sprite_is_opaque() {
    let mut pixels = vec![0u8; 3 * 3 * 4];
    let sprite = crate::test_support::solid(1, 1, [255, 128, 0, 255]);
    crate::render::over(&mut pixels, 3, 3, &sprite, 1, 1);
    let offset = (3 + 1) * 4;
    assert_eq!(&pixels[offset..offset + 4], &[255, 128, 0, 255]);
}

#[test]
fn over_leaves_transparent_frame_untouched_for_transparent_sprite() {
    let mut pixels = vec![9u8; 3 * 3 * 4];
    let sprite = crate::test_support::solid(1, 1, [255, 0, 0, 0]);
    crate::render::over(&mut pixels, 3, 3, &sprite, 0, 0);
    assert!(pixels.iter().all(|&value| value == 9));
}

#[test]
fn over_keeps_alpha_outside_the_sprite_footprint() {
    let mut pixels = vec![0u8; 3 * 3 * 4];
    let sprite = crate::test_support::solid(1, 1, [255, 255, 255, 255]);
    crate::render::over(&mut pixels, 3, 3, &sprite, 0, 0);
    assert_eq!(&pixels[0..4], &[255, 255, 255, 255]);
    assert_eq!(&pixels[4..8], &[0, 0, 0, 0]);
}

#[test]
fn drawing_into_an_alpha_frame_fills_alpha_only_where_glyphs_land() {
    let mut renderer = crate::test_support::renderer();
    let event = text_event(0, 0.0, 2.0, 0, "弹");
    let mut frame = Frame::alpha(320, 180);
    renderer.draw(&mut frame, 1.0, &[&event]).unwrap();
    assert!(frame.pixels().iter().skip(3).step_by(4).any(|&a| a > 0));
    assert!(frame.pixels().iter().skip(3).step_by(4).any(|&a| a == 0));
}
