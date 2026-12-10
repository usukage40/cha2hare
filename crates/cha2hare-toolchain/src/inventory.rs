use crate::capability::{Capability, Requirement};
use crate::error::Result;
use crate::locate::Origin;
use crate::tool::Tool;
use crate::toolchain::Toolchain;

/// why: 自检要一次说清四件事：装没装、在哪、什么版本、缺什么能力，逐工具给一个结构比拼字符串好测。
#[derive(Debug, Clone)]
pub struct Status {
    pub tool: Tool,
    pub found: bool,
    pub path: Option<std::path::PathBuf>,
    pub origin: Option<Origin>,
    pub version: Option<String>,
    pub libass: Option<bool>,
    pub note: Option<String>,
}

impl Status {
    pub fn ok(&self) -> bool {
        self.found
    }

    pub fn summary(&self) -> String {
        if !self.found {
            return String::from("未找到");
        }
        let version = self.version.as_deref().unwrap_or("版本未知");
        match self.libass {
            Some(true) => format!("{version}（含 libass）"),
            Some(false) => format!("{version}（缺 libass）"),
            None => String::from(version),
        }
    }
}

/// why: 探测要跑子进程，缺工具与版本读取失败都不算自检失败，而是记在`note`里让人看见。
pub fn inspect(chain: &Toolchain, requirement: &Requirement) -> Result<Vec<Status>> {
    Ok(Tool::ALL
        .into_iter()
        .map(|tool| inspect_tool(chain, requirement, tool))
        .collect())
}

/// why: 启动界面的红绿灯要每个工具单独落地，探测完一个就回报一个，不必等四个工具全跑完。
pub fn inspect_tool(chain: &Toolchain, requirement: &Requirement, tool: Tool) -> Status {
    let Some(found) = chain.get(tool) else {
        return Status {
            tool,
            found: false,
            path: None,
            origin: None,
            version: None,
            libass: None,
            note: Some(String::from("未安装")),
        };
    };
    let mut status = Status {
        tool,
        found: true,
        path: Some(found.path().to_path_buf()),
        origin: Some(found.origin()),
        version: None,
        libass: None,
        note: None,
    };
    match Capability::inspect_with(found.path(), tool, found.version().cloned()) {
        Ok(capability) => {
            status.version = Some(capability.version.to_string());
            if tool == Tool::Ffmpeg {
                status.libass = Some(capability.libass);
            }
            if let Err(err) = capability.enforce(requirement, tool) {
                status.note = Some(one_line(&err.to_string()));
            }
        }
        Err(err) => status.note = Some(one_line(&err.to_string())),
    }
    status
}

/// why: 找得到且没有被能力或版本拦下才算通过，所有前端共用同一条判据。
pub fn healthy(status: &Status) -> bool {
    status.found && status.note.is_none()
}

// why: 动态库缺失这类错误自带多行dyld信息，自检表里只留首行，完整内容留给渲染时的报错。
fn one_line(text: &str) -> String {
    let first = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or(text);
    let trimmed = first.trim();
    if trimmed.chars().count() > 120 {
        let cut: String = trimmed.chars().take(120).collect();
        return format!("{cut}…");
    }
    trimmed.to_owned()
}

#[cfg(test)]
mod tests {
    use super::{Status, inspect};
    use crate::capability::Requirement;
    use crate::locate::Origin;
    use crate::tool::Tool;
    use crate::toolchain::{Spec, Toolchain};

    #[test]
    fn reports_missing_tools_without_failing() {
        let dir = std::env::temp_dir().join(format!("cha2hare-status-{}", std::process::id()));
        let spec = Spec::default()
            .with_root(Some(dir))
            .with_beside(None)
            .with_search_path(Some(std::ffi::OsString::new()));
        let chain = Toolchain::resolve(&spec).unwrap();
        let statuses = inspect(&chain, &Requirement::default().libass()).unwrap();
        assert_eq!(statuses.len(), Tool::ALL.len());
        assert!(statuses.iter().all(|status| !status.ok()));
        assert!(statuses.iter().all(|status| status.note.is_some()));
    }

    #[test]
    fn describes_each_state_in_one_line() {
        let missing = Status {
            tool: Tool::Ffmpeg,
            found: false,
            path: None,
            origin: None,
            version: None,
            libass: None,
            note: None,
        };
        assert_eq!(missing.summary(), "未找到");

        let present = Status {
            tool: Tool::Ffmpeg,
            found: true,
            path: Some(std::path::PathBuf::from("/opt/ffmpeg")),
            origin: Some(Origin::Managed),
            version: Some(String::from("6.0")),
            libass: Some(true),
            note: None,
        };
        assert_eq!(present.summary(), "6.0（含 libass）");
        assert!(present.ok());

        let without = Status {
            libass: Some(false),
            ..present
        };
        assert_eq!(without.summary(), "6.0（缺 libass）");
    }
}
