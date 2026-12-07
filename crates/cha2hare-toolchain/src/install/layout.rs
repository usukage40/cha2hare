use crate::error::{Error, Result};
use crate::install::manifest::Plan;
use crate::target::Target;
use crate::tool::Tool;
use crate::version::Version;
use std::path::{Path, PathBuf};

/// why: 托管目录按工具与版本分层，同一份安装能被多个版本并存，回滚只需改指向。
pub fn version_dir(root: &Path, tool: Tool, version: &Version, target: Target) -> PathBuf {
    root.join(tool.binary())
        .join(version.as_string())
        .join(target.slug())
}

pub fn binary_path(dir: &Path, tool: Tool, target: Target) -> PathBuf {
    dir.join(tool.executable(target.windows()))
}

/// why: 解包产物先放在临时目录，确认完整后再整体改名，异常退出不会留下半成品目录。
pub fn staging_dir(root: &Path, tool: Tool) -> Result<PathBuf> {
    let base = root.join(tool.binary()).join(".staging");
    std::fs::create_dir_all(&base).map_err(|err| Error::io(&base, err))?;
    let unique = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or_default()
    );
    let dir = base.join(unique);
    std::fs::create_dir_all(&dir).map_err(|err| Error::io(&dir, err))?;
    Ok(dir)
}

/// why: 改名在跨文件系统时会失败，临时目录与目标同盘，但仍要处理目标已存在。
pub fn promote(staging: &Path, destination: &Path) -> Result<()> {
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent).map_err(|err| Error::io(parent, err))?;
    }
    if destination.exists() {
        std::fs::remove_dir_all(destination).map_err(|err| Error::io(destination, err))?;
    }
    std::fs::rename(staging, destination).map_err(|err| Error::io(destination, err))?;
    Ok(())
}

pub fn cleanup(staging: &Path) {
    let _ = std::fs::remove_dir_all(staging);
}

/// why: 可执行位由下载回来的是二进制决定，解包后必须显式补上，否则查找会跳过它。
pub fn mark_executable(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = std::fs::metadata(path).map_err(|err| Error::io(path, err))?;
        let mut permissions = metadata.permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(path, permissions).map_err(|err| Error::io(path, err))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

/// why: ffmpeg与ffprobe安装在同一个版本目录下，先装完的不能被后装的覆盖掉目录。
pub fn install_dir_for(entry: &Plan, root: &Path) -> Result<PathBuf> {
    let version = entry.version().ok_or_else(|| Error::Capability {
        tool: entry.tool.to_string(),
        detail: format!("安装表里的版本 {} 无法解析", entry.version),
    })?;
    Ok(version_dir(root, entry.tool, &version, entry.target))
}

pub fn root_or_default(root: Option<PathBuf>) -> Result<PathBuf> {
    root.or_else(|| Target::tools_root(None))
        .ok_or_else(|| Error::io(String::from("用户数据目录"), missing_home()))
}

fn missing_home() -> std::io::Error {
    std::io::Error::other("无法定位用户数据目录")
}

#[cfg(test)]
mod tests {
    use super::{binary_path, install_dir_for, mark_executable, promote, staging_dir};
    use crate::install::manifest::lookup;
    use crate::target::{Arch, Os, Target};
    use crate::tool::Tool;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cha2hare-layout-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn nests_versions_under_tool_name() {
        let target = Target {
            os: Os::MacOs,
            arch: Arch::Arm64,
        };
        let entry = lookup(Tool::Ffmpeg, target).unwrap();
        let dir = install_dir_for(&entry.plan(), &scratch("install")).unwrap();
        assert!(dir.ends_with("ffmpeg/6.0/macos-arm64"));
        assert!(binary_path(&dir, Tool::Ffmpeg, target).ends_with("ffmpeg"));
    }

    #[test]
    fn replaces_existing_install_atomically() {
        let dir = scratch("promote");
        let staging = staging_dir(&dir, Tool::Ffmpeg).unwrap();
        std::fs::write(staging.join("ffmpeg"), b"new").unwrap();
        let destination = dir.join("ffmpeg").join("6.0").join("macos-arm64");
        std::fs::create_dir_all(&destination).unwrap();
        std::fs::write(destination.join("stale"), b"old").unwrap();
        promote(&staging, &destination).unwrap();
        assert!(destination.join("ffmpeg").is_file());
        assert!(!destination.join("stale").exists());
        assert!(!staging.exists());
    }

    #[test]
    fn marks_binary_executable() {
        let dir = scratch("mode");
        let path = dir.join("ffmpeg");
        std::fs::write(&path, b"bin").unwrap();
        mark_executable(&path).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o111, 0o111);
        }
    }
}
