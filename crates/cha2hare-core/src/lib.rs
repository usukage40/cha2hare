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
pub mod error;
pub mod layout;
pub mod metrics;
pub mod text;

pub use chat::ChatPack;
pub use chat::run::Run;
pub use error::{Error, Result};
pub use layout::LayoutReport;
pub use layout::event::{DropReason, Dropped, Event, PlacedRun};
pub use metrics::Metrics;

#[cfg(test)]
pub(crate) mod test_support;
