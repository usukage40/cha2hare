use crate::error::{Error, Result};

/// why: 比例取自参考实现在1080p下的绝对像素，1080p时必须还原成48/68/260/8/80/44/4/2。
pub const FONT_SIZE_RATIO: f64 = 48.0 / 1080.0;
pub const LANE_HEIGHT_RATIO: f64 = 68.0 / 48.0;
pub const SPEED_RATIO: f64 = 260.0 / 1080.0;
pub const TOP_RATIO: f64 = 8.0 / 1080.0;
pub const GAP_RATIO: f64 = 80.0 / 1080.0;
pub const AREA_RATIO: f64 = 0.44;
pub const ICON_RATIO: f64 = 44.0 / 48.0;
pub const STROKE_RATIO: f64 = 4.0 / 48.0;
pub const ICON_PAD_RATIO: f64 = 2.0 / 1080.0;

#[derive(Debug, Clone)]
pub struct Config {
    pub font_size_ratio: f64,
    pub lane_height_ratio: f64,
    pub speed_ratio: f64,
    pub top_ratio: f64,
    pub gap_ratio: f64,
    pub area_ratio: f64,
    pub icon_ratio: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            font_size_ratio: FONT_SIZE_RATIO,
            lane_height_ratio: LANE_HEIGHT_RATIO,
            speed_ratio: SPEED_RATIO,
            top_ratio: TOP_RATIO,
            gap_ratio: GAP_RATIO,
            area_ratio: AREA_RATIO,
            icon_ratio: ICON_RATIO,
        }
    }
}

impl Config {
    pub fn metrics(&self, width: u32, height: u32, fps: f64) -> Result<Metrics> {
        if width == 0 || height == 0 {
            return Err(Error::Config(format!("视频尺寸 {width}x{height} 无效")));
        }
        unit_ratio("字号比例", self.font_size_ratio)?;
        positive("行高倍数", self.lane_height_ratio)?;
        positive("速度倍数", self.speed_ratio)?;
        unit_ratio("弹幕区域比例", self.area_ratio)?;
        non_negative("顶部间距比例", self.top_ratio)?;
        non_negative("同轨间距比例", self.gap_ratio)?;
        non_negative("表情边长倍数", self.icon_ratio)?;
        if !fps.is_finite() || fps <= 0.0 {
            return Err(Error::Config(format!("帧率 {fps} 无效")));
        }

        let px = height as f64;
        let font_px = self.font_size_ratio * px;
        let lane_height_px = self.lane_height_ratio * font_px;
        let top_px = self.top_ratio * px;
        let band_px = self.area_ratio * px - top_px;
        let lanes = (band_px / lane_height_px).floor();
        if lanes < 1.0 {
            return Err(Error::Config(format!(
                "弹幕区域 {band_px:.1}px 放不下一行 {lane_height_px:.1}px"
            )));
        }
        if lanes > f64::from(height) {
            return Err(Error::Config(format!(
                "行高 {lane_height_px:.3}px 小于 1px，{lanes} 条轨道会超过画面高度 {height}"
            )));
        }

        Ok(Metrics {
            width,
            height,
            fps,
            font_px: font_px as f32,
            lane_height_px: lane_height_px as f32,
            icon_px: (self.icon_ratio * font_px) as f32,
            icon_pad_px: (ICON_PAD_RATIO * px) as f32,
            stroke_px: (STROKE_RATIO * font_px) as f32,
            speed_px_s: (self.speed_ratio * px) as f32,
            top_px: top_px as f32,
            gap_px: (self.gap_ratio * px) as f32,
            lanes: lanes as u32,
        })
    }
}

// why: NaN与无穷比较恒为假，只写大小判断会放它们通过并一路污染到布局结果。
fn positive(name: &str, value: f64) -> Result<()> {
    if !value.is_finite() || value <= 0.0 {
        return Err(Error::Config(format!("{name} {value} 必须是有限正数")));
    }
    Ok(())
}

fn non_negative(name: &str, value: f64) -> Result<()> {
    if !value.is_finite() || value < 0.0 {
        return Err(Error::Config(format!("{name} {value} 必须是有限非负数")));
    }
    Ok(())
}

fn unit_ratio(name: &str, value: f64) -> Result<()> {
    if !value.is_finite() || value <= 0.0 || value > 1.0 {
        return Err(Error::Config(format!("{name} {value} 不在 (0, 1] 内")));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy)]
pub struct Metrics {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub font_px: f32,
    pub lane_height_px: f32,
    pub icon_px: f32,
    pub icon_pad_px: f32,
    pub stroke_px: f32,
    pub speed_px_s: f32,
    pub top_px: f32,
    pub gap_px: f32,
    pub lanes: u32,
}

impl Metrics {
    pub fn lane_top(&self, lane: u32) -> f32 {
        self.top_px + lane as f32 * self.lane_height_px
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, Metrics};

    fn config() -> Config {
        Config::default()
    }

    #[test]
    fn resolves_1080p_geometry_to_reference_pixels() {
        let m = config().metrics(1920, 1080, 60.0).unwrap();
        assert!((m.font_px - 48.0).abs() < 0.01);
        assert!((m.lane_height_px - 68.0).abs() < 0.01);
        assert_eq!(m.lanes, 6);
        assert!((m.top_px - 8.0).abs() < 0.01);
        assert!((m.gap_px - 80.0).abs() < 0.01);
        assert!((m.icon_px - 44.0).abs() < 0.01);
        assert!((m.icon_pad_px - 2.0).abs() < 0.01);
        assert!((m.stroke_px - 4.0).abs() < 0.01);
        assert!((m.speed_px_s - 260.0).abs() < 0.01);
    }

    #[test]
    fn scales_with_video_height() {
        let m = config().metrics(1280, 720, 30.0).unwrap();
        assert!((m.font_px - 720.0 * (48.0 / 1080.0)).abs() < 0.01);
        assert!(m.lanes > 0);
    }

    #[test]
    fn lane_top_accumulates_lane_height() {
        let m = Metrics {
            width: 1920,
            height: 1080,
            fps: 60.0,
            font_px: 48.0,
            lane_height_px: 68.0,
            icon_px: 44.0,
            icon_pad_px: 2.0,
            stroke_px: 4.0,
            speed_px_s: 260.0,
            top_px: 8.0,
            gap_px: 80.0,
            lanes: 6,
        };
        assert!((m.lane_top(0) - 8.0).abs() < f32::EPSILON);
        assert!((m.lane_top(3) - 212.0).abs() < f32::EPSILON);
    }

    #[test]
    fn rejects_non_finite_ratios() {
        for apply in [
            (|c: &mut Config| c.speed_ratio = f64::NAN) as fn(&mut Config),
            |c: &mut Config| c.speed_ratio = f64::INFINITY,
            |c: &mut Config| c.gap_ratio = f64::NAN,
            |c: &mut Config| c.top_ratio = f64::NAN,
            |c: &mut Config| c.lane_height_ratio = f64::NAN,
            |c: &mut Config| c.icon_ratio = f64::NAN,
            |c: &mut Config| c.font_size_ratio = f64::NAN,
            |c: &mut Config| c.area_ratio = f64::NAN,
        ] {
            let mut config = config();
            apply(&mut config);
            assert!(
                config.metrics(1920, 1080, 60.0).is_err(),
                "非有限比例应当被拒绝"
            );
        }
    }

    #[test]
    fn rejects_lane_count_beyond_video_height() {
        let mut config = config();
        config.lane_height_ratio = 1.0e-9;
        let err = config.metrics(1920, 1080, 60.0).unwrap_err();
        assert!(format!("{err}").contains("轨道"));
    }
}
