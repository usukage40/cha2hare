use std::path::PathBuf;

pub const TOOLS_DIR_ENV: &str = "CHA2HARE_TOOLS_DIR";

/// why: 安装表要按系统与架构取不同产物，判别逻辑集中在这里，别处不再写 `cfg` 分支。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Os {
    MacOs,
    Linux,
    Windows,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Arch {
    X64,
    Arm64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Target {
    pub os: Os,
    pub arch: Arch,
}

impl Target {
    /// why: 受支持平台是安装表与自检共同的契约，写在一处才不会一边加平台一边漏测。
    pub const SUPPORTED: [Self; 5] = [
        Self {
            os: Os::MacOs,
            arch: Arch::Arm64,
        },
        Self {
            os: Os::MacOs,
            arch: Arch::X64,
        },
        Self {
            os: Os::Linux,
            arch: Arch::X64,
        },
        Self {
            os: Os::Linux,
            arch: Arch::Arm64,
        },
        Self {
            os: Os::Windows,
            arch: Arch::X64,
        },
    ];

    pub const fn host() -> Self {
        Self {
            os: Os::host(),
            arch: Arch::host(),
        }
    }

    pub fn parse(os: &str, arch: &str) -> Option<Self> {
        Some(Self {
            os: Os::parse(os)?,
            arch: Arch::parse(arch)?,
        })
    }

    /// why: 目录名要能直接读出手上这份二进制属于哪个平台，避免跨平台复制后静默跑错。
    pub fn slug(self) -> String {
        format!("{}-{}", self.os.slug(), self.arch.slug())
    }

    pub fn windows(self) -> bool {
        self.os == Os::Windows
    }

    /// why: 托管目录落在用户数据目录，测试与GUI设置需要能把它整体挪走，环境变量覆盖优先。
    pub fn tools_root(override_dir: Option<PathBuf>) -> Option<PathBuf> {
        if let Some(dir) = override_dir {
            return Some(dir);
        }
        if let Some(dir) = std::env::var_os(TOOLS_DIR_ENV) {
            return Some(PathBuf::from(dir));
        }
        dirs::data_local_dir().map(|base| base.join("cha2hare").join("tools"))
    }
}

impl Os {
    pub const fn host() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "macos" => Some(Self::MacOs),
            "linux" => Some(Self::Linux),
            "windows" => Some(Self::Windows),
            _ => None,
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::MacOs => "macos",
            Self::Linux => "linux",
            Self::Windows => "windows",
        }
    }
}

impl Arch {
    pub const fn host() -> Self {
        if cfg!(target_arch = "aarch64") {
            Self::Arm64
        } else {
            Self::X64
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "x64" => Some(Self::X64),
            "arm64" => Some(Self::Arm64),
            _ => None,
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::X64 => "x64",
            Self::Arm64 => "arm64",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Arch, Os, Target};

    #[test]
    fn round_trips_every_slug() {
        for os in [Os::MacOs, Os::Linux, Os::Windows] {
            for arch in [Arch::X64, Arch::Arm64] {
                let target = Target { os, arch };
                let slug = target.slug();
                let (left, right) = slug.split_once('-').unwrap();
                assert_eq!(Target::parse(left, right), Some(target));
            }
        }
    }

    #[test]
    fn rejects_unknown_platform() {
        assert_eq!(Target::parse("freebsd", "x64"), None);
        assert_eq!(Target::parse("linux", "riscv"), None);
    }
}
