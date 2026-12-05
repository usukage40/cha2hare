use std::fmt;

/// why: 四个工具在错误、安装表与查找结果里反复出现，用枚举代替散落的字符串常量。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tool {
    Ffmpeg,
    Ffprobe,
    YtDlp,
    Node,
}

impl Tool {
    pub const ALL: [Self; 4] = [Self::Ffmpeg, Self::Ffprobe, Self::YtDlp, Self::Node];

    pub fn name(self) -> &'static str {
        match self {
            Self::Ffmpeg => "ffmpeg",
            Self::Ffprobe => "ffprobe",
            Self::YtDlp => "yt-dlp",
            Self::Node => "node",
        }
    }

    pub fn binary(self) -> &'static str {
        match self {
            Self::Ffmpeg => "ffmpeg",
            Self::Ffprobe => "ffprobe",
            Self::YtDlp => "yt-dlp",
            Self::Node => "node",
        }
    }

    /// why: Windows的可执行文件带扩展名，查找与安装落盘都要按同一规则拼名。
    pub fn executable(self, windows: bool) -> String {
        match (self, windows) {
            (Self::Node, true) => String::from("node.exe"),
            (_, true) => format!("{}.exe", self.binary()),
            _ => String::from(self.binary()),
        }
    }

    /// why: ffmpeg与ffprobe用单横线，node与yt-dlp都只认双横线，`node -version`会直接被当成非法选项。
    pub fn args_version(self) -> &'static str {
        match self {
            Self::Ffmpeg | Self::Ffprobe => "-version",
            Self::YtDlp | Self::Node => "--version",
        }
    }
}

impl fmt::Display for Tool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::Tool;

    #[test]
    fn adds_exe_suffix_only_on_windows() {
        assert_eq!(Tool::Ffmpeg.executable(false), "ffmpeg");
        assert_eq!(Tool::Ffmpeg.executable(true), "ffmpeg.exe");
        assert_eq!(Tool::YtDlp.executable(true), "yt-dlp.exe");
        assert_eq!(Tool::Node.executable(true), "node.exe");
    }

    #[test]
    fn uses_the_version_flag_each_tool_accepts() {
        assert_eq!(Tool::Ffmpeg.args_version(), "-version");
        assert_eq!(Tool::Ffprobe.args_version(), "-version");
        assert_eq!(Tool::YtDlp.args_version(), "--version");
        assert_eq!(Tool::Node.args_version(), "--version");
    }

    #[test]
    fn lists_every_tool_once() {
        let mut names: Vec<&str> = Tool::ALL.iter().map(|tool| tool.name()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Tool::ALL.len());
    }
}
