use crate::error::{Error, Result};
use crate::exec;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ChildStdin;

/// why: 叠到原视频上的成片要带alpha，容器与像素格式由编码器决定，收成枚举后调用处不必记得四条参数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alpha {
    /// why: 剪辑软件普遍认ProRes 4444，体积大但兼容性最好，作为默认。
    ProRes,
    /// why: VP9 webm按需透明编码，体积小得多，适合直接交给网页播放器。
    Vp9,
}

impl Alpha {
    pub const ALL: [Self; 2] = [Self::ProRes, Self::Vp9];

    pub fn slug(self) -> &'static str {
        match self {
            Self::ProRes => "prores",
            Self::Vp9 => "vp9",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "prores" | "prores4444" => Some(Self::ProRes),
            "vp9" | "webm" => Some(Self::Vp9),
            _ => None,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::ProRes => "mov",
            Self::Vp9 => "webm",
        }
    }

    // why: 两个编码器的输出参数整段不同，凑在一起给，参数拼装处只按变体选。
    fn encoder_args(self, crf: u32) -> Vec<String> {
        match self {
            Self::ProRes => vec![
                String::from("-c:v"),
                String::from("prores_ks"),
                String::from("-profile:v"),
                String::from("4444"),
                String::from("-pix_fmt"),
                String::from("yuva444p10le"),
            ],
            Self::Vp9 => vec![
                String::from("-c:v"),
                String::from("libvpx-vp9"),
                String::from("-pix_fmt"),
                String::from("yuva420p"),
                String::from("-crf"),
                format!("{crf}"),
                String::from("-b:v"),
                String::from("0"),
                String::from("-auto-alt-ref"),
                String::from("0"),
            ],
        }
    }

    /// why: 容器与编码器必须配对，扩展名写错时ffmpeg只会甩一句英文，提前拦下并给出正确后缀。
    pub fn accepts(self, path: &Path) -> bool {
        path.extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case(self.extension()))
    }

    // why: `+faststart`是mov/mp4的选项，webm容器不认，透明分支不能顺手带上。
    fn container_args(self) -> Vec<String> {
        match self {
            Self::ProRes => vec![String::from("-movflags"), String::from("+faststart")],
            Self::Vp9 => Vec::new(),
        }
    }

    // why: x264的关键帧间隔交给编码器自己的参数，透明分支用的是别的编码器，不能混用。
    fn keyframe_args(self) -> Vec<String> {
        match self {
            Self::ProRes => Vec::new(),
            Self::Vp9 => vec![String::from("-g"), String::from("120")],
        }
    }
}

/// why: 透明与不透明两种成片共用同一条写入循环，差别只在像素格式与编码器参数，收成一份选项。
#[derive(Debug, Clone)]
pub struct EncodeOptions {
    pub crf: u32,
    pub preset: String,
    pub threads: u32,
    pub source: Option<PathBuf>,
    pub start: f64,
    pub end: f64,
    pub alpha: Option<Alpha>,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self {
            crf: 18,
            preset: String::from("medium"),
            threads: 6,
            source: None,
            start: 0.0,
            end: 0.0,
            alpha: None,
        }
    }
}

impl EncodeOptions {
    pub fn with_alpha(mut self, alpha: Alpha) -> Self {
        self.alpha = Some(alpha);
        self
    }

    /// why: 输入像素格式跟着输出走，带alpha的成片要从rgba读入，否则透明区域会被当成黑色。
    pub fn input_format(&self) -> &'static str {
        match self.alpha {
            Some(_) => "rgba",
            None => "rgb24",
        }
    }
}

#[derive(Debug)]
pub struct FramesOut {
    pipe: exec::Pipe,
    written: usize,
}

