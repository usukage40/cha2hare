/// why: 只保留轨道布局实际读取的几何量，比例换算与校验归调用方，布局只消费换算后的像素。
#[derive(Debug, Clone, Copy)]
pub struct Metrics {
    pub width: u32,
    pub lanes: u32,
    pub lane_height_px: f32,
    pub icon_px: f32,
    pub icon_pad_px: f32,
    pub speed_px_s: f32,
    pub top_px: f32,
    pub gap_px: f32,
}

impl Metrics {
    pub fn lane_top(&self, lane: u32) -> f32 {
        self.top_px + lane as f32 * self.lane_height_px
    }
}

#[cfg(test)]
mod tests {
    use super::Metrics;

    #[test]
    fn lane_top_accumulates_lane_height() {
        let m = Metrics {
            width: 1920,
            lanes: 6,
            lane_height_px: 68.0,
            icon_px: 44.0,
            icon_pad_px: 2.0,
            speed_px_s: 260.0,
            top_px: 8.0,
            gap_px: 80.0,
        };
        assert!((m.lane_top(0) - 8.0).abs() < f32::EPSILON);
        assert!((m.lane_top(3) - 212.0).abs() < f32::EPSILON);
    }
}
