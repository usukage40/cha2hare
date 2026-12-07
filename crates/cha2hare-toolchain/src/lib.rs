#![forbid(unsafe_code)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        reason = "测试中失败应立即 panic"
    )
)]

pub mod capability;
pub mod error;
pub mod exec;
pub mod ffmpeg;
pub mod ffprobe;
pub mod inventory;
pub mod locate;
pub mod target;
pub mod tool;
pub mod toolchain;
pub mod version;
pub mod ytdlp;

#[cfg(feature = "install")]
pub mod install;

pub use capability::{Capability, Requirement};
pub use error::{Error, Result, SignIn};
pub use ffmpeg::encode::{Alpha, EncodeOptions};
pub use ffmpeg::{DecodeRequest, FramesIn, FramesOut};
pub use ffprobe::MediaInfo;
pub use inventory::Status;
pub use locate::{Locator, Origin};
pub use target::Target;
pub use tool::Tool;
pub use toolchain::{InstallPolicy, Spec, ToolPath, Toolchain};
pub use version::Version;
pub use ytdlp::{ChatLog, ChatRun, Download, Options, Video};
