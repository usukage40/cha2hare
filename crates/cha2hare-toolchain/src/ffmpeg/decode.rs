use crate::error::{Error, Result};
use crate::exec;
use std::io::Read;
use std::path::Path;
use std::process::ChildStdout;

/// why: 字幕在解码阶段由libass烧进rgb24帧，弹幕随后才叠加，顺序决定谁在上层。
#[derive(Debug, Clone)]
pub struct DecodeRequest<'a> {
    pub ffmpeg: &'a Path,
    pub video: &'a Path,
    pub start: f64,
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub subtitle: Option<&'a Path>,
}

#[derive(Debug)]
pub struct FramesIn {
    pipe: exec::Pipe,
    frame_bytes: usize,
}

impl FramesIn {
    pub fn open(request: &DecodeRequest<'_>) -> Result<Self> {
        let frame_bytes = request.width as usize * request.height as usize * 3;
        let args = decode_args(request);
        let pipe = exec::Pipe::reader(request.ffmpeg, &args)?;
        Ok(Self { pipe, frame_bytes })
    }

    pub fn read_frame(&mut self, buffer: &mut [u8]) -> Result<bool> {
        if buffer.len() != self.frame_bytes {
            return Err(Error::Io {
                path: std::path::PathBuf::from("帧缓冲"),
                source: std::io::Error::other(format!(
                    "缓冲 {} 字节与画面 {} 字节不一致",
                    buffer.len(),
                    self.frame_bytes
                )),
            });
        }
        let stdout: &mut ChildStdout = self.pipe.stdout()?;
        let mut filled = 0;
        while filled < buffer.len() {
            let read = stdout
                .read(&mut buffer[filled..])
                .map_err(|err| Error::io("ffmpeg 解码管道", err))?;
            if read == 0 {
                return Ok(false);
            }
            filled += read;
        }
        Ok(true)
    }

    pub fn finish(self) -> Result<()> {
        self.pipe.finish("ffmpeg").map(|_| ())
    }
}

pub fn decode_args(request: &DecodeRequest<'_>) -> Vec<String> {
    let mut args = vec![
        String::from("-hide_banner"),
        String::from("-loglevel"),
        String::from("error"),
        String::from("-ss"),
        format!("{:.3}", request.start),
        String::from("-t"),
        format!("{:.3}", request.duration),
        String::from("-i"),
        request.video.display().to_string(),
        String::from("-an"),
    ];
    if let Some(burn) = request.subtitle {
        args.push(String::from("-vf"));
        args.push(format!("ass={}", escape_filter_path(burn)));
    }
    args.extend([
        String::from("-f"),
        String::from("rawvideo"),
        String::from("-pix_fmt"),
        String::from("rgb24"),
        String::from("-r"),
        format!("{}", request.fps),
        String::from("-"),
    ]);
    args
}

/// why: 滤镜串里的`:`、`,`、`[]`会被当成分隔符，路径必须先转义才能交给`-vf`。
pub fn escape_filter_path(path: &Path) -> String {
    let mut escaped = String::new();
    for ch in path.display().to_string().chars() {
        if matches!(ch, '\\' | ':' | '\'' | '[' | ']' | ',' | ';') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::{DecodeRequest, decode_args, escape_filter_path};
    use std::path::Path;

    fn request(subtitle: Option<&Path>) -> DecodeRequest<'_> {
        DecodeRequest {
            ffmpeg: Path::new("ffmpeg"),
            video: Path::new("in.mp4"),
            start: 1.5,
            duration: 2.0,
            width: 640,
            height: 360,
            fps: 24.0,
            subtitle,
        }
    }

    #[test]
    fn escapes_filter_metacharacters() {
        assert_eq!(
            escape_filter_path(Path::new("/tmp/a:b'c[D].ass")),
            "/tmp/a\\:b\\'c\\[D\\].ass"
        );
        assert_eq!(
            escape_filter_path(Path::new("/tmp/a;b.ass")),
            "/tmp/a\\;b.ass"
        );
    }

    #[test]
    fn leaves_plain_paths_alone() {
        assert_eq!(
            escape_filter_path(Path::new("/tmp/plain.ass")),
            "/tmp/plain.ass"
        );
    }

    #[test]
    fn omits_filter_without_subtitle() {
        let args = decode_args(&request(None));
        assert!(!args.iter().any(|arg| arg == "-vf"));
    }

    #[test]
    fn burns_subtitle_before_overlay() {
        let args = decode_args(&request(Some(Path::new("/tmp/s.ass"))));
        let index = args.iter().position(|arg| arg == "-vf").unwrap();
        assert_eq!(args[index + 1], "ass=/tmp/s.ass");
        assert_eq!(args.last().map(String::as_str), Some("-"));
    }

    #[test]
    fn formats_timing_with_milliseconds() {
        let args = decode_args(&request(None));
        let start = args.iter().position(|arg| arg == "-ss").unwrap();
        assert_eq!(args[start + 1], "1.500");
    }
}
