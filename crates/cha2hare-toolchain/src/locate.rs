use crate::error::{Error, Result};
use crate::exec;
use crate::target::Target;
use crate::tool::Tool;
use crate::version::Version;
use std::path::{Path, PathBuf};

/// why: 查找顺序决定装的版本与系统版本谁生效，集中在一处才能让CLI与GUI行为一致。
#[derive(Debug, Clone)]
pub struct Locator {
    managed: Option<PathBuf>,
    path: Option<std::ffi::OsString>,
    windows: bool,
}

/// why: 命中的来源影响后续是否需要安装，`Managed` 说明这份已经归本项目所有。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Explicit,
    Derived,
    Managed,
    SearchPath,
}

impl Locator {
    pub fn new(root: Option<PathBuf>) -> Self {
        Self {
            managed: root,
            path: std::env::var_os("PATH"),
            windows: Target::host().windows(),
        }
    }

    pub fn with_search_path(mut self, path: Option<std::ffi::OsString>) -> Self {
        self.path = path;
        self
    }

    pub fn with_windows(mut self, windows: bool) -> Self {
        self.windows = windows;
        self
    }

    pub fn managed_root(&self) -> Option<&Path> {
        self.managed.as_deref()
    }

    pub fn uses_process_path(&self) -> bool {
        self.path.is_some()
    }

    /// why: 托管目录里的二进制是解包产物，位由下载决定，不再依赖系统PATH的布局。
    pub fn find(&self, tool: Tool) -> Vec<(PathBuf, Origin)> {
        let mut found = Vec::new();
        if let Some(path) = self.managed_path(tool) {
            found.push((path, Origin::Managed));
        }
        if let Some(path) = self.search_path(tool) {
            found.push((path, Origin::SearchPath));
        }
        found
    }

    pub fn managed_path(&self, tool: Tool) -> Option<PathBuf> {
        let root = self.managed.as_deref()?;
        let current = read_current(&root.join(tool.binary()))?;
        let path = root
            .join(tool.binary())
            .join(current)
            .join(Target::host().slug())
            .join(tool.executable(self.windows));
        path.is_file().then_some(path)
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
