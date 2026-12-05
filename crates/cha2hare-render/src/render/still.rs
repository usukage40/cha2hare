use crate::error::{Error, Result};
use cha2hare_toolchain::{DecodeRequest, FramesIn, MediaInfo};
use std::path::Path;

// why: 单帧解码从`at - preroll`起步，字幕要前移同样的预滚动量才对齐画面。
const SEEK_PREROLL: f64 = 2.0;

const SEEK_MARGIN: f64 = 0.5;

pub struct FrameRequest<'a> {
    pub video: &'a Path,
    pub output: &'a Path,
    pub ffmpeg: &'a Path,
    pub events: &'a [cha2hare_core::layout::event::Event],
    pub metrics: cha2hare_core::config::Metrics,
    pub at: f64,
    /// why: 字幕已按解码起点平移，单帧路径的起点是预滚动之后，不能按at直接切。
    pub subtitle: Option<&'a Path>,
}

pub fn run(
    request: &FrameRequest<'_>,
    renderer: &mut crate::render::Renderer,
    info: MediaInfo,
) -> Result<()> {
    if !request.at.is_finite() || request.at < 0.0 || request.at > info.duration {
        return Err(Error::OutOfRange {
            at: request.at,
            duration: info.duration,
        });
    }
    let metrics = request.metrics;
    let frame_bytes = metrics.width as usize * metrics.height as usize * 3;
    let mut buffer = vec![0u8; frame_bytes];

    let preroll = SEEK_PREROLL.min(request.at);
    let mut decoder = FramesIn::open(&DecodeRequest {
        ffmpeg: request.ffmpeg,
        video: request.video,
        start: request.at - preroll,
        duration: preroll + SEEK_MARGIN,
        width: metrics.width,
        height: metrics.height,
        fps: metrics.fps,
        subtitle: request.subtitle,
    })?;
    let target = (request.at * metrics.fps).round().max(0.0) as usize;
    let skip = (preroll * metrics.fps).round() as usize;
    let mut read = 0usize;
    for _ in 0..skip {
        if !decoder.read_frame(&mut buffer)? {
            break;
        }
        read += 1;
    }
    if read < skip || !decoder.read_frame(&mut buffer)? {
        return Err(Error::NoFrame { at: request.at });
    }
    decoder.finish().ok();

    let t = target as f64 / metrics.fps;
    let active: Vec<&cha2hare_core::layout::event::Event> = request
        .events
        .iter()
        .filter(|event| event.visible_at(t))
        .collect();
    renderer.composite(&mut buffer, t, &active)?;

    let image: image::ImageBuffer<image::Rgb<u8>, _> =
        image::ImageBuffer::from_raw(metrics.width, metrics.height, buffer)
            .ok_or_else(|| Error::Internal(String::from("帧缓冲尺寸与输出图片不一致")))?;
    image
        .save(request.output)
        .map_err(|err| Error::io(request.output, std::io::Error::other(err)))?;
    Ok(())
}

/// why: 单帧解码从`at - preroll`起步，字幕要前移同样的预滚动量才对齐画面。
pub fn burn_window(at: f64) -> (f64, f64) {
    (at - SEEK_PREROLL.min(at), at + SEEK_MARGIN)
}
