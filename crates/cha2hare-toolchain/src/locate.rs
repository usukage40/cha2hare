use crate::error::{Error, Result};
use crate::exec;
use crate::target::Target;
use crate::tool::Tool;
use crate::toolchain::ToolPath;
use crate::version::Version;
use std::path::{Path, PathBuf};

/// why: 查找顺序决定装的版本与系统版本谁生效，集中在一处才能让所有前端行为一致。
#[derive(Debug, Clone)]
pub struct Locator {
    managed: Option<PathBuf>,
    beside: Option<PathBuf>,
    path: Option<std::ffi::OsString>,
    windows: bool,
}

/// why: 命中的来源影响后续是否需要安装，`Managed` 说明这份已经归本项目所有。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Explicit,
    Beside,
    Managed,
    SearchPath,
}

impl Locator {
    pub fn new(root: Option<PathBuf>) -> Self {
        Self {
            managed: root,
            beside: None,
            path: std::env::var_os("PATH"),
            windows: Target::host().windows(),
        }
    }

    pub fn with_beside(mut self, beside: Option<PathBuf>) -> Self {
        self.beside = beside;
        self
    }

    pub fn with_search_path(mut self, path: Option<std::ffi::OsString>) -> Self {
        self.path = path;
        self
    }

    pub fn with_windows(mut self, windows: bool) -> Self {
        self.windows = windows;
        self
    }

    pub fn uses_process_path(&self) -> bool {
        self.path.is_some()
    }

    /// why: 顺序固定为程序目录、托管目录、PATH，用户放在程序旁边的那份压过本项目下载的副本。
    pub fn find(&self, tool: Tool) -> Vec<(PathBuf, Origin)> {
        let mut found = Vec::new();
        if let Some(path) = self.beside_binary(tool) {
            found.push((path, Origin::Beside));
        }
        if let Some((path, _)) = self.managed_binary(tool) {
            found.push((path, Origin::Managed));
        }
        if let Some(path) = self.search_path(tool) {
            found.push((path, Origin::SearchPath));
        }
        found
    }

    /// why: 程序目录里没有版本层级，版本只能等子进程问，查找阶段只确认这个文件能执行。
    pub fn beside_binary(&self, tool: Tool) -> Option<PathBuf> {
        let candidate = self.beside.as_deref()?.join(tool.executable(self.windows));
        executable(&candidate, self.windows).then_some(candidate)
    }

    pub fn managed_path(&self, tool: Tool) -> Option<PathBuf> {
        self.managed_binary(tool).map(|(path, _)| path)
    }

    /// why: 托管目录的版本号就写在层级里，一次查找顺带把它带出来，别处不必再跑子进程问。
    pub fn managed_binary(&self, tool: Tool) -> Option<(PathBuf, Option<Version>)> {
        let root = self.managed.as_deref()?;
        let current = read_current(&root.join(tool.binary()))?;
        let path = root
            .join(tool.binary())
            .join(&current)
            .join(Target::host().slug())
            .join(tool.executable(self.windows));
        path.is_file().then(|| (path, Version::parse(&current)))
    }

    pub fn search_path(&self, tool: Tool) -> Option<PathBuf> {
        let paths = self.path.as_deref()?;
        let name = tool.executable(self.windows);
        std::env::split_paths(paths)
            .map(|dir| dir.join(&name))
            .find(|candidate| executable(candidate, self.windows))
    }

    /// why: 显式路径可以是文件名，交给PATH展开；带分隔符则按原样，避免把相对路径找成系统同名词。
    pub fn resolve(
        &self,
        tool: Tool,
        pinned: Option<(&Path, Origin)>,
    ) -> Result<(PathBuf, Origin)> {
        if let Some((path, origin)) = pinned {
            if path.components().count() > 1 {
                return Ok((path.to_path_buf(), origin));
            }
            let name = tool.executable(self.windows);
            return std::env::split_paths(self.path.as_deref().unwrap_or_default())
                .map(|dir| dir.join(&name))
                .find(|candidate| executable(candidate, self.windows))
                .map(|path| (path, origin))
                .ok_or_else(|| Error::not_found(path.display().to_string()));
        }
        self.find(tool)
            .into_iter()
            .next()
            .ok_or_else(|| Error::not_found(tool.name()))
    }

    /// why: 托管副本的版本随目录层级一并给出，PATH上的才需要启动子进程，查找顺序的代价因此只在后者。
    pub fn locate(&self, tool: Tool, pinned: Option<(&Path, Origin)>) -> Result<ToolPath> {
        let (path, origin) = self.resolve(tool, pinned)?;
        if origin == Origin::Managed
            && let Some((_, Some(version))) = self.managed_binary(tool)
        {
            return Ok(ToolPath::from_managed(path, Some(version)));
        }
        Ok(ToolPath::new(path, origin))
    }
}

/// why: `.current` 只存版本号文本，Windows建软链要管理员权限，文本文件跨平台都可靠。
pub fn read_current(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join(".current")).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

pub fn write_current(dir: &Path, version: &Version) -> Result<()> {
    let path = dir.join(".current");
    let temp = dir.join(".current.tmp");
    std::fs::write(&temp, version.as_string()).map_err(|err| Error::io(&temp, err))?;
    std::fs::rename(&temp, &path).map_err(|err| Error::io(&path, err))
}

