//! why: 安装要下载上百MB并解包，编排留在backend，GUI只消费阶段事件并重查红绿灯。
use crate::error::{Error, Result};
use cha2hare_toolchain::install::{self as toolchain_install, Installed, Progress};
use cha2hare_toolchain::{Spec, Tool};

/// why: 阶段名与顺序由工具链决定，界面只照抄，不在GUI里另排一套进度文案。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallPhase {
    Preparing,
    Downloading,
    Verifying,
    Extracting,
    Activating,
    Installed,
    Current,
    Failed,
}

impl InstallPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Preparing => "准备安装",
            Self::Downloading => "下载",
            Self::Verifying => "校验",
            Self::Extracting => "解包",
            Self::Activating => "激活",
            Self::Installed => "已安装",
            Self::Current => "已是最新",
            Self::Failed => "安装失败",
        }
    }

    pub fn running(self) -> bool {
        !matches!(self, Self::Installed | Self::Current | Self::Failed)
    }
}

/// why: 下载进度与失败原因都要能落在一行里重绘，事件结构由后端统一给出。
#[derive(Debug, Clone)]
pub struct InstallEvent {
    pub tool: Tool,
    pub phase: InstallPhase,
    pub fraction: Option<f64>,
    pub detail: Option<String>,
}

impl InstallEvent {
    pub fn preparing(tool: Tool) -> Self {
        Self {
            tool,
            phase: InstallPhase::Preparing,
            fraction: None,
            detail: None,
        }
    }

    pub fn describe(&self) -> String {
        match (self.phase, self.fraction) {
            (InstallPhase::Downloading, Some(value)) => {
                format!("下载 {} {:.0}%", self.tool, value * 100.0)
            }
            (phase, _) => match self.detail.as_deref() {
                Some(detail) => format!("{} {} {detail}", phase.label(), self.tool),
                None => format!("{} {}", phase.label(), self.tool),
            },
        }
    }

    fn from_progress(tool: Tool, progress: Progress) -> Self {
        let phase = match progress {
            Progress::Resolving => InstallPhase::Preparing,
            Progress::Downloading { .. } => InstallPhase::Downloading,
            Progress::Verifying => InstallPhase::Verifying,
            Progress::Extracting => InstallPhase::Extracting,
            Progress::Activating => InstallPhase::Activating,
        };
        Self {
            tool,
            phase,
            fraction: progress.fraction(),
            detail: None,
        }
    }

    fn finished(tool: Tool, detail: String) -> Self {
        Self {
            tool,
            phase: InstallPhase::Installed,
            fraction: None,
            detail: Some(detail),
        }
    }

    fn current(tool: Tool) -> Self {
        Self {
            tool,
            phase: InstallPhase::Current,
            fraction: None,
            detail: None,
        }
    }

    fn failed(tool: Tool, detail: String) -> Self {
        Self {
            tool,
            phase: InstallPhase::Failed,
            fraction: None,
            detail: Some(detail),
        }
    }
}

/// why: 单个工具装失败只记一次失败事件，不中断其余工具，收尾后由调用方重新检查定夺。
pub fn install(tools: &[Tool], report: &mut impl FnMut(InstallEvent)) -> Result<()> {
    let Spec { root, .. } = Spec::default();
    let root = toolchain_install::layout::root_or_default(root).map_err(Error::Tool)?;
    let mut run = |tool: Tool, progress: &mut dyn FnMut(Progress)| {
        toolchain_install::install_tool(&root, tool, progress)
            .map(Some)
            .map_err(Error::Tool)
    };
    run_batch(tools, &mut run, report);
    Ok(())
}

/// why: 更新由设置界面显式发起，只把托管的工具抬到解析出的最新版，已是最新的照原样留着。
pub fn update(report: &mut impl FnMut(InstallEvent)) -> Result<()> {
    let spec = Spec::default();
    let requirement = super::requirement();
    let mut run = |tool: Tool, progress: &mut dyn FnMut(Progress)| {
        toolchain_install::refresh_tool(&spec, &requirement, tool, progress).map_err(Error::Tool)
    };
    run_batch(&Tool::ALL, &mut run, report);
    Ok(())
}

// why: 退回内置表说明装的是钉死的旧版，名字里带有标记才不会让人以为已经是最新版。
fn summary(installed: &Installed) -> String {
    let source = if installed.upstream {
        ""
    } else {
        "（离线清单，可能不是最新）"
    };
    format!("{}（{}）{source}", installed.version, installed.license)
}

type InstallOne<'a> = dyn FnMut(Tool, &mut dyn FnMut(Progress)) -> Result<Option<Installed>> + 'a;

