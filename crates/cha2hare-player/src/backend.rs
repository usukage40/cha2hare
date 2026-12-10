//! why: 引擎入口。GPUI的surface只采样420f全范围NV12，VideoToolbox默认按源标记出420v，
//! 普通MP4因此退回BGRA图集：解码后多一次CPU转换加一次图集上传，1080p60占用从7%涨到47%。
//! 包装后端把StreamInfo标成全范围再交给VideoToolbox，它会重算样本而非只改标记
//! （Y从12..217变成0..234），输出仍是零拷贝的IOSurface。
//! 最佳情况是8-bit SDR且要原生帧；HDR与10-bit保留源范围，走图块回退。
//! 上游若在native且8-bit时默认请求全范围，本文件的包装后端即可删除。

use alhazen_core::{FrameFormat, Player, PlayerConfig, Source};
use std::path::Path;

#[cfg(target_os = "macos")]
const FORMATS: &[FrameFormat] = &[FrameFormat::Native, FrameFormat::Bgra];

#[cfg(not(target_os = "macos"))]
const FORMATS: &[FrameFormat] = &[FrameFormat::Bgra];

/// why: 探针与播放器共用这条路径，性能取决于这里选的后端。
pub fn open_engine(path: &Path) -> alhazen_core::Result<Player> {
    let config = PlayerConfig {
        autoplay: true,
        frame_formats: FORMATS.to_vec(),
        #[cfg(target_os = "macos")]
        registry: Some(std::sync::Arc::new(full_range::registry())),
        ..Default::default()
    };
    Player::open(Source::File(path.to_owned()), config)
}

#[cfg(target_os = "macos")]
mod full_range {
    use alhazen_core::Result;
    use alhazen_core::apple::AppleBackend;
    use alhazen_core::backend::{Backend, Registry};
    use alhazen_core::decode::{AudioDecoder, VideoDecoder};
    use alhazen_core::demux::{ContainerFormat, Demuxer, StreamInfo};
    use alhazen_core::output::OutputPrefs;
    use alhazen_core::source::MediaSource;
    use std::sync::Arc;

    // why: GPUI的surface只采样全范围YCbCr，而VideoToolbox默认跟随源的标记，这里抢先要全范围。
    pub(super) fn registry() -> Registry {
        let mut registry = Registry::with_defaults();
        registry.register(Arc::new(FullRange(AppleBackend::new(true))));
        registry
    }

    struct FullRange(AppleBackend);

    impl Backend for FullRange {
        fn name(&self) -> &'static str {
            self.0.name()
        }

        fn priority(&self) -> i32 {
            self.0.priority() + 1
        }

        fn supports_container(&self, format: ContainerFormat) -> bool {
            self.0.supports_container(format)
        }

        fn open_demuxer(
            &self,
            format: ContainerFormat,
            source: Box<dyn MediaSource>,
        ) -> Result<Box<dyn Demuxer>> {
            self.0.open_demuxer(format, source)
        }

        fn supports_video(&self, stream: &StreamInfo) -> bool {
            self.0.supports_video(stream)
        }

        fn open_video_decoder(
            &self,
            stream: &StreamInfo,
            threads: usize,
            prefs: OutputPrefs,
        ) -> Result<Box<dyn VideoDecoder>> {
            if prefs.native && !is_hdr(stream) {
                let mut tuned = stream.clone();
                tuned.full_range = Some(true);
                return self.0.open_video_decoder(&tuned, threads, prefs);
            }
            self.0.open_video_decoder(stream, threads, prefs)
        }

        fn supports_audio(&self, stream: &StreamInfo) -> bool {
            self.0.supports_audio(stream)
        }

        fn open_audio_decoder(&self, stream: &StreamInfo) -> Result<Box<dyn AudioDecoder>> {
            self.0.open_audio_decoder(stream)
        }
    }

    // why: HDR的转移函数不由范围标记描述，改了范围只会把画面弄错，交给BGRA路径。
    fn is_hdr(stream: &StreamInfo) -> bool {
        matches!(stream.transfer, Some(16) | Some(18))
    }
}
