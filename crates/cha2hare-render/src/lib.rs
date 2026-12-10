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
pub mod frame;
pub mod icon;
pub mod render;
pub mod text;

pub use error::{Error, Result};
pub use frame::{Format, Frame};
pub use icon::IconSet;
pub use render::{Placement, Renderer, blend, over, visible_at, x_at};
pub use text::{Face, Glyph, GlyphCache};

#[cfg(test)]
pub(crate) mod test_support;
