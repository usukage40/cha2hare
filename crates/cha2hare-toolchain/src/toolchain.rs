use crate::error::{Error, Result};
use crate::locate::{Locator, Origin};
use crate::target::Target;
use crate::tool::Tool;
use crate::version::Version;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// why: 缺工具时的处理方式要由调用方决定，前端不能替用户默默下载上百MB。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallPolicy {
    Never,
    Auto,
}

#[derive(Debug, Clone)]
pub struct Spec {
    pub overrides: BTreeMap<Tool, PathBuf>,
    pub policy: InstallPolicy,
    pub root: Option<PathBuf>,
    pub beside: Option<PathBuf>,
    pub search_path: Option<std::ffi::OsString>,
}

impl Default for Spec {
    fn default() -> Self {
        Self {
            overrides: BTreeMap::new(),
            policy: InstallPolicy::Never,
            root: Target::tools_root(None),
            beside: Target::exe_dir(),
            search_path: None,
        }
    }
}

impl Spec {
    pub fn with_override(mut self, tool: Tool, path: impl Into<PathBuf>) -> Self {
        self.overrides.insert(tool, path.into());
        self
    }

    pub fn with_policy(mut self, policy: InstallPolicy) -> Self {
        self.policy = policy;
        self
    }

    pub fn with_root(mut self, root: Option<PathBuf>) -> Self {
        self.root = root;
        self
    }

    pub fn with_beside(mut self, beside: Option<PathBuf>) -> Self {
        self.beside = beside;
        self
    }

    pub fn with_search_path(mut self, path: Option<std::ffi::OsString>) -> Self {
        self.search_path = path;
        self
    }
}

#[derive(Debug, Clone)]
pub struct ToolPath {
    path: PathBuf,
    origin: Origin,
    version: Option<Version>,
}

impl ToolPath {
    pub fn new(path: PathBuf, origin: Origin) -> Self {
        Self {
            path,
            origin,
            version: None,
        }
    }

