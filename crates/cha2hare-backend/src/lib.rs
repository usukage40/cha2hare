#![forbid(unsafe_code)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        reason = "测试中失败应立即 panic"
    )
)]

pub mod cache;
pub mod config;
pub mod control;
pub mod error;
pub mod fetch;
pub mod geometry;
pub mod job;
pub mod prepare;
pub mod progress;
pub mod source;
pub mod subtitle;
pub mod tools;

pub use cache::{Cache, Fetcher, Http};
pub use config::Config;
pub use control::Control;
pub use error::{Error, Result};
pub use fetch::{Harvest, Pending, Request};
pub use geometry::Geometry;
pub use job::Job;
pub use job::{Input, Outcome, Task};
pub use prepare::Prepared;
pub use progress::Progress;
pub use tools::{Mark, Tool, ToolReport};
