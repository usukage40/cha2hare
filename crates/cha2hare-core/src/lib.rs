#![forbid(unsafe_code)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        reason = "测试中失败应立即 panic"
    )
)]

pub mod chat;
pub mod config;
pub mod error;
pub mod layout;
pub mod text;

pub use chat::ChatPack;
pub use config::{Config, Metrics};
pub use error::{Error, Result};
pub use layout::LayoutReport;
pub use layout::event::{Event, PlacedRun};

#[cfg(test)]
pub(crate) mod test_support;