    /// why: 托管目录按版本分层，目录名就是版本号，省掉为拿版本再跑一次子进程。
    pub fn from_managed(path: PathBuf, version: Option<Version>) -> Self {
        Self {
            path,
            origin: Origin::Managed,
            version,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn origin(&self) -> Origin {
        self.origin
    }

    /// why: `None`表示这份工具的版本要从二进制自己问，托管副本的版本随布局一并给出。
    pub fn version(&self) -> Option<&Version> {
        self.version.as_ref()
    }
}

#[derive(Debug, Clone, Default)]
pub struct Toolchain {
    tools: BTreeMap<Tool, ToolPath>,
}

impl Toolchain {
    /// why: 只读查找不联网，GUI启动时先拿到结果再决定要不要提示安装。
    pub fn resolve(spec: &Spec) -> Result<Self> {
        let locator = Locator::from_spec(spec);
        let mut tools = BTreeMap::new();
        for tool in Tool::ALL {
            let pinned = spec
                .overrides
                .get(&tool)
                .map(|path| (path.as_path(), Origin::Explicit));
            match locator.locate(tool, pinned) {
                Ok(located) => {
                    tools.insert(tool, located);
                }
                Err(err) if spec.policy == InstallPolicy::Auto => {
                    return Err(err);
                }
                Err(_) => continue,
            }
        }
        Ok(Self { tools })
    }

    pub fn get(&self, tool: Tool) -> Option<&ToolPath> {
        self.tools.get(&tool)
    }

    pub fn require(&self, tool: Tool) -> Result<&ToolPath> {
        self.get(tool).ok_or_else(|| Error::not_found(tool.name()))
    }

    pub fn path(&self, tool: Tool) -> Result<&Path> {
        self.require(tool).map(ToolPath::path)
    }

    pub fn missing(&self) -> Vec<Tool> {
        Tool::ALL
            .into_iter()
            .filter(|tool| !self.tools.contains_key(tool))
            .collect()
    }

    pub fn insert(&mut self, tool: Tool, tool_path: ToolPath) {
        self.tools.insert(tool, tool_path);
    }
}

impl Locator {
    /// why: `None`表示沿用进程PATH，只有显式给了搜索路径才覆盖，否则测试里置空会连带砍掉系统查找。
    pub fn from_spec(spec: &Spec) -> Self {
        let locator = Self::new(spec.root.clone()).with_beside(spec.beside.clone());
        match spec.search_path.clone() {
            Some(path) => locator.with_search_path(Some(path)),
            None => locator,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{InstallPolicy, Spec, Toolchain};
    use crate::locate::Origin;
    use crate::tool::Tool;
    use crate::version::Version;
    use std::collections::BTreeMap;

    #[test]
    fn reports_every_missing_tool_without_erroring() {
        let dir = std::env::temp_dir().join(format!("cha2hare-chain-{}", std::process::id()));
        let spec = Spec {
            overrides: BTreeMap::new(),
            policy: InstallPolicy::Never,
            root: Some(dir),
            beside: None,
            search_path: Some(std::ffi::OsString::new()),
        };
        let chain = Toolchain::resolve(&spec).unwrap();
        assert_eq!(chain.missing().len(), Tool::ALL.len());
        assert!(chain.require(Tool::Ffmpeg).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn resolves_a_tool_beside_the_program() {
        use std::os::unix::fs::PermissionsExt;
        let dir =
            std::env::temp_dir().join(format!("cha2hare-chain-beside-{}", std::process::id()));
        let beside = dir.join("beside");
        std::fs::create_dir_all(&beside).unwrap();
        let tool = beside.join("ffmpeg");
        std::fs::write(&tool, "#!/bin/sh\nexit 0\n").unwrap();
        let mut permissions = std::fs::metadata(&tool).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&tool, permissions).unwrap();
        let spec = Spec::default()
            .with_root(Some(dir.join("managed")))
            .with_beside(Some(beside))
            .with_search_path(Some(std::ffi::OsString::new()));
        let chain = Toolchain::resolve(&spec).unwrap();
        assert_eq!(chain.path(Tool::Ffmpeg).unwrap(), tool);
        assert_eq!(chain.get(Tool::Ffmpeg).unwrap().origin(), Origin::Beside);
    }

    #[test]
    fn falls_back_to_process_path_when_spec_leaves_it_open() {
        let dir = std::env::temp_dir().join(format!("cha2hare-chain-path-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let tool = dir.join("ffmpeg");
            std::fs::write(&tool, "#!/bin/sh\nexit 0\n").unwrap();
            let mut permissions = std::fs::metadata(&tool).unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&tool, permissions).unwrap();
        }
        let spec = Spec::default().with_root(Some(dir)).with_search_path(None);
        let locator = super::Locator::from_spec(&spec);
        assert!(locator.uses_process_path());
    }

    #[test]
    fn honors_explicit_override() {
        let dir =
            std::env::temp_dir().join(format!("cha2hare-chain-explicit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("my-ffmpeg");
        std::fs::write(&fake, "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = std::fs::metadata(&fake).unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&fake, permissions).unwrap();
        }
        let spec = Spec::default()
            .with_override(Tool::Ffmpeg, &fake)
            .with_search_path(Some(std::ffi::OsString::new()));
        let chain = Toolchain::resolve(&spec).unwrap();
        assert_eq!(chain.path(Tool::Ffmpeg).unwrap(), fake);
    }

    // why: 托管副本带出版本后，自检与陈旧判定都不必再跑子进程，这条链路要能一路取到它。
    #[test]
    fn carries_the_version_of_a_managed_tool() {
        let dir =
            std::env::temp_dir().join(format!("cha2hare-chain-managed-{}", std::process::id()));
        let version_dir = dir.join("yt-dlp").join("2026.03.17").join("macos-arm64");
        std::fs::create_dir_all(&version_dir).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let tool = version_dir.join("yt-dlp");
            std::fs::write(&tool, "#!/bin/sh\nexit 0\n").unwrap();
            let mut permissions = std::fs::metadata(&tool).unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&tool, permissions).unwrap();
        }
        std::fs::write(dir.join("yt-dlp").join(".current"), "2026.03.17").unwrap();

        let spec = Spec::default()
            .with_root(Some(dir))
            .with_search_path(Some(std::ffi::OsString::new()));
        let chain = Toolchain::resolve(&spec).unwrap();
        let found = chain.require(Tool::YtDlp).unwrap();
        assert_eq!(
            found.version().map(Version::as_string),
            Some(String::from("2026.03.17"))
        );
    }

    // why: PATH上的版本只能问二进制自己，这里留空才能让检索方决定何时去问。
    #[test]
    fn leaves_the_version_of_a_path_tool_open() {
        let dir = std::env::temp_dir().join(format!("cha2hare-chain-pathv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let tool = dir.join("node");
            std::fs::write(&tool, "#!/bin/sh\necho v22.14.0\n").unwrap();
            let mut permissions = std::fs::metadata(&tool).unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&tool, permissions).unwrap();
        }
        let spec = Spec::default()
            .with_root(None)
            .with_search_path(Some(dir.into_os_string()));
        let chain = Toolchain::resolve(&spec).unwrap();
        assert!(chain.require(Tool::Node).unwrap().version().is_none());
    }
}
