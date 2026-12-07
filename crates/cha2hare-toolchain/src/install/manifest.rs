use crate::error::{Error, Result};
use crate::target::{Arch, Os, Target};
use crate::tool::Tool;
use crate::version::Version;

/// why: 下载地址与校验值写在表里作为兜底，安装时才联网，避免把版本判断散到调用处。
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    pub tool: Tool,
    pub target: Target,
    pub version: &'static str,
    pub archive: Archive,
    pub url: &'static str,
    pub sha256: &'static str,
    pub license: License,
}

/// why: 上游解析出来的版本与校验值是运行时字符串，与内置表统一成同一个用途的结构再交给下载。
#[derive(Debug, Clone)]
pub struct Plan {
    pub tool: Tool,
    pub target: Target,
    pub version: String,
    pub archive: Archive,
    pub url: String,
    pub sha256: String,
    pub license: License,
}

impl Plan {
    pub fn version(&self) -> Option<Version> {
        Version::parse(&self.version)
    }

    pub fn file_name(&self) -> String {
        self.url.rsplit('/').next().unwrap_or(&self.url).to_owned()
    }
}

impl Entry {
    /// why: 内置表与上游解析结果要能走同一条下载路径，这里补上静态到拥有字符串的转换。
    pub fn plan(&self) -> Plan {
        Plan {
            tool: self.tool,
            target: self.target,
            version: String::from(self.version),
            archive: self.archive,
            url: String::from(self.url),
            sha256: String::from(self.sha256),
            license: self.license,
        }
    }
}

/// why: 各上游的打包方式不同，可执行文件可能是裸文件、gzip流，也可能埋在归档的深层目录里。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Archive {
    Raw,
    Gzip,
    TarGz { member: &'static str },
    TarXz { member: &'static str },
    Zip { member: &'static str },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum License {
    Gpl,
    /// why: yt-dlp与node不沿用ffmpeg的GPL分发义务，界面提示要分开说。
    PublicDomain,
    Mit,
}

impl License {
    pub fn label(self) -> &'static str {
        match self {
            Self::Gpl => "GPL",
            Self::PublicDomain => "Unlicense",
            Self::Mit => "MIT",
        }
    }

    /// why: GPL产物随程序分发会带来额外义务，UI必须显式提示，不能混在版本号里。
    pub fn needs_notice(self) -> bool {
        matches!(self, Self::Gpl)
    }
}

impl Entry {
    pub fn version(&self) -> Option<Version> {
        Version::parse(self.version)
    }

    pub fn file_name(&self) -> String {
        self.url.rsplit('/').next().unwrap_or(self.url).to_owned()
    }
}

/// why: 表是常量，查表失败要在安装前就报错，而不是下到一半才发现没有对应平台。
pub fn lookup(tool: Tool, target: Target) -> Result<&'static Entry> {
    ENTRIES
        .iter()
        .find(|entry| entry.tool == tool && entry.target == target)
        .ok_or_else(|| Error::Unsupported {
            tool: tool.to_string(),
            target: target.slug(),
        })
}

/// why: yt-dlp要优先用上游最新稳定版，解析不到时退回内置表；回退是否可接受由调用方按新鲜度决定。
pub fn resolve(tool: Tool, target: Target) -> Result<Resolution> {
    let fallback = lookup(tool, target)?.plan();
    if tool != Tool::YtDlp {
        return Ok(Resolution {
            plan: fallback,
            upstream: false,
        });
    }
    match crate::install::upstream::latest(target) {
        Ok(release) => Ok(Resolution {
            plan: Plan {
                version: release.version.to_string(),
                url: release.url,
                sha256: release.sha256,
                ..fallback
            },
            upstream: true,
        }),
        Err(_) => Ok(Resolution {
            plan: fallback,
            upstream: false,
        }),
    }
}

/// why: 回退到内置表会装回旧版，调用方必须知道这次是从上游取的还是退回钉死的版本。
#[derive(Debug, Clone)]
pub struct Resolution {
    pub plan: Plan,
    pub upstream: bool,
}

/// why: ffmpeg与ffprobe必须同版本同来源，分表维护会漂移，这里让它们一起取。
pub fn lookup_pair(target: Target) -> Result<(&'static Entry, &'static Entry)> {
    Ok((
        lookup(Tool::Ffmpeg, target)?,
        lookup(Tool::Ffprobe, target)?,
    ))
}

// why: 四个工具的版本与哈希在每次发布时同步更新，集中在这里方便替换成构建期注入。
const FFMPEG_BUILD: &str = "6.0";

