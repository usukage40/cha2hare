#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        reason = "测试中失败应立即 panic"
    )
)]

use cha2hare_core::config::{Config, Metrics};
use cha2hare_render::pipeline::Job;
use cha2hare_toolchain::ffmpeg::encode::EncodeOptions;
use cha2hare_toolchain::{MediaInfo, Spec, Toolchain};
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/fixtures")
        .join(name)
}

fn tool() -> Toolchain {
    Toolchain::resolve(&Spec::default()).expect("应当能找到ffmpeg与ffprobe")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cha2hare-e2e-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("临时目录应当可建");
    dir
}

fn make_video(dir: &Path) -> (PathBuf, MediaInfo) {
    let path = dir.join("src.mp4");
    let status = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=24:duration=2",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&path)
        .status()
        .expect("应当能启动 ffmpeg");
    assert!(status.success(), "测试视频生成失败");
    let info = MediaInfo::probe(Path::new("ffprobe"), &path, None).expect("应当能探测测试视频");
    (path, info)
}

fn make_rotated_video(dir: &Path) -> (PathBuf, MediaInfo) {
    let flat = dir.join("flat.mp4");
    let path = dir.join("rotated.mp4");
    let status = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=24:duration=1",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&flat)
        .status()
        .expect("应当能启动 ffmpeg");
    assert!(status.success(), "测试视频生成失败");
    let status = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-display_rotation",
            "90",
            "-i",
        ])
        .arg(&flat)
        .args(["-c", "copy"])
        .arg(&path)
        .status()
        .expect("应当能启动 ffmpeg");
    assert!(status.success(), "旋转元数据写入失败");
    let info = MediaInfo::probe(Path::new("ffprobe"), &path, None).expect("应当能探测测试视频");
    (path, info)
}

fn job(dir: &Path, video: &Path) -> Job {
    Job {
        chats: fixture("danmaku.jsonl"),
        emoji_manifest: Some(fixture("emoji.json")),
        font: fixture("DejaVuSans.ttf"),
        video: video.to_path_buf(),
        subtitle: None,
        output: dir.join("out.mp4"),
        config: Config::default(),
        at: None,
        range: None,
        encode: EncodeOptions {
            crf: 28,
            preset: String::from("ultrafast"),
            threads: 2,
            ..EncodeOptions::default()
        },
        tools: tool(),
    }
}

#[test]
#[ignore = "需要 ffmpeg 与 ffprobe，用 cargo test -- --include-ignored 运行"]
fn probes_generated_video() {
    let dir = scratch("probe");
    let (_, info) = make_video(&dir);
    assert_eq!(info.width, 640);
    assert_eq!(info.height, 360);
    assert!((info.fps - 24.0).abs() < 0.01);
    assert!((info.duration - 2.0).abs() < 0.2);
}

#[test]
#[ignore = "需要 ffmpeg 与 ffprobe，用 cargo test -- --include-ignored 运行"]
fn renders_whole_video_with_expected_duration() {
    let dir = scratch("video");
    let (video, _) = make_video(&dir);
    let job = job(&dir, &video);
    let outcome = job.run(&mut |_| {}).expect("整段渲染应当成功");
    assert_eq!(outcome.frames, 48);
    assert!((outcome.seconds - 2.0).abs() < 0.1);
    assert_eq!(outcome.events, 4);
    let size = std::fs::metadata(&job.output)
        .expect("输出文件应当存在")
        .len();
    assert!(size > 1000, "输出文件太小：{size}");
}

#[test]
#[ignore = "需要 ffmpeg 与 ffprobe，用 cargo test -- --include-ignored 运行"]
fn renders_single_frame_matching_video_size() {
    let dir = scratch("frame");
    let (video, _) = make_video(&dir);
    let mut job = job(&dir, &video);
    job.output = dir.join("frame.png");
    job.at = Some(1.0);
    let outcome = job.run(&mut |_| {}).expect("单帧渲染应当成功");
    assert_eq!(outcome.frames, 1);

    let image = image::open(&job.output).expect("输出图片应当可读");
    assert_eq!(image.width(), 640);
    assert_eq!(image.height(), 360);
    let buffer = image.to_rgb8();
    assert!(
        buffer.pixels().any(|pixel| pixel.0 != [0, 0, 0]),
        "画面不应全黑"
    );
}

#[test]
#[ignore = "需要 ffmpeg 与 ffprobe，用 cargo test -- --include-ignored 运行"]
fn probes_rotated_video_at_display_size() {
    let dir = scratch("rotated-probe");
    let (_, info) = make_rotated_video(&dir);
    assert_eq!(info.width, 360);
    assert_eq!(info.height, 640);
}

#[test]
#[ignore = "需要 ffmpeg 与 ffprobe，用 cargo test -- --include-ignored 运行"]
fn renders_rotated_video_at_display_size() {
    let dir = scratch("rotated-render");
    let (video, _) = make_rotated_video(&dir);
    let mut job = job(&dir, &video);
    job.output = dir.join("rotated.png");
    job.at = Some(0.4);
    job.run(&mut |_| {}).expect("旋转视频单帧渲染应当成功");

    let image = image::open(&job.output).expect("输出图片应当可读");
    assert_eq!(image.width(), 360);
    assert_eq!(image.height(), 640);
}

