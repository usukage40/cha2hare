use crate::error::{Error, Result};
use crate::locate::{self, Locator, Origin};
use crate::target::Target;
use crate::tool::Tool;
use crate::version::Version;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// why: 缺工具时的处理方式要由调用方决定，CLI与GUI都不能替用户默默下载上百MB。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallPolicy {
    Never,
    Auto,
}

#[derive(Debug, Clone)]
pub struct Spec {
    pub overrides: BTreeMap<Tool, PathBuf>,
    /// why: 由别处推导出的路径要单独记，自检表才不会把用户没指定过的工具标成指定。
    pub derived: BTreeMap<Tool, PathBuf>,
    pub policy: InstallPolicy,
    pub root: Option<PathBuf>,
    pub search_path: Option<std::ffi::OsString>,
}

impl Default for Spec {
    fn default() -> Self {
        Self {
            overrides: BTreeMap::new(),
            derived: BTreeMap::new(),
            policy: InstallPolicy::Never,
            root: Target::tools_root(None),
            search_path: None,
        }
    }
}

impl Spec {
    pub fn with_override(mut self, tool: Tool, path: impl Into<PathBuf>) -> Self {
        self.overrides.insert(tool, path.into());
        self
    }

    pub fn with_derived(mut self, tool: Tool, path: impl Into<PathBuf>) -> Self {
        self.derived.insert(tool, path.into());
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

    pub fn with_search_path(mut self, path: Option<std::ffi::OsString>) -> Self {
        self.search_path = path;
        self
    }
}

#[derive(Debug, Clone)]
pub struct ToolPath {
    path: PathBuf,
    version: Option<Version>,
    origin: Origin,
}

impl ToolPath {
    pub fn new(path: PathBuf, origin: Origin) -> Self {
        Self {
            path,
            version: None,
            origin,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn version(&self) -> Option<&Version> {
        self.version.as_ref()
    }

    pub fn origin(&self) -> Origin {
        self.origin
    }

    pub fn set_version(&mut self, version: Option<Version>) {
        self.version = version;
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
                .map(|path| (path, Origin::Explicit))
                .or_else(|| spec.derived.get(&tool).map(|path| (path, Origin::Derived)))
                .map(|(path, origin)| (path.as_path(), origin));
            match locator.resolve(tool, pinned) {
                Ok((path, origin)) => {
                    tools.insert(tool, ToolPath::new(path, origin));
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
        let locator = Self::new(spec.root.clone());
        match spec.search_path.clone() {
            Some(path) => locator.with_search_path(Some(path)),
            None => locator,
        }
    }
}

/// why: 版本探测要跑子进程，单独一步，只读查找不会带上它。
pub fn probe_versions(toolchain: &mut Toolchain) -> Result<()> {
    for (tool, tool_path) in toolchain.tools.iter_mut() {
        let version = locate::version(tool_path.path(), *tool)?;
        tool_path.set_version(Some(version));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{InstallPolicy, Spec, Toolchain};
    use crate::tool::Tool;
    use std::collections::BTreeMap;

    #[test]
    fn reports_every_missing_tool_without_erroring() {
        let dir = std::env::temp_dir().join(format!("cha2hare-chain-{}", std::process::id()));
        let spec = Spec {
            overrides: BTreeMap::new(),
            derived: BTreeMap::new(),
            policy: InstallPolicy::Never,
            root: Some(dir),
            search_path: Some(std::ffi::OsString::new()),
        };
        let chain = Toolchain::resolve(&spec).unwrap();
        assert_eq!(chain.missing().len(), Tool::ALL.len());
        assert!(chain.require(Tool::Ffmpeg).is_err());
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
}