const YTDLP_VERSION: &str = "2026.03.17";

// why: yt-dlp的macOS包是universal二进制，两种架构共用一条地址，避免两行哈希各自漂移。
const YTDLP_MACOS: &str =
    "https://github.com/yt-dlp/yt-dlp/releases/download/2026.03.17/yt-dlp_macos";

const YTDLP_MACOS_SHA: &str = "e80c47b3ce712acee51d5e3d4eace2d181b44d38f1942c3a32e3c7ff53cd9ed5";

const NODE_VERSION: &str = "22.14.0";

const MAC_ARM64: Target = Target {
    os: Os::MacOs,
    arch: Arch::Arm64,
};

const MAC_X64: Target = Target {
    os: Os::MacOs,
    arch: Arch::X64,
};

const LINUX_X64: Target = Target {
    os: Os::Linux,
    arch: Arch::X64,
};

const LINUX_ARM64: Target = Target {
    os: Os::Linux,
    arch: Arch::Arm64,
};

const WIN_X64: Target = Target {
    os: Os::Windows,
    arch: Arch::X64,
};

// why: 这里选的是自带libass的构建，字幕烧录依赖它；版本与哈希取自各上游的发布页。
static ENTRIES: [Entry; 20] = [
    Entry {
        tool: Tool::Ffmpeg,
        target: MAC_ARM64,
        version: FFMPEG_BUILD,
        archive: Archive::Gzip,
        url: "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.0/ffmpeg-darwin-arm64.gz",
        sha256: "6be74d6f449889c2e87a75873894f8520cad56c08ac76f2a628d85b0519daaca",
        license: License::Gpl,
    },
    Entry {
        tool: Tool::Ffprobe,
        target: MAC_ARM64,
        version: FFMPEG_BUILD,
        archive: Archive::Gzip,
        url: "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.0/ffprobe-darwin-arm64.gz",
        sha256: "a4db76bafdb8529312e138fb55aaf143cad21b6d672e2634c9dd07ae83c6a310",
        license: License::Gpl,
    },
    Entry {
        tool: Tool::Ffmpeg,
        target: MAC_X64,
        version: FFMPEG_BUILD,
        archive: Archive::Gzip,
        url: "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.0/ffmpeg-darwin-x64.gz",
        sha256: "a12354fce7eb62361473bbe10d53a1893695babd35869ec8e92e5dfea8d0440b",
        license: License::Gpl,
    },
    Entry {
        tool: Tool::Ffprobe,
        target: MAC_X64,
        version: FFMPEG_BUILD,
        archive: Archive::Gzip,
        url: "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.0/ffprobe-darwin-x64.gz",
        sha256: "b75d816c5658bd417a2a05e174957963e2f9f85be3eb731b2a04467545a665dc",
        license: License::Gpl,
    },
    Entry {
        tool: Tool::Ffmpeg,
        target: LINUX_X64,
        version: FFMPEG_BUILD,
        archive: Archive::Gzip,
        url: "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.0/ffmpeg-linux-x64.gz",
        sha256: "17c1ae10b52ac499180679fe6ba77e17642390c4eedb0f1e3b0ac045da55128f",
        license: License::Gpl,
    },
    Entry {
        tool: Tool::Ffprobe,
        target: LINUX_X64,
        version: FFMPEG_BUILD,
        archive: Archive::Gzip,
        url: "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.0/ffprobe-linux-x64.gz",
        sha256: "88ca6818d82a70e87de2bb6166026ad411528c72eda0e4e11ed25d185116ee17",
        license: License::Gpl,
    },
    Entry {
        tool: Tool::Ffmpeg,
        target: LINUX_ARM64,
        version: FFMPEG_BUILD,
        archive: Archive::Gzip,
        url: "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.0/ffmpeg-linux-arm64.gz",
        sha256: "2b708b2d15041d2a192c1db24c7a8a1d24f645a8242dce1c744ff2392b86ada1",
        license: License::Gpl,
    },
    Entry {
        tool: Tool::Ffprobe,
        target: LINUX_ARM64,
        version: FFMPEG_BUILD,
        archive: Archive::Gzip,
        url: "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.0/ffprobe-linux-arm64.gz",
        sha256: "dede9087c8ac8dfe48457f1aa33eab560a1c66c91a6a6a540c3bd6cfc5f9abc4",
        license: License::Gpl,
    },
    Entry {
        tool: Tool::Ffmpeg,
        target: WIN_X64,
        version: FFMPEG_BUILD,
        archive: Archive::Gzip,
        url: "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.0/ffmpeg-win32-x64.gz",
        sha256: "450d66226c79405c724e821f291cab0911e934bfa9fa2231adcab587f3e07b50",
        license: License::Gpl,
    },
    Entry {
        tool: Tool::Ffprobe,
        target: WIN_X64,
        version: FFMPEG_BUILD,
        archive: Archive::Gzip,
        url: "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.0/ffprobe-win32-x64.gz",
        sha256: "3f33adbad509f324e6f72449a5e8428fd655fb2b2eebf1d782c7ef23c44eed6a",
        license: License::Gpl,
    },
    Entry {
        tool: Tool::YtDlp,
        target: MAC_ARM64,
        version: YTDLP_VERSION,
        archive: Archive::Raw,
        url: YTDLP_MACOS,
        sha256: YTDLP_MACOS_SHA,
        license: License::PublicDomain,
    },
    Entry {
        tool: Tool::YtDlp,
        target: MAC_X64,
        version: YTDLP_VERSION,
        archive: Archive::Raw,
        url: YTDLP_MACOS,
        sha256: YTDLP_MACOS_SHA,
        license: License::PublicDomain,
    },
    Entry {
        tool: Tool::YtDlp,
        target: LINUX_X64,
        version: YTDLP_VERSION,
        archive: Archive::Raw,
        url: "https://github.com/yt-dlp/yt-dlp/releases/download/2026.03.17/yt-dlp_linux",
        sha256: "c2b0189f581fe4a2ddd41954f1bcb7d327db04b07ed0dea97e4f1b3e09b5dd8e",
        license: License::PublicDomain,
    },
    Entry {
        tool: Tool::YtDlp,
        target: LINUX_ARM64,
        version: YTDLP_VERSION,
        archive: Archive::Raw,
        url: "https://github.com/yt-dlp/yt-dlp/releases/download/2026.03.17/yt-dlp_linux_aarch64",
        sha256: "6bfa19736181da9e2e066f9c767da2f24fdcc5e148fa5034d1feb09132f89ad5",
        license: License::PublicDomain,
    },
    Entry {
        tool: Tool::YtDlp,
        target: WIN_X64,
        version: YTDLP_VERSION,
        archive: Archive::Raw,
        url: "https://github.com/yt-dlp/yt-dlp/releases/download/2026.03.17/yt-dlp.exe",
        sha256: "3db811b366b2da47337d2fcfdfe5bbd9a258dad3f350c54974f005df115a1545",
        license: License::PublicDomain,
    },
    Entry {
        tool: Tool::Node,
        target: MAC_ARM64,
        version: NODE_VERSION,
        archive: Archive::TarGz {
            member: "node-v22.14.0-darwin-arm64/bin/node",
        },
        url: "https://nodejs.org/dist/v22.14.0/node-v22.14.0-darwin-arm64.tar.gz",
        sha256: "e9404633bc02a5162c5c573b1e2490f5fb44648345d64a958b17e325729a5e42",
        license: License::Mit,
    },
    Entry {
        tool: Tool::Node,
        target: MAC_X64,
        version: NODE_VERSION,
        archive: Archive::TarGz {
            member: "node-v22.14.0-darwin-x64/bin/node",
        },
        url: "https://nodejs.org/dist/v22.14.0/node-v22.14.0-darwin-x64.tar.gz",
        sha256: "6698587713ab565a94a360e091df9f6d91c8fadda6d00f0cf6526e9b40bed250",
        license: License::Mit,
    },
    Entry {
        tool: Tool::Node,
        target: LINUX_X64,
        version: NODE_VERSION,
        archive: Archive::TarXz {
            member: "node-v22.14.0-linux-x64/bin/node",
        },
        url: "https://nodejs.org/dist/v22.14.0/node-v22.14.0-linux-x64.tar.xz",
        sha256: "69b09dba5c8dcb05c4e4273a4340db1005abeafe3927efda2bc5b249e80437ec",
        license: License::Mit,
    },
    Entry {
        tool: Tool::Node,
        target: LINUX_ARM64,
        version: NODE_VERSION,
        archive: Archive::TarXz {
            member: "node-v22.14.0-linux-arm64/bin/node",
        },
        url: "https://nodejs.org/dist/v22.14.0/node-v22.14.0-linux-arm64.tar.xz",
        sha256: "08bfbf538bad0e8cbb0269f0173cca28d705874a67a22f60b57d99dc99e30050",
        license: License::Mit,
    },
    Entry {
        tool: Tool::Node,
        target: WIN_X64,
        version: NODE_VERSION,
        archive: Archive::Zip {
            member: "node-v22.14.0-win-x64/node.exe",
        },
        url: "https://nodejs.org/dist/v22.14.0/node-v22.14.0-win-x64.zip",
        sha256: "55b639295920b219bb2acbcfa00f90393a2789095b7323f79475c9f34795f217",
        license: License::Mit,
    },
];

