/// why: 字段名与参考实现的 `events.json` 对齐，便于逐条比对。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum PlacedRun {
    Text {
        #[serde(rename = "v")]
        text: String,
        x: f32,
    },
    Icon {
        #[serde(rename = "v")]
        file: String,
        x: f32,
    },
}

#[derive(Debug, Clone)]
pub struct Event {
    pub index: usize,
    pub start: f64,
    pub end: f64,
    pub lane: u32,
    pub y: f32,
    pub width: f32,
    pub runs: Vec<PlacedRun>,
}

impl Event {
    pub fn visible_at(&self, t: f64) -> bool {
        self.start <= t && t < self.end
    }

    pub fn x_at(&self, t: f64, video_width: u32, speed_px_s: f32) -> f32 {
        let travelled = f64::from(speed_px_s) * (t - self.start);
        f64::from(video_width) as f32 - travelled as f32
    }
}

#[derive(Debug, Clone)]
pub struct LayoutReport {
    pub events: Vec<Event>,
    pub lanes: u32,
    pub dropped: usize,
}
