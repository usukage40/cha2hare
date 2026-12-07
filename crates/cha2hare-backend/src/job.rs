use crate::cache::{Cache, Fetcher, Http};
use crate::config::Config;
use crate::control::Control;
use crate::error::{Error, Result};
use crate::geometry::Geometry;
use crate::prepare::Prepared;
use crate::progress::{Pace, Progress};
use crate::source::{self, catalog::Catalog};
use crate::subtitle::SegmentSubtitle;
use crate::timeline::Timeline;
use cha2hare_core::layout::build;
use cha2hare_core::text::Font;
use cha2hare_core::{ChatPack, LayoutReport};
use cha2hare_render::Frame;
use cha2hare_render::icon::IconSet;
use cha2hare_render::text::Face;
use cha2hare_toolchain::ffmpeg::decode::DecodeRequest;
use cha2hare_toolchain::ffmpeg::encode::EncodeOptions;
use cha2hare_toolchain::{
    Capability, FramesIn, FramesOut, MediaInfo, Requirement, Tool, Toolchain,
};
use std::path::{Path, PathBuf};

const SEEK_PREROLL: f64 = 2.0;

const SEEK_MARGIN: f64 = 0.5;

/// why: 渲染几十秒的成片要能中途叫停，任务结构里带上开关，循环每帧问一次。
pub struct Job {
    pub task: Task,
    pub tools: Toolchain,
    pub control: Control,
    pub cache: Cache,
    fetch: Box<dyn Fetcher + Send + Sync>,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Job")
            .field("task", &self.task)
            .field("cache", &self.cache)
            .finish()
    }
}

/// why: 出图、出片、导出布局与只探测是四件事，参数与产物都不同，用枚举分开比一堆Option清楚。
#[derive(Debug, Clone)]
pub enum Task {
    Still {
        input: Input,
        output: PathBuf,
        at: f64,
    },
    Video {
        input: Input,
        output: PathBuf,
        range: Option<(f64, f64)>,
        encode: EncodeOptions,
    },
    Layout {
        input: Input,
        output: PathBuf,
    },
    Probe {
        video: PathBuf,
    },
}

/// why: 有没有原视频决定帧从哪来，把两者并成一个来源，下游只需按变体取帧。
#[derive(Debug, Clone)]
pub enum Source {
    Video(PathBuf),
    Timeline(Timeline),
}

impl Source {
    pub fn video(&self) -> Option<&Path> {
        match self {
            Self::Video(path) => Some(path),
            Self::Timeline(_) => None,
        }
    }
}

/// why: 每次任务都要重新声明聊天记录与字体，来源判定在载入时一次完成。
#[derive(Debug, Clone)]
pub struct Input {
    pub chats: PathBuf,
    pub font: PathBuf,
    pub source: Source,
    pub emoji: Option<PathBuf>,
    pub subtitle: Option<PathBuf>,
    pub config: Config,
}