#[cfg(test)]
mod tests {
    use super::{Archive, License, lookup, lookup_pair};
    use crate::target::{Arch, Os, Target};
    use crate::tool::Tool;

    const TARGETS: [Target; 5] = [
        Target {
            os: Os::MacOs,
            arch: Arch::Arm64,
        },
        Target {
            os: Os::MacOs,
            arch: Arch::X64,
        },
        Target {
            os: Os::Linux,
            arch: Arch::X64,
        },
        Target {
            os: Os::Linux,
            arch: Arch::Arm64,
        },
        Target {
            os: Os::Windows,
            arch: Arch::X64,
        },
    ];

    #[test]
    fn ffmpeg_covers_every_supported_platform() {
        for target in TARGETS {
            let (ffmpeg, ffprobe) = lookup_pair(target).unwrap();
            assert_eq!(ffmpeg.version, ffprobe.version);
            assert_eq!(ffmpeg.archive, ffprobe.archive);
        }
    }

    #[test]
    fn covers_every_tool_on_every_supported_platform() {
        for target in TARGETS {
            for tool in [Tool::Ffmpeg, Tool::Ffprobe, Tool::YtDlp, Tool::Node] {
                let entry = lookup(tool, target)
                    .unwrap_or_else(|_| panic!("{tool} 缺少 {} 的安装包", target.slug()));
                assert!(!entry.url.is_empty(), "{tool} {}", target.slug());
                assert_eq!(entry.sha256.len(), 64, "{tool} {}", entry.url);
                assert!(entry.url.starts_with("https://"), "{}", entry.url);
                assert!(entry.version().is_some(), "{tool} {}", entry.version);
            }
        }
    }