impl FramesOut {
    pub fn open(
        ffmpeg: &Path,
        path: &Path,
        width: u32,
        height: u32,
        fps: f64,
        options: &EncodeOptions,
    ) -> Result<Self> {
        if !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err(Error::Capability {
                tool: String::from("ffmpeg"),
                detail: format!("输出尺寸 {width}x{height} 不是偶数，yuv420p 无法编码"),
            });
        }
        let args = encode_args(path, width, height, fps, options);
        let pipe = exec::Pipe::writer(ffmpeg, &args)?;
        Ok(Self { pipe, written: 0 })
    }

    pub fn write_frame(&mut self, frame: &[u8]) -> Result<()> {
        let stdin: &mut ChildStdin = self.pipe.stdin()?;
        stdin
            .write_all(frame)
            .map_err(|err| Error::io("ffmpeg 编码管道", err))?;
        self.written += 1;
        Ok(())
    }

    pub fn finish(self) -> Result<usize> {
        self.pipe.finish("ffmpeg")?;
        Ok(self.written)
    }
}

pub fn encode_args(
    path: &Path,
    width: u32,
    height: u32,
    fps: f64,
    options: &EncodeOptions,
) -> Vec<String> {
    let mut args = vec![
        String::from("-hide_banner"),
        String::from("-loglevel"),
        String::from("error"),
        String::from("-y"),
        String::from("-f"),
        String::from("rawvideo"),
        String::from("-pix_fmt"),
        String::from(options.input_format()),
        String::from("-s"),
        format!("{width}x{height}"),
        String::from("-r"),
        format!("{fps}"),
        String::from("-i"),
        String::from("-"),
    ];
    args.extend(audio_args(options));
    args.extend(match options.alpha {
        Some(alpha) => alpha.encoder_args(options.crf),
        None => vec![
            String::from("-c:v"),
            String::from("libx264"),
            String::from("-preset"),
            options.preset.clone(),
            String::from("-crf"),
            format!("{}", options.crf),
            String::from("-pix_fmt"),
            String::from("yuv420p"),
        ],
    });
    args.extend([String::from("-threads"), format!("{}", options.threads)]);
    if let Some(alpha) = options.alpha {
        args.extend(alpha.keyframe_args());
        args.extend(alpha.container_args());
    } else {
        args.extend([
            String::from("-x264-params"),
            String::from("keyint=120:min-keyint=120"),
            String::from("-movflags"),
            String::from("+faststart"),
        ]);
    }
    args.push(path.display().to_string());
    args
}

// why: 源视频有音轨时一起带出，静音渲染会让成片少一条声道。
fn audio_args(options: &EncodeOptions) -> Vec<String> {
    let Some(source) = options.source.as_deref() else {
        return vec![String::from("-an")];
    };
    vec![
        String::from("-ss"),
        format!("{:.3}", options.start),
        String::from("-t"),
        format!("{:.3}", options.end - options.start),
        String::from("-i"),
        source.display().to_string(),
        String::from("-map"),
        String::from("0:v:0"),
        String::from("-map"),
        String::from("1:a:0"),
        String::from("-c:a"),
        String::from("aac"),
        String::from("-b:a"),
        String::from("192k"),
    ]
}

#[cfg(test)]
mod tests {
    use super::{Alpha, EncodeOptions, encode_args};
    use std::path::{Path, PathBuf};

    fn options(source: Option<&str>) -> EncodeOptions {
        EncodeOptions {
            source: source.map(PathBuf::from),
            start: 1.0,
            end: 2.5,
            ..EncodeOptions::default()
        }
    }

    #[test]
    fn muxes_source_audio_when_present() {
        let args = encode_args(
            Path::new("out.mp4"),
            640,
            360,
            24.0,
            &options(Some("in.mp4")),
        );
        let map = args.iter().filter(|arg| *arg == "-map").count();
        assert_eq!(map, 2);
        assert!(args.iter().any(|arg| arg == "1:a:0"));
        assert!(!args.iter().any(|arg| arg == "-an"));
    }

    #[test]
    fn drops_audio_without_source() {
        let args = encode_args(Path::new("out.mp4"), 640, 360, 24.0, &options(None));
        assert!(args.iter().any(|arg| arg == "-an"));
        assert!(!args.iter().any(|arg| arg == "-map"));
    }

    #[test]
    fn clamps_audio_window_to_segment() {
        let args = encode_args(
            Path::new("out.mp4"),
            640,
            360,
            24.0,
            &options(Some("in.mp4")),
        );
        let index = args.iter().position(|arg| arg == "-t").unwrap();
        assert_eq!(args[index + 1], "1.500");
    }

