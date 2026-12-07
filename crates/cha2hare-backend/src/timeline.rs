//! why: 不提供原视频时要用用户声明的时长、分辨率与帧率替代探测结果，渲染循环因此不必分两套。
use crate::error::{Error, Result};
use cha2hare_toolchain::MediaInfo;

/// why: 无视频渲染的几何来源，与MediaInfo同形，任务编排只认这一种输入。
#[derive(Debug, Clone, Copy)]
pub struct Timeline {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration: f64,
}

impl Timeline {
    /// why: 宽高与帧率没有合理默认值，缺一个就说明参数不全，时报错比猜一个更省事。
    pub fn new(
        width: Option<u32>,
        height: Option<u32>,
        fps: Option<f64>,
        duration: f64,
    ) -> Result<Self> {
        let width = width.ok_or_else(|| Error::Usage(String::from("没有视频时必须给出 --size")))?;
        let height =
            height.ok_or_else(|| Error::Usage(String::from("没有视频时必须给出 --size")))?;
        if width == 0 || height == 0 {
            return Err(Error::Usage(format!("尺寸 {width}x{height} 无效")));
        }
        if !duration.is_finite() || duration <= 0.0 {
            return Err(Error::Usage(format!(
                "没有视频时必须给出正数时长，收到 {duration}"
            )));
        }
        let fps = fps.unwrap_or(30.0);
        if !fps.is_finite() || fps <= 0.0 {
            return Err(Error::Usage(format!("帧率 {fps} 无效")));
        }
        Ok(Self {
            width,
            height,
            fps,
            duration,
        })
    }

    /// why: 下游只按MediaInfo取尺寸与时长，转成同形结构后无需第二套分支。
    pub fn info(&self) -> MediaInfo {
        MediaInfo {
            width: self.width,
            height: self.height,
            fps: self.fps,
            duration: self.duration,
            has_audio: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Timeline;

    #[test]
    fn fills_the_default_frame_rate() {
        let timeline = Timeline::new(Some(1920), Some(1080), None, 60.0).unwrap();
        assert_eq!(timeline.width, 1920);
        assert!((timeline.fps - 30.0).abs() < f64::EPSILON);
        assert_eq!(timeline.info().duration, 60.0);
        assert!(!timeline.info().has_audio);
    }

    #[test]
    fn requires_a_size_and_a_positive_duration() {
        assert!(Timeline::new(None, Some(1080), None, 60.0).is_err());
        assert!(Timeline::new(Some(1920), None, None, 60.0).is_err());
        assert!(Timeline::new(Some(1920), Some(1080), None, 0.0).is_err());
        assert!(Timeline::new(Some(1920), Some(1080), None, f64::NAN).is_err());
        assert!(Timeline::new(Some(0), Some(1080), None, 60.0).is_err());
    }

    #[test]
    fn rejects_an_invalid_frame_rate() {
        for fps in [0.0, -1.0, f64::INFINITY] {
            assert!(Timeline::new(Some(1920), Some(1080), Some(fps), 60.0).is_err());
        }
    }
}