    #[test]
    fn shares_one_universal_binary_across_macos_arches() {
        let (arm, intel) = (
            lookup(Tool::YtDlp, TARGETS[0]).unwrap(),
            lookup(Tool::YtDlp, TARGETS[1]).unwrap(),
        );
        assert_eq!(arm.url, intel.url);
        assert_eq!(arm.sha256, intel.sha256);
    }

    #[test]
    fn names_the_windows_executable_with_exe_suffix() {
        for tool in [Tool::Ffmpeg, Tool::Ffprobe, Tool::YtDlp, Tool::Node] {
            let entry = lookup(tool, TARGETS[4]).unwrap();
            assert!(tool.executable(true).ends_with(".exe"), "{tool}");
            assert_eq!(entry.target.slug(), "windows-x64");
        }
    }

    #[test]
    fn rejects_platforms_outside_the_table() {
        let odd = Target {
            os: Os::Windows,
            arch: Arch::Arm64,
        };
        assert!(lookup(Tool::Ffmpeg, odd).is_err());
    }

    #[test]
    fn marks_gpl_builds_for_notice() {
        assert!(License::Gpl.needs_notice());
        assert!(!License::Mit.needs_notice());
        assert_eq!(License::Gpl.label(), "GPL");
    }

    fn member_of(entry: &super::Entry) -> &'static str {
        match entry.archive {
            Archive::TarGz { member } | Archive::TarXz { member } | Archive::Zip { member } => {
                member
            }
            Archive::Raw | Archive::Gzip => "",
        }
    }

    #[test]
    fn names_node_members_after_their_platform() {
        for (target, expected) in [
            (TARGETS[0], "node-v22.14.0-darwin-arm64/bin/node"),
            (TARGETS[1], "node-v22.14.0-darwin-x64/bin/node"),
            (TARGETS[2], "node-v22.14.0-linux-x64/bin/node"),
            (TARGETS[3], "node-v22.14.0-linux-arm64/bin/node"),
            (TARGETS[4], "node-v22.14.0-win-x64/node.exe"),
        ] {
            let entry = lookup(Tool::Node, target).unwrap();
            assert_eq!(member_of(entry), expected, "{}", target.slug());
        }
    }

    #[test]
    fn unpacks_single_file_archives_without_member() {
        for target in TARGETS {
            assert_eq!(member_of(lookup(Tool::YtDlp, target).unwrap()), "");
        }
        assert_eq!(member_of(lookup(Tool::Ffmpeg, TARGETS[4]).unwrap()), "");
    }
}
