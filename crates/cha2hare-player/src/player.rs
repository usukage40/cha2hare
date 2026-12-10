//! why: 解码线程从不碰GPUI状态，实体只保存最新一帧与播放进度，界面按刷新率取用。

use crate::danmaku::{Danmaku, Layer};
use alhazen_core::{Player, PlayerEvent, PlayerState, VideoFrame};
use cha2hare_backend::Preview;
use gpui::{Context, RenderImage, Task};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

const TICK: Duration = Duration::from_millis(16);

// why: 原生缓冲只有能直接上屏时才留着，否则退成图块，两条路对合成层同形。
#[derive(Clone)]
pub(crate) enum Frame {
    #[cfg(target_os = "macos")]
    Native(alhazen_core::apple::NativeFrame),
    Image(Arc<RenderImage>),
}

impl Frame {
    pub(crate) fn size(&self) -> (u32, u32) {
        match self {
            #[cfg(target_os = "macos")]
            Self::Native(frame) => (frame.width, frame.height),
            Self::Image(image) => {
                let size = image.size(0);
                (u32::from(size.width), u32::from(size.height))
            }
        }
    }
}

/// why: 对外只有打开、播放控制与取帧三件事，解码细节留在引擎里。
pub struct VideoPlayer {
    player: Option<Player>,
    danmaku: Option<Danmaku>,
    frame: Option<Frame>,
    retired: Vec<Arc<RenderImage>>,
    state: PlayerState,
    duration: Option<Duration>,
    position: Duration,
    error: Option<String>,
    warning: Option<String>,
    opening: Option<Receiver<alhazen_core::Result<Player>>>,
    task: Option<Task<()>>,
    pts: Option<Duration>,
    display: Option<(u32, u32)>,
}

impl Default for VideoPlayer {
    fn default() -> Self {
        Self {
            player: None,
            danmaku: None,
            frame: None,
            retired: Vec::new(),
            state: PlayerState::Paused,
            duration: None,
            position: Duration::ZERO,
            error: None,
            warning: None,
            opening: None,
            task: None,
            pts: None,
            display: None,
        }
    }
}

impl VideoPlayer {
    pub fn new() -> Self {
        Self::default()
    }

