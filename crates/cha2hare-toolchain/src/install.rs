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
use crate::locate::write_current;
use crate::tool::Tool;
use crate::toolchain::{Spec, ToolPath, Toolchain};
use crate::{Origin, locate};
use manifest::Resolution;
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

/// why: 只有缺工具且策略允许时才下载，两个条件分开判断，避免覆盖用户指定的路径。
pub fn ensure(
    spec: &Spec,
    progress: &mut dyn FnMut(Progress),
) -> Result<(Toolchain, Vec<Installed>)> {
    ensure_with(spec, &Requirement::default(), progress)
}

/// why: 过旧的托管版本要能靠重装换掉，只看有没有装过会让`--install-tools`升不动版本。
pub fn ensure_with(
    spec: &Spec,
    requirement: &Requirement,
    progress: &mut dyn FnMut(Progress),
) -> Result<(Toolchain, Vec<Installed>)> {
    let root = layout::root_or_default(spec.root.clone())?;
    progress(Progress::Resolving);
    let mut installed = Vec::new();
    for tool in Tool::ALL {
        if spec.overrides.contains_key(&tool) {
            continue;
        }
        let locator = locate::Locator::new(Some(root.clone()));
        let Some(path) = locator.managed_path(tool) else {
            let resolution = manifest::resolve(tool, crate::target::Target::host())?;
            installed.push(install_entry(&root, &resolution, progress)?);
            continue;
        };
        if !stale(&path, tool, requirement) {
            continue;
        }
        let resolution = manifest::resolve(tool, crate::target::Target::host())?;
        installed.push(install_entry(&root, &resolution, progress)?);
    }
    let chain = Toolchain::resolve(spec)?;
    Ok((chain, installed))
}

// why: 判定要沿用与自检相同的规则，重装的触发条件才不会与红绿灯说的不一致。
fn stale(path: &std::path::Path, tool: Tool, requirement: &Requirement) -> bool {
    match Capability::inspect(path, tool) {
        Ok(capability) => capability.enforce(requirement, tool).is_err(),
        Err(_) => true,
    }
}

/// why: ffmpeg与ffprobe来自同一构建，装其中一个时顺手补齐另一个，否则探针会去系统里找不同版本。
pub fn install_tool(
    root: &std::path::Path,
    tool: Tool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Installed> {
    let target = crate::target::Target::host();
    let resolution = manifest::resolve(tool, target)?;
    install_entry(root, &resolution, progress)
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

/// why: 安装完成后的路径要能被同一进程后续调用直接用上，不必再走一次查找。
pub fn into_tool_path(installed: &Installed) -> ToolPath {
    ToolPath::new(installed.path.clone(), Origin::Managed)
}
