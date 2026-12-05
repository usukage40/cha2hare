use crate::error::{Error, Result};
use crate::exec;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ChildStdin;

/// why: 源视频有音轨时一起带出，静音渲染会让成片少一条声道。
#[derive(Debug, Clone)]
pub struct EncodeOptions {
    pub crf: u32,
    pub preset: String,
    pub threads: u32,
    pub source: Option<PathBuf>,
    pub start: f64,
    pub end: f64,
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
        String::from("rgb24"),
        String::from("-s"),
        format!("{width}x{height}"),
        String::from("-r"),
        format!("{fps}"),
        String::from("-i"),
        String::from("-"),
    ];
    if let Some(source) = options.source.as_deref() {
        args.extend([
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
        ]);
    } else {
        args.push(String::from("-an"));
    }
    args.extend([
        String::from("-c:v"),
        String::from("libx264"),
        String::from("-preset"),
        options.preset.clone(),
        String::from("-crf"),
        format!("{}", options.crf),
        String::from("-pix_fmt"),
        String::from("yuv420p"),
        String::from("-threads"),
        format!("{}", options.threads),
        String::from("-x264-params"),
        String::from("keyint=120:min-keyint=120"),
        String::from("-movflags"),
        String::from("+faststart"),
        path.display().to_string(),
    ]);
    args
}

#[cfg(test)]
mod tests {
    use super::{EncodeOptions, encode_args};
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
        let map: Vec<&String> = args.iter().filter(|arg| *arg == "-map").collect();
        assert_eq!(map.len(), 2);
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
}