fn run_batch(
    tools: &[Tool],
    install_one: &mut InstallOne<'_>,
    report: &mut impl FnMut(InstallEvent),
) {
    for tool in tools {
        report(InstallEvent::preparing(*tool));
        let result = install_one(*tool, &mut |progress| {
            report(InstallEvent::from_progress(*tool, progress));
        });
        match result {
            Ok(Some(installed)) => report(InstallEvent::finished(*tool, summary(&installed))),
            Ok(None) => report(InstallEvent::current(*tool)),
            Err(err) => report(InstallEvent::failed(*tool, err.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{InstallEvent, InstallPhase, run_batch};
    use crate::error::Error;
    use cha2hare_toolchain::install::Installed;
    use cha2hare_toolchain::{Tool, Version};

    #[test]
    fn describes_each_phase_in_one_line() {
        let preparing = InstallEvent::preparing(Tool::Ffmpeg);
        assert_eq!(preparing.describe(), "准备安装 ffmpeg");
        assert!(preparing.phase.running());

        let downloading = InstallEvent {
            fraction: Some(0.42),
            ..InstallEvent::from_progress(
                Tool::Ffmpeg,
                cha2hare_toolchain::install::Progress::Downloading {
                    received: 42,
                    total: Some(100),
                },
            )
        };
        assert_eq!(downloading.describe(), "下载 ffmpeg 42%");

        let done = InstallEvent::finished(Tool::Node, String::from("22.14.0（MIT）"));
        assert_eq!(done.describe(), "已安装 node 22.14.0（MIT）");
        assert!(!done.phase.running());

        let current = InstallEvent::current(Tool::YtDlp);
        assert_eq!(current.describe(), "已是最新 yt-dlp");
        assert!(!current.phase.running());

        let failed = InstallEvent::failed(Tool::YtDlp, String::from("网络中断"));
        assert_eq!(failed.describe(), "安装失败 yt-dlp 网络中断");
    }

    fn installed(tool: Tool, version: &str) -> Installed {
        Installed {
            tool,
            version: String::from(version),
            path: std::path::PathBuf::from("/tmp/cha2hare-fake"),
            license: "MIT",
            upstream: true,
        }
    }

    #[test]
    fn keeps_going_after_one_tool_fails() {
        let mut seen: Vec<InstallEvent> = Vec::new();
        let mut install_one =
            |tool: Tool, progress: &mut dyn FnMut(cha2hare_toolchain::install::Progress)| {
                progress(cha2hare_toolchain::install::Progress::Downloading {
                    received: 50,
                    total: Some(100),
                });
                if tool == Tool::Ffprobe {
                    return Err(Error::Tool(cha2hare_toolchain::Error::not_found("ffprobe")));
                }
                Ok(Some(installed(tool, "6.0")))
            };
        run_batch(
            &[Tool::Ffmpeg, Tool::Ffprobe, Tool::Node],
            &mut install_one,
            &mut |event| seen.push(event),
        );
        let phases: Vec<InstallPhase> = seen.iter().map(|event| event.phase).collect();
        assert_eq!(
            phases,
            [
                InstallPhase::Preparing,
                InstallPhase::Downloading,
                InstallPhase::Installed,
                InstallPhase::Preparing,
                InstallPhase::Downloading,
                InstallPhase::Failed,
                InstallPhase::Preparing,
                InstallPhase::Downloading,
                InstallPhase::Installed,
            ]
        );
        assert_eq!(seen[2].describe(), "已安装 ffmpeg 6.0（MIT）");
        assert!(seen[5].describe().contains("ffprobe"));
        assert!(seen[8].describe().starts_with("已安装 node"));
    }

    // why: 更新里已是新版的工具不该再下一次，界面靠`Current`把灯直接转绿。
    #[test]
    fn reports_a_tool_that_is_already_current() {
        let mut seen: Vec<InstallEvent> = Vec::new();
        let mut keep =
            |_tool: Tool, _progress: &mut dyn FnMut(cha2hare_toolchain::install::Progress)| {
                Ok(None)
            };
        run_batch(&[Tool::Node], &mut keep, &mut |event| seen.push(event));
        let phases: Vec<InstallPhase> = seen.iter().map(|event| event.phase).collect();
        assert_eq!(phases, [InstallPhase::Preparing, InstallPhase::Current]);
        assert_eq!(seen[1].describe(), "已是最新 node");
        assert!(!seen[1].phase.running());
    }

    #[test]
    fn resolves_without_network_when_no_tool_is_asked_for() {
        let mut seen: Vec<InstallEvent> = Vec::new();
        super::install(&[], &mut |event| seen.push(event)).unwrap();
        assert!(seen.is_empty());
        assert_eq!(
            Version::parse("6.0").map(|v| v.to_string()),
            Some(String::from("6.0"))
        );
    }

    #[test]
    fn maps_every_toolchain_phase() {
        use cha2hare_toolchain::install::Progress;
        let cases = [
            (Progress::Resolving, InstallPhase::Preparing),
            (Progress::Verifying, InstallPhase::Verifying),
            (Progress::Extracting, InstallPhase::Extracting),
            (Progress::Activating, InstallPhase::Activating),
        ];
        for (progress, expected) in cases {
            assert_eq!(
                InstallEvent::from_progress(Tool::Ffmpeg, progress).phase,
                expected
            );
        }
    }
}