fn executable(path: &Path, windows: bool) -> bool {
    if !path.is_file() {
        return false;
    }
    if windows {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|meta| meta.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// why: 版本探测要跑一次子进程，四个工具的输出格式各不相同，各自在这里收口。
pub fn version(path: &Path, tool: Tool) -> Result<Version> {
    let out = exec::capture(path, &[String::from(tool.args_version())])?;
    let text = out.into_message(tool.name())?;
    let line = text.lines().next().unwrap_or_default();
    Version::from_line(line).ok_or_else(|| Error::not_found(format!("{} 的版本输出", tool.name())))
}

#[cfg(test)]
mod tests {
    use super::{Locator, Origin, executable};
    use crate::tool::Tool;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cha2hare-locate-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    fn stub(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&path, permissions).unwrap();
        path
    }

    #[test]
    fn prefers_managed_over_search_path() {
        let dir = scratch("order");
        let managed = dir.join("managed");
        let system = dir.join("system");
        std::fs::create_dir_all(&managed).unwrap();
        std::fs::create_dir_all(&system).unwrap();
        #[cfg(unix)]
        {
            stub(&system, "ffmpeg");
        }
        let version_dir = managed.join("ffmpeg").join("9.1").join("macos-arm64");
        std::fs::create_dir_all(&version_dir).unwrap();
        #[cfg(unix)]
        {
            stub(&version_dir, "ffmpeg");
        }
        std::fs::write(managed.join("ffmpeg").join(".current"), "9.1").unwrap();

        let locator = Locator::new(Some(managed))
            .with_search_path(Some(system.into_os_string()))
            .with_windows(false);
        let found = locator.find(Tool::Ffmpeg);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].1, Origin::Managed);
        assert_eq!(found[1].1, Origin::SearchPath);
    }

    #[test]
    fn skips_managed_when_current_is_missing() {
        let dir = scratch("no-current");
        let locator = Locator::new(Some(dir)).with_windows(false);
        assert!(locator.managed_path(Tool::Ffmpeg).is_none());
    }

    // why: 托管目录的版本就是层级里的那一层，查找时一并取出，不必再启动二进制问一遍。
    #[test]
    fn reads_the_managed_version_from_the_layout() {
        let dir = scratch("managed-version");
        let root = dir.join("managed");
        let version_dir = root.join("node").join("22.14.0").join("macos-arm64");
        std::fs::create_dir_all(&version_dir).unwrap();
        #[cfg(unix)]
        {
            stub(&version_dir, "node");
        }
        std::fs::write(root.join("node").join(".current"), "22.14.0").unwrap();

        let locator = Locator::new(Some(root)).with_windows(false);
        let (path, version) = locator.managed_binary(Tool::Node).unwrap();
        assert_eq!(
            version.map(|version| version.as_string()),
            Some(String::from("22.14.0"))
        );
        assert_eq!(path, version_dir.join("node"));
    }

    // why: 目录名不是版本号时不能凭空造一个，但这份二进制仍然找得到，交给子进程去问版本。
    #[test]
    fn keeps_a_managed_layer_that_is_not_a_version() {
        let dir = scratch("bogus-version");
        let root = dir.join("managed");
        let version_dir = root.join("node").join("nightly").join("macos-arm64");
        std::fs::create_dir_all(&version_dir).unwrap();
        #[cfg(unix)]
        {
            stub(&version_dir, "node");
        }
        std::fs::write(root.join("node").join(".current"), "nightly").unwrap();

        let locator = Locator::new(Some(root)).with_windows(false);
        let (path, version) = locator.managed_binary(Tool::Node).unwrap();
        assert_eq!(path, version_dir.join("node"));
        assert!(version.is_none());
    }

    #[cfg(unix)]
    #[test]
    fn prefers_beside_over_managed_and_search_path() {
        let dir = scratch("beside");
        let beside = dir.join("beside");
        let managed = dir.join("managed");
        let system = dir.join("system");
        for dir in [&beside, &managed, &system] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let version_dir = managed.join("ffmpeg").join("9.1").join("macos-arm64");
        std::fs::create_dir_all(&version_dir).unwrap();
        std::fs::write(managed.join("ffmpeg").join(".current"), "9.1").unwrap();
        stub(&beside, "ffmpeg");
        stub(&version_dir, "ffmpeg");
        stub(&system, "ffmpeg");

        let locator = Locator::new(Some(managed))
            .with_beside(Some(beside.clone()))
            .with_search_path(Some(system.into_os_string()))
            .with_windows(false);
        let found = locator.find(Tool::Ffmpeg);
        assert_eq!(found.len(), 3);
        assert_eq!(found[0], (beside.join("ffmpeg"), Origin::Beside));
        assert_eq!(found[1].1, Origin::Managed);
        assert_eq!(found[2].1, Origin::SearchPath);
    }

    #[cfg(unix)]
    #[test]
    fn skips_a_beside_file_that_is_not_executable() {
        let dir = scratch("beside-mode");
        std::fs::write(dir.join("ffmpeg"), "data").unwrap();
        let locator = Locator::new(None)
            .with_beside(Some(dir))
            .with_windows(false);
        assert!(locator.beside_binary(Tool::Ffmpeg).is_none());
    }

    #[test]
    fn rejects_non_executable_files_on_unix() {
        let dir = scratch("mode");
        let path = dir.join("ffmpeg");
        std::fs::write(&path, "data").unwrap();
        #[cfg(unix)]
        assert!(!executable(&path, false));
        assert!(!executable(&dir.join("absent"), false));
    }
}