    /// why: 换文件时旧引擎连同解码线程一起丢掉，不同文件不共享解码状态。
    pub fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.clear();
        self.state = PlayerState::Loading;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(crate::backend::open_engine(&path));
        });
        self.opening = Some(receiver);
        self.task = Some(cx.spawn(async move |this, cx| {
            loop {
                if this.update(cx, |player, cx| player.step(cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(TICK).await;
            }
        }));
        cx.notify();
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        if let Some(player) = &self.player {
            match player.state() {
                PlayerState::Playing | PlayerState::Buffering => player.pause(),
                _ => player.play(),
            }
            self.state = player.state();
        }
        cx.notify();
    }

    pub fn seek(&mut self, to: Duration, cx: &mut Context<Self>) {
        if let Some(player) = &self.player {
            player.seek(to);
            self.position = to;
        }
        cx.notify();
    }

    pub fn state(&self) -> &PlayerState {
        &self.state
    }

    pub fn is_playing(&self) -> bool {
        matches!(self.state, PlayerState::Playing | PlayerState::Buffering)
    }

    pub fn position(&self) -> Duration {
        self.position
    }

    pub fn duration(&self) -> Option<Duration> {
        self.duration
    }

    /// why: 进度条只认0到1，时长未知时停在起点。
    pub fn progress(&self) -> f32 {
        let Some(duration) = self.duration else {
            return 0.0;
        };
        if duration.is_zero() {
            return 0.0;
        }
        (self.position.as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0)
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// why: 播放中失去声音这类非致命原因，供界面在红灯行说明。
    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    pub fn video_size(&self) -> Option<(u32, u32)> {
        self.player.as_ref().and_then(Player::video_size)
    }

    /// why: 弹幕随一次准备结果挂上，换文件时连同播放器一起丢弃。
    pub fn attach(&mut self, preview: Preview, cx: &mut Context<Self>) {
        self.danmaku = Some(Danmaku::new(preview));
        cx.notify();
    }

    pub(crate) fn paintables(&mut self, width: u32, height: u32) -> Paintables {
        self.set_display(width, height);
        let frame = self.next_frame();
        let t = self.position.as_secs_f64();
        let overlay = self.danmaku.as_mut().map(|danmaku| Overlay {
            width: danmaku.width(),
            layers: danmaku.layers(t),
        });
        let retired_layers = self
            .danmaku
            .as_mut()
            .map(Danmaku::take_retired)
            .unwrap_or_default();
        Paintables {
            frame,
            retired_frames: self.take_retired(),
            overlay,
            retired_layers,
        }
    }

    pub(crate) fn next_frame(&mut self) -> Option<Frame> {
        if let Some(player) = &self.player
            && let Some(video) = player.current_frame()
        {
            let pts = video.pts();
            if self.pts != Some(pts) {
                self.pts = Some(pts);
                if let Some(frame) = to_frame(video)
                    && let Some(Frame::Image(old)) = self.frame.replace(frame)
                {
                    self.retired.push(old);
                }
            }
        }
        self.frame.clone()
    }

    // why: 解码按显示区域降采样，4K源不必付全尺寸的转换成本。
    pub(crate) fn set_display(&mut self, width: u32, height: u32) {
        let size = (width.max(1), height.max(1));
        if self.display == Some(size) {
            return;
        }
        self.display = Some(size);
        if let Some(player) = &self.player {
            player.set_max_output_size(Some(size));
        }
    }

    pub(crate) fn take_retired(&mut self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.retired)
    }

    fn clear(&mut self) {
        self.player = None;
        self.danmaku = None;
        self.frame = None;
        self.retired.clear();
        self.duration = None;
        self.position = Duration::ZERO;
        self.error = None;
        self.warning = None;
        self.opening = None;
        self.task = None;
        self.pts = None;
        self.state = PlayerState::Paused;
    }

    fn step(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = self.poll_open();
        let mut events = Vec::new();
        if let Some(player) = &self.player {
            let channel = player.events();
            while let Ok(event) = channel.try_recv() {
                events.push(event);
            }
        }
        for event in events {
            changed |= self.apply(event);
        }
        if let Some(player) = &self.player {
            let position = player.position();
            if position != self.position {
                self.position = position;
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
        changed
    }

    fn poll_open(&mut self) -> bool {
        let Some(receiver) = self.opening.take() else {
            return false;
        };
        match receiver.try_recv() {
            Ok(Ok(player)) => {
                if let Some(size) = self.display {
                    player.set_max_output_size(Some(size));
                }
                self.duration = player.duration();
                self.state = player.state();
                self.player = Some(player);
                true
            }
            Ok(Err(error)) => {
                self.error = Some(error.to_string());
                self.state = PlayerState::Error(Arc::new(error));
                true
            }
            Err(TryRecvError::Empty) => {
                self.opening = Some(receiver);
                false
            }
            Err(TryRecvError::Disconnected) => {
                self.error = Some(String::from("解码线程提前退出"));
                true
            }
        }
    }

    fn apply(&mut self, event: PlayerEvent) -> bool {
        match event {
            PlayerEvent::StateChanged(state) => {
                let changed = self.state != state;
                self.state = state;
                changed
            }
            PlayerEvent::Error(error) => {
                self.error = Some(error.to_string());
                true
            }
            PlayerEvent::Ended => true,
            PlayerEvent::FrameReady => true,
            PlayerEvent::Warning(message) if is_audio_warning(&message) => {
                self.warning = Some(message);
                true
            }
            PlayerEvent::Warning(_) => false,
            PlayerEvent::VariantChanged(_) => false,
        }
    }
}

// why: 引擎的warning没有分类，音频失效的三类消息只能按文案前缀认出来。
fn is_audio_warning(message: &str) -> bool {
    message.starts_with("audio ") || message.starts_with("no audio output")
}

// why: 一帧要同时交出画面与弹幕，元素只做一次update就能拿到本次绘制要用的全部素材。
pub(crate) struct Paintables {
    pub frame: Option<Frame>,
    pub retired_frames: Vec<Arc<RenderImage>>,
    pub overlay: Option<Overlay>,
    pub retired_layers: Vec<Arc<RenderImage>>,
}

pub(crate) struct Overlay {
    pub width: u32,
    pub layers: Vec<Layer>,
}

fn to_frame(video: VideoFrame) -> Option<Frame> {
    match video {
        VideoFrame::Bgra {
            width,
            height,
            bgra,
            ..
        } => image_from_bgra(width, height, &bgra).map(Frame::Image),
        VideoFrame::Yuv(frame) => image_from_yuv(&frame).map(Frame::Image),
        #[cfg(target_os = "macos")]
        VideoFrame::Native(frame) => {
            if crate::element::drawable(&frame) {
                Some(Frame::Native(frame))
            } else {
                let yuv = frame.to_yuv().ok()?;
                image_from_yuv(&yuv).map(Frame::Image)
            }
        }
    }
}

fn image_from_yuv(frame: &alhazen_core::decode::YuvFrame) -> Option<Arc<RenderImage>> {
    let mut bgra = Vec::new();
    alhazen_core::convert::frame_to_bgra(frame, &mut bgra).ok()?;
    image_from_bgra(frame.width, frame.height, &bgra)
}

fn image_from_bgra(width: u32, height: u32, bgra: &[u8]) -> Option<Arc<RenderImage>> {
    let buffer = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(width, height, bgra.to_vec())?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_warning_becomes_the_visible_reason() {
        let mut player = VideoPlayer::default();
        let message = "audio track 2 not played: unsupported codec Aac (tried backends: none)";
        assert!(player.apply(PlayerEvent::Warning(String::from(message))));
        assert_eq!(player.warning(), Some(message));
    }

    #[test]
    fn other_warnings_stay_out_of_the_interface() {
        let mut player = VideoPlayer::default();
        let message = "videotoolbox H264 cannot decode; switching to native";
        assert!(!player.apply(PlayerEvent::Warning(String::from(message))));
        assert!(player.warning().is_none());
    }
}
