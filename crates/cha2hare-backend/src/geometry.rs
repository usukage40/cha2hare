//! why: core只接收换算后的像素几何，比例到像素这一步属于后端，帧尺寸与帧率也一并留在这里。
use crate::config::Config;
use crate::error::{Error, Result};
use cha2hare_core::Metrics;

/// why: core的Metrics既没有画面高度与帧率，也没有字号与描边，这几样由两侧组一并补齐。
#[derive(Debug, Clone, Copy)]
pub struct Geometry {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub lanes: u32,
    pub font_px: f32,
    pub stroke_px: f32,
    pub metrics: Metrics,
}

impl Geometry {
    /// why: 校验一次做完，比例非法与尺寸非法都在开跑前报出，不让ffmpeg先崩一句英文。
    pub fn resolve(config: &Config, width: u32, height: u32, fps: f64) -> Result<Self> {
        validate_fps(fps)?;
        Ok(Self {
            fps,
            ..Self::preview(config, width, height)?
        })
    }

    /// why: 预览不编码，帧率无从谈起，尺寸与比例之外的字段按同一套换算给出。
    pub fn preview(config: &Config, width: u32, height: u32) -> Result<Self> {
        let metrics = config.metrics(width, height)?;
        Ok(Self {
            width,
            height,
            fps: 0.0,
            lanes: metrics.lanes,
            font_px: (config.font_size_ratio * f64::from(height)) as f32,
            stroke_px: config.stroke_px(height),
            metrics,
        })
    }

    /// why: 编码器按yuv420p出片，奇数尺寸会带色度错位，必须在写第一帧前拦下。
    pub fn ensure_even(&self) -> Result<()> {
        if self.width.is_multiple_of(2) && self.height.is_multiple_of(2) {
            return Ok(());
        }
        Err(Error::Usage(format!(
            "输出尺寸 {}x{} 不是偶数，yuv420p 无法编码，请改用其他像素格式",
            self.width, self.height
        )))
    }

    pub fn frame_seconds(&self) -> f64 {
        1.0 / self.fps
    }

    pub fn total_frames(&self, start: f64, end: f64) -> usize {
        ((end - start) * self.fps).round().max(0.0) as usize
    }
}

fn validate_fps(fps: f64) -> Result<()> {
    if fps.is_finite() && fps > 0.0 {
        return Ok(());
    }
    Err(Error::Usage(format!("帧率 {fps} 无效")))
}

#[cfg(test)]
mod tests {
    use super::Geometry;
    use crate::config::Config;

    fn geometry(width: u32, height: u32, fps: f64) -> Geometry {
        Geometry::resolve(&Config::default(), width, height, fps).unwrap()
    }

    #[test]
    fn resolves_1080p_reference_pixels() {
        let g = geometry(1920, 1080, 60.0);
        assert!((g.metrics.lane_height_px - 68.0).abs() < 0.01);
        assert!((g.metrics.icon_px - 44.0).abs() < 0.01);
        assert!((g.metrics.speed_px_s - 260.0).abs() < 0.01);
        assert!((g.font_px - 48.0).abs() < 0.01);
        assert!((g.stroke_px - 4.0).abs() < 0.01);
        assert_eq!(g.lanes, 10);
    }

    #[test]
    fn keeps_frame_size_for_the_synthesizer() {
        let g = geometry(640, 360, 24.0);
        assert_eq!(g.width, 640);
        assert_eq!(g.height, 360);
        assert!((g.fps - 24.0).abs() < f64::EPSILON);
    }

    #[test]
    fn preview_geometry_matches_the_export_metrics_without_a_frame_rate() {
        let preview = Geometry::preview(&Config::default(), 1280, 720).unwrap();
        let export = geometry(1280, 720, 60.0);
        assert_eq!(preview.fps, 0.0);
        assert_eq!(preview.width, export.width);
        assert_eq!(preview.lanes, export.lanes);
        assert!((preview.font_px - export.font_px).abs() < f32::EPSILON);
        assert!((preview.metrics.speed_px_s - export.metrics.speed_px_s).abs() < f32::EPSILON);
    }

    #[test]
    fn rejects_invalid_fps() {
        for fps in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let err = Geometry::resolve(&Config::default(), 640, 360, fps).unwrap_err();
            assert!(format!("{err}").contains("帧率"), "fps={fps}");
        }
    }

    #[test]
    fn counts_frames_from_the_segment_length() {
        let g = geometry(640, 360, 24.0);
        assert_eq!(g.total_frames(0.0, 2.0), 48);
        assert_eq!(g.total_frames(0.5, 1.0), 12);
        assert_eq!(g.total_frames(1.0, 1.0), 0);
    }

    #[test]
    fn rejects_odd_output_size() {
        let g = geometry(641, 361, 24.0);
        assert!(format!("{}", g.ensure_even().unwrap_err()).contains("偶数"));
        assert!(geometry(640, 360, 24.0).ensure_even().is_ok());
    }
}
