pub mod archive;
pub mod download;
pub mod layout;
pub mod lock;
pub mod manifest;
pub mod progress;
pub mod upstream;

pub use progress::Progress;

use crate::capability::{Capability, Requirement};
use crate::error::Result;
use crate::inventory::{self, Status};
use crate::locate::{self, write_current};
use crate::tool::Tool;
use crate::toolchain::{Spec, Toolchain};
use crate::version::Version;
use manifest::{Plan, Resolution};
use std::path::PathBuf;

/// why: 安装是显式动作，成败与用了哪个源都要回给调用方，界面才能说明装了什么、受什么许可。
#[derive(Debug, Clone)]
pub struct Installed {
    pub tool: Tool,
    pub version: String,
    pub path: PathBuf,
    pub license: &'static str,
    /// why: 退回内置表说明装的是钉死的旧版，调用方要据此提示而不是当成装到了最新版。
    pub upstream: bool,
}

/// why: 过旧的托管版本要能靠重装换掉，只看有没有装过会让`--install-tools`升不动版本；用户放在程序目录的那份不覆盖。
pub fn ensure_with(
    spec: &Spec,
    requirement: &Requirement,
    progress: &mut dyn FnMut(Progress),
) -> Result<(Toolchain, Vec<Installed>)> {
    let root = layout::root_or_default(spec.root.clone())?;
    progress(Progress::Resolving);
    let mut installed = Vec::new();
    let locator = locate::Locator::new(Some(root.clone())).with_beside(spec.beside.clone());
    for tool in Tool::ALL {
        if spec.overrides.contains_key(&tool) {
            continue;
        }
        if locator.beside_binary(tool).is_some() {
            continue;
        }
        let Some((path, version)) = locator.managed_binary(tool) else {
            let resolution = manifest::resolve(tool, crate::target::Target::host())?;
            installed.push(install_entry(&root, &resolution, progress)?);
            continue;
        };
        if !stale(&path, tool, version, requirement) {
            continue;
        }
        let resolution = manifest::resolve(tool, crate::target::Target::host())?;
        installed.push(install_entry(&root, &resolution, progress)?);
    }
    let chain = Toolchain::resolve(spec)?;
    Ok((chain, installed))
}

// why: 判定要沿用与自检相同的规则，重装的触发条件才不会与红绿灯说的不一致。
fn stale(
    path: &std::path::Path,
    tool: Tool,
    version: Option<crate::Version>,
    requirement: &Requirement,
) -> bool {
    match Capability::inspect_with(path, tool, version) {
        Ok(capability) => capability.enforce(requirement, tool).is_err(),
        Err(_) => true,
    }
}

