#![forbid(unsafe_code)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        reason = "测试中失败应立即 panic"
    )
)]

pub mod error;
pub mod pipeline;
pub mod render;
pub mod subtitle;

pub use error::{Error, Result};
pub use pipeline::{Job, Outcome};
pub use render::Renderer;

#[cfg(test)]
pub(crate) mod test_support;
