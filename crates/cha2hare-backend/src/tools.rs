//! why: 启动界面逐工具给红绿灯，检查与安装的编排收在这里，GUI不直接碰toolchain。
pub use cha2hare_toolchain::Tool;
use cha2hare_toolchain::inventory::{self, Status};
use cha2hare_toolchain::{Requirement, Spec, Toolchain};

#[cfg(feature = "install")]
pub mod install;

#[cfg(feature = "install")]
pub use install::{InstallEvent, InstallPhase, install, update};

// why: yt-dlp每月都有新签名脚本，留出半年余量既能挡住明显过旧的版本，又不会逼人频繁升级。
const YTDLP_MAX_AGE_DAYS: u32 = 180;

// why: 四个检查共用一次查找结果，失败原因先转成文本才能在并发分支间复制。
type Resolved = std::result::Result<Toolchain, String>;

/// why: 灯色三态要能被界面直接匹配，灰色留给还没查完的工具。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Pending,
    Passed,
    Failed,
}

/// why: 启动检查一行只要灯色与一句说明，版本号与失败原因都收进`detail`。
#[derive(Debug, Clone)]
pub struct ToolReport {
    pub tool: Tool,
    pub mark: Mark,
    pub detail: String,
}

impl ToolReport {
    /// why: 只有既找到又能跑出版本的工具才算通过，缺能力时`note`里已写明原因。
    pub fn from_status(status: &Status) -> Self {
        let mark = if inventory::healthy(status) {
            Mark::Passed
        } else {
            Mark::Failed
        };
        let detail = match mark {
            Mark::Failed => status.note.clone().unwrap_or_else(|| status.summary()),
            Mark::Pending | Mark::Passed => status.summary(),
        };
        Self {
            tool: status.tool,
            mark,
            detail,
        }
    }

    pub fn failed(tool: Tool, detail: impl Into<String>) -> Self {
        Self {
            tool,
            mark: Mark::Failed,
            detail: detail.into(),
        }
    }

    pub fn passed(&self) -> bool {
        self.mark == Mark::Passed
    }
}

// why: 启动检查只要求工具能跑，libass这类能力留到真要烧字幕时再拦；yt-dlp必须够新，YouTube的签名脚本随发版更新。
pub fn requirement() -> Requirement {
    Requirement::default().within_days(YTDLP_MAX_AGE_DAYS)
}

/// why: 检查失败也要有灯可显示，错误在边界处收敛成红灯。
pub fn check(tool: Tool) -> ToolReport {
    check_with(&Spec::default(), &requirement(), tool)
}

/// why: 查找条件可替换，测试与将来的自定义路径都走同一条检查路径。
pub fn check_with(spec: &Spec, requirement: &Requirement, tool: Tool) -> ToolReport {
    let chain = Toolchain::resolve(spec).map_err(|err| err.to_string());
    report_of(&chain, requirement, tool)
}

/// why: 启动界面要一次查完四个工具，逐个查会串行等最慢的那份二进制。
pub fn check_all(report: impl FnMut(ToolReport)) {
    check_all_with(&Spec::default(), &requirement(), report)
}

/// why: 一次解析供全部工具共用，四个检查各解析一遍只会重复扫同一轮目录。
pub fn check_all_with(spec: &Spec, requirement: &Requirement, report: impl FnMut(ToolReport)) {
    let chain = Toolchain::resolve(spec).map_err(|err| err.to_string());
    check_each(requirement, &chain, report);
}

fn report_of(chain: &Resolved, requirement: &Requirement, tool: Tool) -> ToolReport {
    match chain {
        Ok(chain) => ToolReport::from_status(&inventory::inspect_tool(chain, requirement, tool)),
        Err(err) => ToolReport::failed(tool, err.clone()),
    }
}

