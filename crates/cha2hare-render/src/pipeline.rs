use crate::error::{Error, Result};
use crate::render::video::Progress;
use crate::render::{IconSet, Renderer, still, video};
use crate::subtitle::SegmentSubtitle;
use cha2hare_core::chat::ChatPack;
use cha2hare_core::config::{Config, Metrics};
use cha2hare_core::layout::LayoutReport;
use cha2hare_core::text::Font;
use cha2hare_toolchain::ffmpeg::encode::EncodeOptions;
use cha2hare_toolchain::{Capability, MediaInfo, Requirement, Tool, Toolchain};
use std::path::{Path, PathBuf};

/// why: CLI与GUI共用同一入口，GUI才不会走另一条渲染实现。
#[derive(Debug, Clone)]
pub struct Job {
    pub chats: PathBuf,
    pub emoji_manifest: Option<PathBuf>,
    pub font: PathBuf,
    pub video: PathBuf,
    pub subtitle: Option<PathBuf>,
    pub output: PathBuf,
    pub config: Config,
    pub at: Option<f64>,
    pub range: Option<(f64, f64)>,
    pub encode: EncodeOptions,
    /// why: 工具路径由调用方决定，渲染层只认传进来的那一份。
    pub tools: Toolchain,
}

#[derive(Debug, Clone, Copy)]
pub struct Outcome {
    pub events: usize,
    pub dropped: usize,
    pub lanes: u32,
    pub frames: usize,
    pub seconds: f64,
}

impl Job {
    /// why: 进度经回调外传，渲染层不再直接写stdout，GUI才能接管进度显示。
    pub fn run(&self, progress: &mut dyn FnMut(Progress)) -> Result<Outcome> {
        let ffmpeg = self.tools.path(Tool::Ffmpeg)?;
        if self.subtitle.is_some() {
            let capability = Capability::inspect(ffmpeg, Tool::Ffmpeg)?;
            capability.enforce(&Requirement::default().libass(), Tool::Ffmpeg)?;
        }
        let (info, metrics, report, mut renderer) = self.prepare()?;

        let outcome = match self.at {
            Some(at) => {
                let (shift, window_end) = still::burn_window(at);
                let burn = self.burn_for(shift, window_end)?;
                let request = still::FrameRequest {
                    video: &self.video,
                    output: &self.output,
                    ffmpeg,
                    events: &report.events,
                    metrics,
                    at,
                    subtitle: burn.as_ref().map(SegmentSubtitle::path),
                };
                still::run(&request, &mut renderer, info)?;
                Outcome {
                    frames: 1,
                    seconds: 0.0,
                    ..self.summary(&report)
                }
            }
            None => {
                let (start, end) = self.segment(info.duration)?;
                let burn = self.burn_for(start, end)?;
                let mut request = video::VideoRequest {
                    video: &self.video,
                    output: &self.output,
                    events: &report.events,
                    metrics,
                    encode: self.encode.clone(),
                    start,
                    end,
                    has_audio: info.has_audio,
                    ffmpeg,
                    subtitle: burn.as_ref().map(SegmentSubtitle::path),
                    progress,
                };
                let summary = video::run(&mut request, &mut renderer)?;
                Outcome {
                    frames: summary.frames,
                    seconds: summary.seconds,
                    ..self.summary(&report)
                }
            }
        };
        Ok(outcome)
    }

    fn probe(&self) -> Result<MediaInfo> {
        Ok(MediaInfo::probe(
            self.tools.path(Tool::Ffprobe)?,
            &self.video,
            None,
        )?)
    }

    fn segment(&self, duration: f64) -> Result<(f64, f64)> {
        let (start, end) = self.range.unwrap_or((0.0, duration));
        if !start.is_finite() || end.is_nan() || start < 0.0 || end <= start {
            return Err(Error::Range { start, end });
        }
        if start >= duration {
            return Err(Error::OutOfRange {
                at: start,
                duration,
            });
        }
        Ok((start, end.min(duration)))
    }

    fn burn_for(&self, start: f64, end: f64) -> Result<Option<SegmentSubtitle>> {
        let Some(source) = self.subtitle.as_deref() else {
            return Ok(None);
        };
        SegmentSubtitle::prepare(source, start, end).map(Some)
    }

    fn summary(&self, report: &LayoutReport) -> Outcome {
        Outcome {
            events: report.events.len(),
            dropped: report.dropped,
            lanes: report.lanes,
            frames: 0,
            seconds: 0.0,
        }
    }

    pub fn dump_layout(&self, path: &Path) -> Result<LayoutReport> {
        let (_, metrics, report, _) = self.prepare()?;
        let json = serde_json::to_string_pretty(&Export::new(&metrics, &report))
            .map_err(|err| Error::io(path, std::io::Error::other(err)))?;
        std::fs::write(path, json).map_err(|err| Error::io(path, err))?;
        Ok(report)
    }

    fn prepare(&self) -> Result<(MediaInfo, Metrics, LayoutReport, Renderer)> {
        let info = self.probe()?;
        let metrics = self.config.metrics(info.width, info.height, info.fps)?;
        let pack = ChatPack::load(&self.chats, self.emoji_manifest.as_deref())?;
        let font = Font::load(&self.font, metrics.font_px, metrics.stroke_px)?;
        let report = cha2hare_core::layout::build(&pack.messages, &pack.emoji, &metrics, &font);
        let icons = IconSet::load(&report.events, pack.emoji.icons_dir(), metrics.icon_px);
        let renderer = Renderer::new(metrics, font, icons);
        Ok((info, metrics, report, renderer))
    }
}

#[derive(Debug, serde::Serialize)]
struct Export<'a> {
    config: ExportConfig,
    events: Vec<ExportEvent<'a>>,
}

impl<'a> Export<'a> {
    fn new(metrics: &Metrics, report: &'a LayoutReport) -> Self {
        Self {
            config: ExportConfig {
                width: metrics.width,
                height: metrics.height,
                font_size: metrics.font_px,
                lane_height: metrics.lane_height_px,
                lanes: metrics.lanes,
                speed: metrics.speed_px_s,
                top: metrics.top_px,
                gap: metrics.gap_px,
                icon: metrics.icon_px,
            },
            events: report
                .events
                .iter()
                .map(|event| ExportEvent {
                    s: event.start,
                    e: event.end,
                    y: event.y,
                    w: event.width,
                    lane: event.lane,
                    runs: &event.runs,
                })
                .collect(),
        }
    }
}

#[derive(Debug, serde::Serialize)]
struct ExportConfig {
    width: u32,
    height: u32,
    font_size: f32,
    lane_height: f32,
    lanes: u32,
    speed: f32,
    top: f32,
    gap: f32,
    icon: f32,
}

#[derive(Debug, serde::Serialize)]
struct ExportEvent<'a> {
    s: f64,
    e: f64,
    y: f32,
    w: f32,
    lane: u32,
    runs: &'a [cha2hare_core::layout::event::PlacedRun],
}
