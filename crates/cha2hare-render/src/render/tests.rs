use super::sprite::build;
use super::{IconSet, Renderer, blend};
use cha2hare_core::config::Metrics;
use cha2hare_core::layout::event::{Event, PlacedRun};
use cha2hare_core::text::{GlyphCache, TextMeasurer};
use image::{Rgba, RgbaImage};

fn metrics() -> Metrics {
    crate::test_support::metrics()
}

fn event(index: usize, start: f64, end: f64, lane: u32, text: &str, width: f32) -> Event {
    let m = metrics();
    Event {
        index,
        start,
        end,
        lane,
        y: m.lane_top(lane),
        width,
        runs: vec![PlacedRun::Text {
            text: text.into(),
            x: 0.0,
        }],
    }
}

fn solid(width: u32, height: u32, color: [u8; 4]) -> super::sprite::Sprite {
    super::sprite::Sprite {
        width,
        height,
        pixels: color.repeat((width * height) as usize),
        offset_x: 0,
    }
}

#[test]
fn blend_replaces_background_with_opaque_pixel() {
    let mut frame = vec![0u8; 3 * 3 * 3];
    let sprite = solid(1, 1, [255, 128, 0, 255]);
    blend(&mut frame, 3, 3, &sprite, 1, 1);
    let offset = (3 + 1) * 3;
    assert_eq!(&frame[offset..offset + 3], &[255, 128, 0]);
}

#[test]
fn blend_leaves_frame_untouched_for_transparent_pixel() {
    let mut frame = vec![7u8; 3 * 3 * 3];
    let sprite = solid(1, 1, [255, 0, 0, 0]);
    blend(&mut frame, 3, 3, &sprite, 0, 0);
    assert!(frame.iter().all(|&value| value == 7));
}

#[test]
fn blend_clips_at_frame_borders() {
    let mut frame = vec![0u8; 3 * 3 * 3];
    let sprite = solid(3, 3, [10, 20, 30, 255]);
    blend(&mut frame, 3, 3, &sprite, -2, -2);
    let corner = 0..3;
    assert_eq!(&frame[corner], &[10, 20, 30]);
    let untouched = (2 * 3 + 2) * 3;
    assert_eq!(&frame[untouched..untouched + 3], &[0, 0, 0]);
}

#[test]
fn blend_ignores_fully_offscreen_sprite() {
    let mut frame = vec![0u8; 3 * 3 * 3];
    let sprite = solid(2, 2, [255, 255, 255, 255]);
    blend(&mut frame, 3, 3, &sprite, 10, 10);
    assert!(frame.iter().all(|&value| value == 0));
}

#[test]
fn sprite_height_equals_lane_height() {
    let m = metrics();
    let font = crate::test_support::font();
    let mut glyphs = GlyphCache::default();
    let icons = IconSet::default();
    let sprite = build(
        &event(0, 0.0, 2.0, 0, "弹幕", 100.0),
        &font,
        &mut glyphs,
        &icons,
        &m,
    );
    assert_eq!(sprite.height, m.lane_height_px.ceil() as u32);
    assert!(sprite.width > 100);
    assert_eq!(
        sprite.pixels.len(),
        (sprite.width * sprite.height * 4) as usize
    );
}

#[test]
fn sprite_has_visible_pixels_for_text() {
    let m = metrics();
    let font = crate::test_support::font();
    let mut glyphs = GlyphCache::default();
    let sprite = build(
        &event(0, 0.0, 2.0, 0, "Hi", 60.0),
        &font,
        &mut glyphs,
        &IconSet::default(),
        &m,
    );
    assert!(sprite.pixels.chunks(4).any(|px| px[3] > 0));
}

#[test]
fn sprite_keeps_glyphs_that_overflow_the_advance_width() {
    let m = metrics();
    let font = crate::test_support::font();
    let mut glyphs = GlyphCache::default();
    let text = "jJ";
    let advance = font.width(text);
    let expected: u64 = text
        .chars()
        .map(|ch| {
            glyphs
                .get(&font, ch)
                .stroke
                .iter()
                .map(|&alpha| u64::from(alpha))
                .sum::<u64>()
        })
        .sum();
    let sprite = build(
        &event(0, 0.0, 2.0, 0, text, advance),
        &font,
        &mut glyphs,
        &IconSet::default(),
        &m,
    );
    let drawn: u64 = sprite
        .pixels
        .chunks(4)
        .map(|pixel| u64::from(pixel[3]))
        .sum();
    assert!(sprite.offset_x < 0, "字形向左越界时精灵需要整体左移");
    assert!(sprite.width >= advance as u32);
    assert!(
        drawn > expected * 9 / 10,
        "drawn={drawn} expected={expected}"
    );
}

#[test]
fn sprite_skips_missing_icon() {
    let m = metrics();
    let font = crate::test_support::font();
    let mut glyphs = GlyphCache::default();
    let mut ev = event(0, 0.0, 2.0, 0, "a", 60.0);
    ev.runs.push(PlacedRun::Icon {
        file: "missing.png".into(),
        x: 20.0,
    });
    let sprite = build(&ev, &font, &mut glyphs, &IconSet::default(), &m);
    assert!(sprite.pixels.chunks(4).any(|px| px[3] > 0));
}

#[test]
fn composer_draws_moving_event_and_releases_cache() {
    let m = metrics();
    let font = crate::test_support::font();
    let mut renderer = Renderer::new(m, font, IconSet::default());
    let events = [event(0, 1.0, 3.0, 0, "测试", 120.0)];
    let frame_len = m.width as usize * m.height as usize * 3;

    let mut frame = vec![0u8; frame_len];
    renderer.composite(&mut frame, 2.0, &[&events[0]]).unwrap();
    assert!(frame.iter().any(|&value| value > 0));
    assert_eq!(renderer.cached_sprites(), 1);

    let mut frame = vec![0u8; frame_len];
    renderer.composite(&mut frame, 4.0, &[]).unwrap();
    assert!(frame.iter().all(|&value| value == 0));
    assert_eq!(renderer.cached_sprites(), 0);
}

#[test]
fn composer_rejects_wrong_buffer_size() {
    let m = metrics();
    let font = crate::test_support::font();
    let mut renderer = Renderer::new(m, font, IconSet::default());
    let mut frame = vec![0u8; 12];
    let err = renderer.composite(&mut frame, 0.0, &[]).unwrap_err();
    assert!(format!("{err}").contains("帧缓冲"));
}

#[test]
fn iconset_scales_and_tolerates_missing_files() {
    let dir = std::env::temp_dir().join(format!("cha2hare-icons-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut image = RgbaImage::new(8, 8);
    for (_, _, pixel) in image.enumerate_pixels_mut() {
        *pixel = Rgba([200, 100, 50, 255]);
    }
    image.save(dir.join("ok.png")).unwrap();

    let events = vec![Event {
        index: 0,
        start: 0.0,
        end: 1.0,
        lane: 0,
        y: 0.0,
        width: 100.0,
        runs: vec![
            PlacedRun::Icon {
                file: "ok.png".into(),
                x: 0.0,
            },
            PlacedRun::Icon {
                file: "absent.png".into(),
                x: 40.0,
            },
        ],
    }];
    let icons = IconSet::load(&events, &dir, 42.77);
    assert_eq!(icons.len(), 2);
    let icon = icons.get("ok.png").expect("图标应当已载入");
    assert_eq!(icon.width(), 43);
    assert_eq!(icon.height(), 43);
    assert!(icons.get("absent.png").is_none());
    assert!(icons.get("unknown.png").is_none());
}
