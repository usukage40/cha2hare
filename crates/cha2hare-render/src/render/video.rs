use crate::error::{Error, Result};
use crate::render::Renderer;
use cha2hare_core::config::Metrics;
use cha2hare_core::layout::event::Event;
use cha2hare_toolchain::ffmpeg::encode::EncodeOptions;
use cha2hare_toolchain::{DecodeRequest, FramesIn, FramesOut};
use std::path::Path;

pub struct VideoRequest<'a> {
    pub video: &'a Path,
    pub output: &'a Path,
    pub events: &'a [Event],
    pub metrics: Metrics,
    pub encode: EncodeOptions,
    pub start: f64,
    pub end: f64,
    /// why: 源视频有音轨时随片段一起转码，否则成片会静音。
    pub has_audio: bool,
    pub ffmpeg: &'a Path,
    /// why: 字幕已由调用方按片段平移并裁剪，这里只负责把它交给解码器烧进画面。
    pub subtitle: Option<&'a Path>,
    /// why: 进度经回调外传，渲染层不再直接写stdout，GUI才能接管进度显示。
    pub progress: &'a mut dyn FnMut(Progress),
}

/// why: 一次回调给出帧数、时间与速度，调用方无需自己再记时间起点。
#[derive(Debug, Clone, Copy)]
pub struct Progress {
    pub frames: usize,
    pub seconds: f64,
    pub fps: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct RenderSummary {
    pub frames: usize,
    pub seconds: f64,
}

pub fn run(request: &mut VideoRequest<'_>, renderer: &mut Renderer) -> Result<RenderSummary> {
    let metrics = request.metrics;
    let started = std::time::Instant::now();
    let frame_bytes = metrics.width as usize * metrics.height as usize * 3;
    let mut buffer = vec![0u8; frame_bytes];
    let duration = request.end - request.start;
    let mut decoder = FramesIn::open(&DecodeRequest {
        ffmpeg: request.ffmpeg,
        video: request.video,
        start: request.start,
        duration,
        width: metrics.width,
        height: metrics.height,
        fps: metrics.fps,
        subtitle: request.subtitle,
    })?;
    let mut encode = request.encode.clone();
    if request.has_audio {
        encode.source = Some(request.video.to_path_buf());
        encode.start = request.start;
        encode.end = request.end;
    }
    let mut encoder = FramesOut::open(
        request.ffmpeg,
        request.output,
        metrics.width,
        metrics.height,
        metrics.fps,
        &encode,
    )?;

    let mut armed: Vec<&Event> = Vec::new();
    let mut cursor = 0;
    let mut index = 0usize;

    while decoder.read_frame(&mut buffer)? {
        let t = request.start + index as f64 / metrics.fps;
        while cursor < request.events.len() && request.events[cursor].start <= t {
            armed.push(&request.events[cursor]);
            cursor += 1;
        }
        armed.retain(|event| event.end > t);
        renderer.composite(&mut buffer, t, &armed)?;
        encoder.write_frame(&buffer)?;
        index += 1;

        let stride = (metrics.fps as usize * 10).max(1);
        if index.is_multiple_of(stride) {
            let elapsed = started.elapsed().as_secs_f64().max(1e-6);
            (request.progress)(Progress {
                frames: index,
                seconds: t,
                fps: index as f64 / elapsed,
            });
        }
    }

    decoder.finish()?;
    let frames = encoder.finish()?;
    if frames != index {
        return Err(Error::Internal(format!(
            "编码写入 {frames} 帧，解码读出 {index} 帧，两者不一致"
        )));
    }
    Ok(RenderSummary {
        frames,
        seconds: index as f64 / metrics.fps,
    })
}
