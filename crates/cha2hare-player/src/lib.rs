//! why: 播放器分成引擎与呈现两层，引擎在自己的线程解码，帧只在合成时换成GPUI能画的东西。
mod backend;
mod element;
mod player;

pub use backend::open_engine;
pub use element::{VideoView, video_view};
pub use player::VideoPlayer;