// why: 每个工具各占一个线程，探测完一个就回报一个，最慢的那份二进制不再拖住整排灯。
fn check_each(requirement: &Requirement, chain: &Resolved, mut report: impl FnMut(ToolReport)) {
    let (sender, receiver) = std::sync::mpsc::channel::<ToolReport>();
    std::thread::scope(|scope| {
        for tool in Tool::ALL {
            let sender = sender.clone();
            scope.spawn(move || {
                let _ = sender.send(report_of(chain, requirement, tool));
            });
        }
        drop(sender);
        for outcome in receiver {
            report(outcome);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{Mark, Tool, ToolReport, check_with};
    use cha2hare_toolchain::inventory::{self, Status};
    use cha2hare_toolchain::{Requirement, Spec};

    fn status(found: bool, note: Option<&str>) -> Status {
        Status {
            tool: Tool::Ffmpeg,
            found,
            path: None,
            origin: None,
            version: None,
            libass: None,
            note: note.map(String::from),
        }
    }

    #[test]
    fn keeps_the_reason_when_a_tool_fails() {
        let report = ToolReport::from_status(&status(false, Some("缺少编解码器")));
        assert_eq!(report.mark, Mark::Failed);
        assert_eq!(report.detail, "缺少编解码器");
        assert!(!report.passed());
    }

    #[test]
    fn falls_back_to_the_summary_without_a_note() {
        let report = ToolReport::from_status(&status(false, None));
        assert_eq!(report.detail, "未找到");
    }

    #[test]
    fn reports_a_missing_tool_as_failed() {
        let dir = std::env::temp_dir().join(format!("cha2hare-tools-{}", std::process::id()));
        let spec = Spec::default()
            .with_root(Some(dir))
            .with_beside(None)
            .with_search_path(Some(std::ffi::OsString::new()));
        let requirement = Requirement::default();
        for tool in Tool::ALL {
            let report = check_with(&spec, &requirement, tool);
            assert_eq!(report.tool, tool);
            assert!(!report.passed());
            assert!(report.detail.contains("未安装") || report.detail.contains("未找到"));
        }
    }

    #[test]
    fn treats_a_found_tool_without_a_note_as_passed() {
        let mut found = status(true, None);
        found.version = Some(String::from("6.0"));
        let report = ToolReport::from_status(&found);
        assert_eq!(report.mark, Mark::Passed);
        assert_eq!(report.detail, "6.0");
        assert!(report.passed());
        assert!(inventory::healthy(&status(true, None)));
    }

    // why: 托管目录里的旧版正是当初没被拦住的那类，锁定它必须亮红灯，否则会一路滑到抓取时才炸。
    #[test]
    fn flags_a_yt_dlp_older_than_the_freshness_window() {
        let capability = cha2hare_toolchain::Capability {
            version: cha2hare_toolchain::Version::parse("2020.01.01").unwrap(),
            libass: false,
            path: std::path::PathBuf::from("/opt/bin/yt-dlp"),
        };
        let err = capability
            .enforce(&super::requirement(), Tool::YtDlp)
            .unwrap_err();
        let report = ToolReport::failed(Tool::YtDlp, err.to_string());
        assert_eq!(report.mark, Mark::Failed);
        assert!(report.detail.contains("请升级"), "{}", report.detail);
        assert!(
            report.detail.contains("/opt/bin/yt-dlp"),
            "{}",
            report.detail
        );
    }

    // why: 启动界面一次查完四个工具，并发后每个工具仍只回报一次，界面不会收到重复的灯。
    #[test]
    fn reports_each_tool_exactly_once() {
        let dir = std::env::temp_dir().join(format!("cha2hare-all-{}", std::process::id()));
        let spec = Spec::default()
            .with_root(Some(dir))
            .with_beside(None)
            .with_search_path(Some(std::ffi::OsString::new()));
        let mut seen = Vec::new();
        super::check_all_with(&spec, &Requirement::default(), |report| {
            assert!(!report.passed());
            seen.push(report.tool);
        });
        seen.sort_unstable();
        assert_eq!(seen, Tool::ALL.to_vec());
    }
}
