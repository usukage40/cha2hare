//! why: 播放器分成引擎与呈现两层，引擎在自己的线程解码，帧只在合成时换成GPUI能画的东西。
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        reason = "测试中失败应立即 panic"
    )
)]
mod backend;
mod danmaku;
mod element;
mod player;

pub use backend::open_engine;
pub use element::{VideoView, video_view};
pub use player::VideoPlayer;
