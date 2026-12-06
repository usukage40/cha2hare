/// why: 字段名与参考实现的`events.json`对齐，便于逐条比对。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum PlacedRun {
    Text {
        #[serde(rename = "v")]
        text: String,
        x: f32,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        bold: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        italics: bool,
    },
    /// why: 只带id不带图片数据，渲染层按id自行取图，core不持有图源。
    Emoji { id: String, x: f32 },
}

/// why: 记录具体丢失项而不只是计数，调用方才能指出哪些消息没进画面。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dropped {
    pub id: String,
    pub at_ms: i64,
    pub reason: DropReason,
}

/// why: 丢弃原因是可枚举的有限集合，用变体表达比字符串更便于调用方分支处理。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropReason {
    Empty,
    NoLane,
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

#[derive(Debug, Clone)]
pub struct LayoutReport {
    pub events: Vec<Event>,
    pub lanes: u32,
    pub dropped: Vec<Dropped>,
}