/// why: ffmpeg与ffprobe来自同一构建，装其中一个时顺手补齐另一个，否则探针会去系统里找不同版本；用户放在程序目录里的那份不覆盖。
pub fn install_tool(
    spec: &Spec,
    tool: Tool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Option<Installed>> {
    let root = layout::root_or_default(spec.root.clone())?;
    let locator = locate::Locator::new(Some(root.clone())).with_beside(spec.beside.clone());
    if locator.beside_binary(tool).is_some() {
        return Ok(None);
    }
    let resolution = manifest::resolve(tool, crate::target::Target::host())?;
    install_entry(&root, &resolution, progress).map(Some)
}

/// why: 更新只该动由本项目托管的那一份，同版、更新的版本、别人装的以及程序目录里的都不重下，返回None表示无需动手。
pub fn refresh_tool(
    spec: &Spec,
    requirement: &Requirement,
    tool: Tool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Option<Installed>> {
    if spec.overrides.contains_key(&tool) {
        return Ok(None);
    }
    if locate::Locator::from_spec(spec)
        .beside_binary(tool)
        .is_some()
    {
        return Ok(None);
    }
    let chain = Toolchain::resolve(spec)?;
    let status = inventory::inspect_tool(&chain, requirement, tool);
    if from_elsewhere(&status) {
        return Ok(None);
    }
    let root = layout::root_or_default(spec.root.clone())?;
    let resolution = manifest::resolve(tool, crate::target::Target::host())?;
    if !behind(&status, &resolution.plan) {
        return Ok(None);
    }
    progress(Progress::Resolving);
    install_entry(&root, &resolution, progress).map(Some)
}

// why: 由系统包管理器提供且能用的工具归它自己管，本项目再装一份只会抢走查找顺序里的位置。
fn from_elsewhere(status: &Status) -> bool {
    inventory::healthy(status)
        && status
            .origin
            .is_some_and(|origin| origin != locate::Origin::Managed)
}

// why: 版本落后、缺能力或干脆没装才值得重下，同版重装只是白花几百MB与一次网络。
fn behind(status: &Status, plan: &Plan) -> bool {
    if !inventory::healthy(status) {
        return true;
    }
    let Some(current) = status.version.as_deref().and_then(Version::parse) else {
        return true;
    };
    plan.version().is_some_and(|target| current < target)
}

fn install_entry(
    root: &std::path::Path,
    resolution: &Resolution,
    progress: &mut dyn FnMut(Progress),
) -> Result<Installed> {
    let entry = &resolution.plan;
    let _guard = lock::Lock::acquire(root, entry.tool)?;
    let destination = layout::install_dir_for(entry, root)?;
    let staging = layout::staging_dir(root, entry.tool)?;
    let archive = staging.join(entry.file_name());
    let result = (|| {
        download::fetch(&entry.url, &archive, progress)?;
        progress(Progress::Verifying);
        download::verify(&archive, &entry.sha256, &entry.url)?;
        progress(Progress::Extracting);
        let binary = layout::binary_path(&staging, entry.tool, entry.target);
        archive::extract(entry.archive, &archive, &binary)?;
        let _ = std::fs::remove_file(&archive);
        layout::mark_executable(&binary)?;
        progress(Progress::Activating);
        layout::promote(&staging, &destination)?;
        let marker = root.join(entry.tool.binary());
        if let Some(version) = entry.version() {
            write_current(&marker, &version)?;
        }
        Ok(Installed {
            tool: entry.tool,
            version: entry.version.clone(),
            path: layout::binary_path(&destination, entry.tool, entry.target),
            license: entry.license.label(),
            upstream: resolution.upstream,
        })
    })();
    layout::cleanup(&staging);
    result
}

#[cfg(test)]
mod tests {
    use super::{behind, from_elsewhere, refresh_tool};
    use crate::capability::Requirement;
    use crate::install::{layout, manifest};
    use crate::inventory::Status;
    use crate::locate::{self, Origin};
    use crate::target::Target;
    use crate::tool::Tool;
    use crate::toolchain::Spec;

    fn status(
        found: bool,
        origin: Option<Origin>,
        version: Option<&str>,
        note: Option<&str>,
    ) -> Status {
        Status {
            tool: Tool::Ffmpeg,
            found,
            path: found.then(|| std::path::PathBuf::from("/opt/bin/ffmpeg")),
            origin,
            version: version.map(String::from),
            libass: found.then_some(true),
            note: note.map(String::from),
        }
    }

    fn plan(tool: Tool) -> manifest::Plan {
        manifest::resolve(tool, Target::host()).unwrap().plan
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cha2hare-refresh-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    fn stub(dir: &std::path::Path, name: &str) {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        let body = "#!/bin/sh\ncase \"$1\" in\n  -version) echo \"ffmpeg version 9.1\";;\n  -filters) echo \" TSC ass           Render ASS subtitles\";;\nesac\n";
        std::fs::write(&path, body).unwrap();
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&path, permissions).unwrap();
    }

    // why: 包管理器装好且能用的工具不归本项目更新，抢到查找顺序前面反而会换掉用户手里更好的那份。
    #[test]
    fn leaves_healthy_tools_that_come_from_elsewhere_alone() {
        assert!(from_elsewhere(&status(
            true,
            Some(Origin::SearchPath),
            Some("9.1"),
            None
        )));
        assert!(!from_elsewhere(&status(
            true,
            Some(Origin::Managed),
            Some("6.0"),
            None
        )));
        assert!(!from_elsewhere(&status(
            true,
            Some(Origin::SearchPath),
            Some("6.0"),
            Some("请升级")
        )));
        assert!(!from_elsewhere(&status(false, None, None, Some("未安装"))));
    }

    // why: 同版重装只是白下几百MB，比解析结果新的托管副本也不该被降级。
    #[test]
    fn refreshes_only_when_the_managed_copy_lags() {
        let plan = plan(Tool::Ffmpeg);
        let current = plan.version.clone();
        assert!(!behind(
            &status(true, Some(Origin::Managed), Some(&current), None),
            &plan
        ));
        assert!(behind(
            &status(true, Some(Origin::Managed), Some("1.0"), None),
            &plan
        ));
        assert!(!behind(
            &status(true, Some(Origin::Managed), Some("999.0"), None),
            &plan
        ));
        assert!(behind(
            &status(true, Some(Origin::Managed), None, None),
            &plan
        ));
        assert!(behind(&status(false, None, None, Some("未安装")), &plan));
    }

    // why: 显式路径是用户自己指定的那份，更新既不查询上游也不覆盖它。
    #[test]
    fn skips_refresh_for_an_explicitly_pinned_tool() {
        let spec = Spec::default().with_override(Tool::YtDlp, "/nonexistent/yt-dlp");
        let mut phases = Vec::new();
        let outcome = refresh_tool(
            &spec,
            &Requirement::default(),
            Tool::YtDlp,
            &mut |progress| phases.push(progress),
        )
        .unwrap();
        assert!(outcome.is_none());
        assert!(phases.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn keeps_a_managed_copy_that_matches_the_manifest() {
        let plan = plan(Tool::Ffmpeg);
        let version = plan.version().unwrap();
        let root = scratch("managed-current");
        let dir = layout::version_dir(&root, Tool::Ffmpeg, &version, Target::host());
        std::fs::create_dir_all(&dir).unwrap();
        stub(&dir, "ffmpeg");
        locate::write_current(&root.join("ffmpeg"), &version).unwrap();
        let spec = Spec::default()
            .with_root(Some(root.clone()))
            .with_search_path(Some(std::ffi::OsString::new()));
        let mut phases = Vec::new();
        let outcome = refresh_tool(
            &spec,
            &Requirement::default(),
            Tool::Ffmpeg,
            &mut |progress| phases.push(progress),
        )
        .unwrap();
        assert!(outcome.is_none());
        assert!(phases.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn keeps_tools_placed_beside_the_program() {
        let beside = scratch("beside-tools");
        for tool in Tool::ALL {
            stub(&beside, &tool.executable(false));
        }
        let root = scratch("beside-root");
        let spec = Spec::default()
            .with_root(Some(root.clone()))
            .with_beside(Some(beside.clone()))
            .with_search_path(Some(std::ffi::OsString::new()));
        let mut phases = Vec::new();
        let (chain, installed) =
            super::ensure_with(&spec, &Requirement::default(), &mut |progress| {
                phases.push(progress)
            })
            .unwrap();
        assert!(installed.is_empty());
        assert_eq!(phases.len(), 1);
        assert_eq!(chain.path(Tool::Ffmpeg).unwrap(), beside.join("ffmpeg"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn skips_installing_a_tool_placed_beside_the_program() {
        let beside = scratch("beside-single");
        stub(&beside, "ffmpeg");
        let root = scratch("beside-single-root");
        let spec = Spec::default()
            .with_root(Some(root.clone()))
            .with_beside(Some(beside));
        let mut phases = Vec::new();
        let outcome =
            super::install_tool(&spec, Tool::Ffmpeg, &mut |progress| phases.push(progress))
                .unwrap();
        assert!(outcome.is_none());
        assert!(phases.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn leaves_a_tool_placed_beside_the_program_alone() {
        let beside = scratch("beside-refresh");
        stub(&beside, "ffmpeg");
        let root = scratch("beside-refresh-root");
        let spec = Spec::default()
            .with_root(Some(root.clone()))
            .with_beside(Some(beside))
            .with_search_path(Some(std::ffi::OsString::new()));
        let mut phases = Vec::new();
        let outcome = super::refresh_tool(
            &spec,
            &Requirement::default(),
            Tool::Ffmpeg,
            &mut |progress| phases.push(progress),
        )
        .unwrap();
        assert!(outcome.is_none());
        assert!(phases.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn leaves_a_healthy_tool_on_the_search_path_alone() {
        let root = scratch("external-root");
        let bin = scratch("external-bin");
        stub(&bin, "ffmpeg");
        let spec = Spec::default()
            .with_root(Some(root.clone()))
            .with_search_path(Some(bin.clone().into_os_string()));
        let mut phases = Vec::new();
        let outcome = refresh_tool(
            &spec,
            &Requirement::default(),
            Tool::Ffmpeg,
            &mut |progress| phases.push(progress),
        )
        .unwrap();
        assert!(outcome.is_none());
        assert!(phases.is_empty());
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&bin);
    }
}