#[test]
#[ignore = "需要 ffmpeg 与 ffprobe，用 cargo test -- --include-ignored 运行"]
fn rejects_frame_beyond_duration() {
    let dir = scratch("range2");
    let (video, _) = make_video(&dir);
    let mut job = job(&dir, &video);
    job.output = dir.join("late.png");
    job.at = Some(9.0);
    let err = job.run(&mut |_| {}).expect_err("越界时刻应当报错");
    assert!(format!("{err}").contains("超出视频范围"));
}

#[test]
#[ignore = "需要 ffmpeg 与 ffprobe，用 cargo test -- --include-ignored 运行"]
fn reports_decoder_exhaustion_separately_from_range_error() {
    let dir = scratch("late-frame");
    let (video, _) = make_video(&dir);
    let mut job = job(&dir, &video);
    job.output = dir.join("edge.png");
    job.at = Some(1.999);
    match job.run(&mut |_| {}) {
        Ok(_) => {}
        Err(err) => {
            let text = format!("{err}");
            assert!(!text.contains("超出视频范围"), "{text}");
            assert!(text.contains("没有输出帧"), "{text}");
        }
    }
}

#[test]
#[ignore = "需要 ffmpeg 与 ffprobe，用 cargo test -- --include-ignored 运行"]
fn keeps_audio_track_of_the_source() {
    let dir = scratch("audio");
    let video = dir.join("with-audio.mp4");
    let status = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=24:duration=1",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=1",
            "-shortest",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ])
        .arg(&video)
        .status()
        .expect("应当能启动 ffmpeg");
    assert!(status.success(), "带音轨的测试视频生成失败");

    let job = job(&dir, &video);
    job.run(&mut |_| {}).expect("带音轨的整段渲染应当成功");
    let streams = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type",
            "-of",
            "csv=p=0",
        ])
        .arg(&job.output)
        .output()
        .expect("应当能启动 ffprobe");
    let listing = String::from_utf8_lossy(&streams.stdout);
    assert!(listing.contains("audio"), "输出应当保留音轨: {listing}");
}

#[test]
#[ignore = "需要 ffmpeg 与 ffprobe，用 cargo test -- --include-ignored 运行"]
fn renders_only_requested_segment() {
    let dir = scratch("segment");
    let (video, _) = make_video(&dir);
    let mut job = job(&dir, &video);
    job.range = Some((0.5, 1.0));
    let outcome = job.run(&mut |_| {}).expect("片段渲染应当成功");
    assert_eq!(outcome.frames, 12);
    assert!((outcome.seconds - 0.5).abs() < 0.05);
}

#[test]
#[ignore = "需要 ffmpeg 与 ffprobe，用 cargo test -- --include-ignored 运行"]
fn rejects_inverted_segment() {
    let dir = scratch("bad-segment");
    let (video, _) = make_video(&dir);
    let mut job = job(&dir, &video);
    job.range = Some((1.5, 1.0));
    let err = job.run(&mut |_| {}).expect_err("区间非法应当报错");
    assert!(format!("{err}").contains("片段区间"));
}

#[test]
#[ignore = "需要 ffmpeg 与 ffprobe，用 cargo test -- --include-ignored 运行"]
fn burns_subtitle_or_reports_missing_libass() {
    let dir = scratch("libass");
    let (video, _) = make_video(&dir);
    let subtitle = dir.join("sub.ass");
    std::fs::write(
        &subtitle,
        "[Script Info]\nScriptType: v4.00+\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:00.00,0:00:01.00,Default,,0,0,0,,字幕\n",
    )
    .expect("字幕文件应当可写");
    let mut job = job(&dir, &video);
    job.subtitle = Some(subtitle);
    match job.run(&mut |_| {}) {
        Ok(outcome) => assert!(outcome.frames > 0),
        Err(err) => assert!(format!("{err}").contains("libass"), "{err}"),
    }
}

#[test]
#[ignore = "需要 ffmpeg 与 ffprobe，用 cargo test -- --include-ignored 运行"]
fn dumps_layout_json() {
    let dir = scratch("layout");
    let (video, _) = make_video(&dir);
    let job = job(&dir, &video);
    let path = dir.join("events.json");
    let report = job.dump_layout(&path).expect("导出应当成功");
    assert_eq!(report.events.len(), 4);
    let text = std::fs::read_to_string(&path).expect("导出文件应当可读");
    assert!(text.contains("\"lanes\""));
    assert!(text.contains("\"smile.png\""));
}

#[test]
fn odd_output_size_is_rejected_before_encoding() {
    let metrics = Metrics {
        width: 641,
        height: 361,
        fps: 24.0,
        font_px: 16.0,
        lane_height_px: 22.4,
        icon_px: 14.4,
        icon_pad_px: 0.68,
        stroke_px: 1.3,
        speed_px_s: 86.7,
        top_px: 2.66,
        gap_px: 26.7,
        lanes: 6,
    };
    let dir = scratch("odd");
    let err = cha2hare_toolchain::FramesOut::open(
        Path::new("ffmpeg"),
        &dir.join("odd.mp4"),
        metrics.width,
        metrics.height,
        metrics.fps,
        &EncodeOptions::default(),
    )
    .expect_err("奇数尺寸应当被拒绝");
    assert!(format!("{err}").contains("偶数"));
}
