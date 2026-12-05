use crate::error::{Error, Result};
use crate::exec;
use serde::Deserialize;
use std::path::Path;

/// why: 探测结果跨模块传递，旋转与音轨这类细节在构造时一次算清，后面只读不猜。
#[derive(Debug, Clone, Copy)]
pub struct MediaInfo {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration: f64,
    pub has_audio: bool,
}

impl MediaInfo {
    /// why: ffmpeg解码时会按显示矩阵自动旋转，宽高必须取旋转后的值，否则原始帧会被按错误跨距解释。
    pub fn probe(ffprobe: &Path, path: &Path, fps: Option<f64>) -> Result<Self> {
        let args = vec![
            String::from("-v"),
            String::from("error"),
            String::from("-show_entries"),
            String::from(
                "stream=codec_type,width,height,r_frame_rate,duration:stream_side_data=rotation:format=duration",
            ),
            String::from("-of"),
            String::from("json"),
            path.display().to_string(),
        ];
        let out = exec::capture(ffprobe, &args)?;
        let raw = out.into_message("ffprobe")?;
        let report: Report = serde_json::from_str(&raw)
            .map_err(|err| Error::Probe(format!("无法解析 ffprobe 输出: {err}")))?;
        report.into_info(fps)
    }

    pub fn duration_or(self, fallback: f64) -> f64 {
        if self.duration > 0.0 {
            self.duration
        } else {
            fallback
        }
    }
}

fn parse_rate(text: &str) -> Option<f64> {
    let (num, den) = text.split_once('/')?;
    let num = num.parse::<f64>().ok()?;
    let den = den.parse::<f64>().ok()?;
    (den > 0.0 && num > 0.0).then_some(num / den)
}

#[derive(Debug, Deserialize)]
struct Report {
    #[serde(default)]
    streams: Vec<Stream>,
    #[serde(default)]
    format: Option<Format>,
}

impl Report {
    fn into_info(self, fps: Option<f64>) -> Result<MediaInfo> {
        let has_audio = self
            .streams
            .iter()
            .any(|stream| stream.codec_type.as_deref() == Some("audio"));
        let stream = self
            .streams
            .into_iter()
            .find(|stream| stream.codec_type.as_deref() == Some("video"))
            .ok_or_else(|| Error::Probe(String::from("文件不含视频流")))?;
        let (width, height) = stream.display_size()?;
        let detected_fps = stream
            .r_frame_rate
            .as_deref()
            .and_then(parse_rate)
            .ok_or_else(|| Error::Probe(String::from("无法读取帧率")))?;
        let duration = stream
            .duration
            .as_deref()
            .and_then(|text| text.parse::<f64>().ok())
            .or_else(|| {
                self.format
                    .as_ref()
                    .and_then(|format| format.duration.as_deref())
                    .and_then(|text| text.parse::<f64>().ok())
            })
            .ok_or_else(|| Error::Probe(String::from("无法读取时长")))?;
        Ok(MediaInfo {
            width,
            height,
            fps: fps
                .filter(|value| value.is_finite() && *value > 0.0)
                .unwrap_or(detected_fps),
            duration,
            has_audio,
        })
    }
}

#[derive(Debug, Deserialize)]
struct Stream {
    #[serde(default)]
    codec_type: Option<String>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    r_frame_rate: Option<String>,
    #[serde(default)]
    duration: Option<String>,
    #[serde(default)]
    side_data_list: Vec<SideData>,
}

impl Stream {
    // why: 90与270度像素与显示宽高互换，ffmpeg自动旋转后的帧按显示尺寸输出。
    fn display_size(&self) -> Result<(u32, u32)> {
        let width = self
            .width
            .filter(|w| *w > 0)
            .ok_or_else(|| Error::Probe(String::from("缺少宽度")))?;
        let height = self
            .height
            .filter(|h| *h > 0)
            .ok_or_else(|| Error::Probe(String::from("缺少高度")))?;
        let upright = self
            .side_data_list
            .iter()
            .filter_map(|side| side.rotation)
            .any(|degrees| degrees.rem_euclid(180) == 90);
        Ok(if upright {
            (height, width)
        } else {
            (width, height)
        })
    }
}

#[derive(Debug, Deserialize)]
struct SideData {
    #[serde(default)]
    rotation: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct Format {
    #[serde(default)]
    duration: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::{Report, SideData, Stream, parse_rate};

    fn stream(width: u32, height: u32, rotations: &[i64]) -> Stream {
        Stream {
            codec_type: Some(String::from("video")),
            width: Some(width),
            height: Some(height),
            r_frame_rate: None,
            duration: None,
            side_data_list: rotations
                .iter()
                .map(|degrees| SideData {
                    rotation: Some(*degrees),
                })
                .collect(),
        }
    }

    #[test]
    fn parses_integer_rate() {
        assert_eq!(parse_rate("60/1"), Some(60.0));
    }

    #[test]
    fn parses_ntsc_rate() {
        let rate = parse_rate("30000/1001").unwrap();
        assert!((rate - 29.97).abs() < 0.01);
    }

    #[test]
    fn rejects_malformed_rate() {
        assert_eq!(parse_rate("60"), None);
        assert_eq!(parse_rate("60/0"), None);
    }

    #[test]
    fn keeps_pixel_size_without_rotation() {
        assert_eq!(
            stream(1920, 1080, &[]).display_size().unwrap(),
            (1920, 1080)
        );
    }

    #[test]
    fn swaps_axes_for_quarter_turns() {
        assert_eq!(
            stream(1920, 1080, &[90]).display_size().unwrap(),
            (1080, 1920)
        );
        assert_eq!(
            stream(1920, 1080, &[-90]).display_size().unwrap(),
            (1080, 1920)
        );
        assert_eq!(
            stream(1920, 1080, &[270]).display_size().unwrap(),
            (1080, 1920)
        );
    }

    #[test]
    fn keeps_axes_for_half_turns() {
        assert_eq!(
            stream(1920, 1080, &[180]).display_size().unwrap(),
            (1920, 1080)
        );
        assert_eq!(
            stream(1920, 1080, &[-180]).display_size().unwrap(),
            (1920, 1080)
        );
    }

    #[test]
    fn reports_audio_presence() {
        let mut video = stream(640, 360, &[]);
        video.r_frame_rate = Some(String::from("24/1"));
        let report = Report {
            streams: vec![
                video,
                Stream {
                    codec_type: Some(String::from("audio")),
                    width: None,
                    height: None,
                    r_frame_rate: None,
                    duration: None,
                    side_data_list: Vec::new(),
                },
            ],
            format: Some(super::Format {
                duration: Some(String::from("2.0")),
            }),
        };
        let info = report.into_info(None).unwrap();
        assert!(info.has_audio);
        assert_eq!(info.width, 640);
    }

    #[test]
    fn falls_back_to_container_duration() {
        let mut video = stream(640, 360, &[]);
        video.r_frame_rate = Some(String::from("24/1"));
        let report = Report {
            streams: vec![video],
            format: Some(super::Format {
                duration: Some(String::from("3.5")),
            }),
        };
        assert!((report.into_info(None).unwrap().duration - 3.5).abs() < 1e-9);
    }
}
