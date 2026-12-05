#![forbid(unsafe_code)]

pub mod app;
pub mod error;

pub use app::run;
pub use error::{Error, Result};