impl Input {
    /// why: 透明只由来源决定，有原视频就一定不透明，避免两处各自判断而给出不一致的帧格式。
    pub fn transparent(&self) -> bool {
        matches!(self.source, Source::Timeline(_))
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Outcome {
    pub events: usize,
    pub dropped: usize,
    pub lanes: u32,
    pub frames: usize,
    pub seconds: f64,
}

impl Job {
    /// why: 缓存目录由调用方在启动时给定，缺省时退回用户数据目录，取图一律走这个缓存。
    pub fn new(task: Task, tools: Toolchain, cache: Cache) -> Self {
        Self {
            task,
            tools,
            control: Control::new(),
            cache,
            fetch: Box::new(Http),
        }
    }

    /// why: 测试与离线场景要把取图换成假实现，避免整条链路依赖网络。
    pub fn with_fetcher(mut self, fetch: Box<dyn Fetcher + Send + Sync>) -> Self {
        self.fetch = fetch;
        self
    }

    pub fn run(&self, progress: &mut dyn FnMut(Progress)) -> Result<Outcome> {
        match &self.task {
            Task::Still { input, output, at } => self.still(input, output, *at, progress),
            Task::Video {
                input,
                output,
                range,
                encode,
            } => self.video(input, output, *range, encode, progress),
            Task::Layout { input, output } => self.layout(input, output, progress),
            Task::Probe { video } => self.probe_only(video, progress),
        }
    }

    fn probe_only(&self, video: &Path, progress: &mut dyn FnMut(Progress)) -> Result<Outcome> {
        (progress)(Progress::Probing);
        let info = self.probe(video)?;
        (progress)(Progress::Done {
            seconds: info.duration,
        });
        Ok(Outcome {
            seconds: info.duration,
            ..Outcome::default()
        })
    }

    fn layout(
        &self,
        input: &Input,
        output: &Path,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Outcome> {
        let prepared = self.prepare(input, progress)?;
        let json = serde_json::to_string_pretty(&Export::new(&prepared))
            .map_err(|err| Error::io(output, std::io::Error::other(err)))?;
        std::fs::write(output, json).map_err(|err| Error::io(output, err))?;
        Ok(summary(&prepared, 0, 0.0))
    }

    fn still(
        &self,
        input: &Input,
        output: &Path,
        at: f64,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Outcome> {
        let prepared = self.prepare(input, progress)?;
        if !at.is_finite() || at < 0.0 || at > prepared.info.duration {
            return Err(Error::OutOfRange {
                at,
                duration: prepared.info.duration,
            });
        }
        let geometry = prepared.geometry;
        let mut frame = blank(&prepared);
        if let Some(video) = input.source.video() {
            self.decode_still(input, video, &geometry, &mut frame, at)?;
        }

        let mut renderer = prepared.renderer();
        let active: Vec<&cha2hare_core::Event> = prepared
            .report
            .events
            .iter()
            .filter(|event| cha2hare_render::visible_at(event, at))
            .collect();
        renderer.draw(&mut frame, at, &active)?;
        frame.save(output)?;
        (progress)(Progress::Done { seconds: at });
        Ok(summary(&prepared, 1, 0.0))
    }

    fn video(
        &self,
        input: &Input,
        output: &Path,
        range: Option<(f64, f64)>,
        encode: &EncodeOptions,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Outcome> {
        let prepared = self.prepare(input, progress)?;
        let geometry = prepared.geometry;
        geometry.ensure_even()?;
        let (start, end) = segment(range, prepared.info.duration)?;
        let ffmpeg = self.tools.path(Tool::Ffmpeg)?;
        let burn = self.burn(input, (start, end))?;
        let (mut decoder, options) = self.open(
            input,
            &geometry,
            (start, end),
            prepared.info.has_audio,
            encode,
            burn.as_ref(),
        )?;
        let mut encoder = FramesOut::open(
            ffmpeg,
            output,
            geometry.width,
            geometry.height,
            geometry.fps,
            &options,
        )?;

        let mut frame = blank(&prepared);
        let mut renderer = prepared.renderer();
        let events = &prepared.report.events;
        let total = geometry.total_frames(start, end);
        let mut armed: Vec<&cha2hare_core::Event> = Vec::new();
        let mut cursor = 0usize;
        let mut index = 0usize;
        let mut pace = Pace::default();
        loop {
            let filled = match decoder.as_mut() {
                Some(decoder) => decoder.read_frame(frame.pixels_mut())?,
                None if index < total => {
                    frame.pixels_mut().fill(0);
                    true
                }
                None => false,
            };
            if !filled {
                break;
            }
            if self.control.is_cancelled() {
                return Err(Error::cancelled());
            }
            let t = start + index as f64 * geometry.frame_seconds();
            while cursor < events.len() && events[cursor].start <= t {
                armed.push(&events[cursor]);
                cursor += 1;
            }
            armed.retain(|event| event.end > t);
            renderer.draw(&mut frame, t, &armed)?;
            encoder.write_frame(frame.pixels())?;
            index += 1;

            let stride = (geometry.fps as usize * 10).max(1);
            if index.is_multiple_of(stride) {
                let fps = pace.sample(index);
                (progress)(Progress::Rendering {
                    frames: index,
                    total,
                    seconds: t,
                    fps,
                });
            }
        }
        if let Some(decoder) = decoder {
            decoder.finish()?;
        }
        let frames = encoder.finish()?;
        if frames != index {
            return Err(Error::Internal(format!(
                "编码写入 {frames} 帧，解码读出 {index} 帧，两者不一致"
            )));
        }
        let seconds = index as f64 * geometry.frame_seconds();
        (progress)(Progress::Done { seconds });
        Ok(summary(&prepared, frames, seconds))
    }

    // why: 解码器与编码选项都取决于来源：有视频时走ffmpeg解码并带源音轨，无视频时只要一份空帧。
    fn open(
        &self,
        input: &Input,
        geometry: &Geometry,
        window: (f64, f64),
        has_audio: bool,
        encode: &EncodeOptions,
        burn: Option<&SegmentSubtitle>,
    ) -> Result<(Option<FramesIn>, EncodeOptions)> {
        let (start, end) = window;
        let decoder = match input.source.video() {
            Some(video) => Some(FramesIn::open(&DecodeRequest {
                ffmpeg: self.tools.path(Tool::Ffmpeg)?,
                video,
                start,
                duration: end - start,
                width: geometry.width,
                height: geometry.height,
                fps: geometry.fps,
                subtitle: burn.map(SegmentSubtitle::path),
            })?),
            None => None,
        };
        let mut options = encode.clone();
        if has_audio && let Some(source) = input.source.video() {
            options.source = Some(source.to_path_buf());
            options.start = start;
            options.end = end;
        }
        Ok((decoder, options))
    }

    fn prepare(&self, input: &Input, progress: &mut dyn FnMut(Progress)) -> Result<Prepared> {
        (progress)(Progress::Probing);
        let info = match &input.source {
            Source::Video(video) => self.probe(video)?,
            Source::Timeline(timeline) => timeline.info(),
        };
        let geometry = Geometry::resolve(&input.config, info.width, info.height, info.fps)?;
        self.check_source(input)?;
        if input.subtitle.is_some() {
            Capability::inspect(self.tools.path(Tool::Ffmpeg)?, Tool::Ffmpeg)?
                .enforce(&Requirement::default().libass(), Tool::Ffmpeg)?;
        }
        let transparent = input.transparent();
        let loaded = source::load(&input.chats)?;
        let messages = loaded.pack.messages.len();
        (progress)(Progress::Layout { events: messages });
        let report = layout(&loaded.pack, &input.font, &geometry)?;
        let icons = self.load_icons(input, &loaded.icons, &report, geometry.metrics.icon_px)?;
        let face = Face::load(&input.font, geometry.font_px, geometry.stroke_px)?;
        Ok(Prepared {
            info,
            geometry,
            report,
            face,
            icons,
            transparent,
        })
    }

    // why: 无视频时字幕没有可烧录的底片，透明成片也无法从源视频取音轨，两条都要在开跑前拦下。
    fn check_source(&self, input: &Input) -> Result<()> {
        if input.source.video().is_some() {
            return Ok(());
        }
        if input.subtitle.is_some() {
            return Err(Error::Usage(String::from(
                "没有视频时字幕无处烧录，请去掉字幕参数",
            )));
        }
        Ok(())
    }

    fn probe(&self, video: &Path) -> Result<MediaInfo> {
        Ok(MediaInfo::probe(
            self.tools.path(Tool::Ffprobe)?,
            video,
            None,
        )?)
    }

    // why: 单帧要从时刻前几秒开始解码再丢帧，只按时刻定位会落在关键帧上，画面差出一些。
    fn decode_still(
        &self,
        input: &Input,
        video: &Path,
        geometry: &Geometry,
        frame: &mut Frame,
        at: f64,
    ) -> Result<()> {
        let ffmpeg = self.tools.path(Tool::Ffmpeg)?;
        let preroll = SEEK_PREROLL.min(at);
        let burn = self.burn(input, (at - preroll, at + SEEK_MARGIN))?;
        let mut decoder = FramesIn::open(&DecodeRequest {
            ffmpeg,
            video,
            start: at - preroll,
            duration: preroll + SEEK_MARGIN,
            width: geometry.width,
            height: geometry.height,
            fps: geometry.fps,
            subtitle: burn.as_ref().map(SegmentSubtitle::path),
        })?;
        let skip = (preroll * geometry.fps).round() as usize;
        let mut read = 0usize;
        for _ in 0..skip {
            if !decoder.read_frame(frame.pixels_mut())? {
                break;
            }
            read += 1;
        }
        if read < skip || !decoder.read_frame(frame.pixels_mut())? {
            return Err(Error::NoFrame { at });
        }
        decoder.finish().ok();
        Ok(())
    }

    fn burn(&self, input: &Input, window: (f64, f64)) -> Result<Option<SegmentSubtitle>> {
        let Some(source) = input.subtitle.as_deref() else {
            return Ok(None);
        };
        SegmentSubtitle::prepare(source, window.0, window.1).map(Some)
    }

    // why: 清单登记过的id先查本地，直播回放带来的id再从缓存取，取不到就报错，不留下缺图成片。
    fn load_icons(
        &self,
        input: &Input,
        icons: &std::collections::BTreeMap<String, String>,
        report: &LayoutReport,
        side: f32,
    ) -> Result<IconSet> {
        let catalog = match emoji_manifest(input).as_deref() {
            Some(manifest) => Some(Catalog::load(manifest)?),
            None => None,
        };
        let mut entries: Vec<(String, PathBuf)> = Vec::new();
        for id in IconSet::wanted(&report.events) {
            if let Some(path) = catalog.as_ref().and_then(|catalog| catalog.resolve(&id)) {
                entries.push((id, path));
                continue;
            }
            if let Some(url) = icons.get(&id) {
                let path = self.cache.require(&id, url, self.fetch.as_ref())?;
                entries.push((id, path));
            }
        }
        Ok(IconSet::load(&entries, side.round().max(1.0) as u32)?)
    }
}

// why: 抓取阶段把清单与图标落在danmaku.jsonl同目录，缺省直接取它，用户不必每次再指一遍。
fn emoji_manifest(input: &Input) -> Option<PathBuf> {
    if input.emoji.is_some() {
        return input.emoji.clone();
    }
    let sibling = input
        .chats
        .parent()
        .unwrap_or(Path::new("."))
        .join("emoji.json");
    sibling.is_file().then_some(sibling)
}

// why: 有原视频时帧来自rgb24解码管道，不透明底可直接叠加；无视频时整帧透明，需带alpha的缓冲。
fn blank(prepared: &Prepared) -> Frame {
    let geometry = prepared.geometry;
    if prepared.transparent {
        Frame::alpha(geometry.width, geometry.height)
    } else {
        Frame::new(geometry.width, geometry.height)
    }
}

fn layout(pack: &ChatPack, font: &Path, geometry: &Geometry) -> Result<LayoutReport> {
    let bytes = std::fs::read(font).map_err(|err| Error::io(font, err))?;
    let core_font = Font::from_bytes(&bytes, geometry.font_px)?;
    Ok(build(&pack.messages, &geometry.metrics, &core_font))
}

fn segment(range: Option<(f64, f64)>, duration: f64) -> Result<(f64, f64)> {
    let (start, end) = range.unwrap_or((0.0, duration));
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

fn summary(prepared: &Prepared, frames: usize, seconds: f64) -> Outcome {
    Outcome {
        events: prepared.report.events.len(),
        dropped: prepared.report.dropped.len(),
        lanes: prepared.report.lanes,
        frames,
        seconds,
    }
}

#[derive(Debug, serde::Serialize)]
struct Export {
    config: ExportConfig,
    events: Vec<ExportEvent>,
    dropped: usize,
}

impl Export {
    fn new(prepared: &Prepared) -> Self {
        let m = prepared.geometry.metrics;
        Self {
            config: ExportConfig {
                width: prepared.geometry.width,
                height: prepared.geometry.height,
                fps: prepared.geometry.fps,
                font_size: prepared.geometry.font_px,
                lane_height: m.lane_height_px,
                lanes: m.lanes,
                speed: m.speed_px_s,
                top: m.top_px,
                gap: m.gap_px,
                icon: m.icon_px,
            },
            events: prepared
                .report
                .events
                .iter()
                .map(|event| ExportEvent {
                    s: event.start,
                    e: event.end,
                    y: event.y,
                    w: event.width,
                    lane: event.lane,
                    runs: event.runs.clone(),
                })
                .collect(),
            dropped: prepared.report.dropped.len(),
        }
    }
}

#[derive(Debug, serde::Serialize)]
struct ExportConfig {
    width: u32,
    height: u32,
    fps: f64,
    font_size: f32,
    lane_height: f32,
    lanes: u32,
    speed: f32,
    top: f32,
    gap: f32,
    icon: f32,
}

#[derive(Debug, serde::Serialize)]
struct ExportEvent {
    s: f64,
    e: f64,
    y: f32,
    w: f32,
    lane: u32,
    runs: Vec<cha2hare_core::PlacedRun>,
}