    #[test]
    fn ends_with_output_path() {
        let args = encode_args(Path::new("out.mp4"), 640, 360, 24.0, &options(None));
        assert_eq!(args.last().map(String::as_str), Some("out.mp4"));
    }

    #[test]
    fn reads_rgb24_when_the_output_is_opaque() {
        let args = encode_args(Path::new("out.mp4"), 640, 360, 24.0, &options(None));
        let index = args.iter().position(|arg| arg == "-pix_fmt").unwrap();
        assert_eq!(args[index + 1], "rgb24");
        assert!(args.iter().any(|arg| arg == "libx264"));
        assert!(!args.iter().any(|arg| arg == "yuva444p10le"));
    }

    #[test]
    fn switches_the_input_format_for_alpha_output() {
        let options = options(None).with_alpha(Alpha::ProRes);
        let args = encode_args(Path::new("out.mov"), 640, 360, 24.0, &options);
        let index = args.iter().position(|arg| arg == "-pix_fmt").unwrap();
        assert_eq!(args[index + 1], "rgba");
        assert!(args.iter().any(|arg| arg == "prores_ks"));
        assert!(args.iter().any(|arg| arg == "4444"));
        assert!(args.iter().any(|arg| arg == "yuva444p10le"));
        assert!(!args.iter().any(|arg| arg == "libx264"));
        assert!(!args.iter().any(|arg| arg == "-x264-params"));
    }

    #[test]
    fn keeps_mov_container_flags_out_of_the_webm_branch() {
        let options = options(None).with_alpha(Alpha::Vp9);
        let args = encode_args(Path::new("out.webm"), 640, 360, 24.0, &options);
        assert!(!args.iter().any(|arg| arg == "-movflags"));
        assert!(args.iter().any(|arg| arg == "libvpx-vp9"));
    }

    #[test]
    fn encodes_vp9_alpha_without_an_alt_ref_frame() {
        let options = options(None).with_alpha(Alpha::Vp9);
        let args = encode_args(Path::new("out.webm"), 640, 360, 24.0, &options);
        assert!(args.iter().any(|arg| arg == "yuva420p"));
        let index = args
            .iter()
            .position(|arg| arg == "-auto-alt-ref")
            .expect("透明VP9必须关掉交替参考帧");
        assert_eq!(args[index + 1], "0");
    }

    #[test]
    fn alpha_keeps_the_source_audio_track() {
        let options = options(Some("in.mp4")).with_alpha(Alpha::ProRes);
        let args = encode_args(Path::new("out.mov"), 640, 360, 24.0, &options);
        assert!(args.iter().any(|arg| arg == "1:a:0"));
    }

    #[test]
    fn parses_every_alpha_spelling() {
        for (text, alpha) in [
            ("prores", Alpha::ProRes),
            ("prores4444", Alpha::ProRes),
            ("vp9", Alpha::Vp9),
            ("webm", Alpha::Vp9),
        ] {
            assert_eq!(Alpha::parse(text), Some(alpha), "{text}");
        }
        assert_eq!(Alpha::parse("gif"), None);
    }

    #[test]
    fn names_the_container_each_alpha_encoder_needs() {
        assert_eq!(Alpha::ProRes.extension(), "mov");
        assert_eq!(Alpha::Vp9.extension(), "webm");
    }

    #[test]
    fn matches_the_extension_case_insensitively() {
        assert!(Alpha::ProRes.accepts(Path::new("out.mov")));
        assert!(Alpha::Vp9.accepts(Path::new("out.WEBM")));
        assert!(!Alpha::ProRes.accepts(Path::new("out.mp4")));
        assert!(!Alpha::Vp9.accepts(Path::new("out")));
    }

    #[test]
    fn passes_the_quality_to_vp9() {
        let options = options(None).with_alpha(Alpha::Vp9);
        let args = encode_args(Path::new("out.webm"), 640, 360, 24.0, &options);
        let index = args.iter().position(|arg| arg == "-crf").unwrap();
        assert_eq!(args[index + 1], "18");
    }
}
