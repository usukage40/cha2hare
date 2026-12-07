//! why: yt-dlp的版本随YouTube改版频繁更新，内置表很快过期，这里从上游直接问最新稳定版。

use crate::error::{Error, Result};
use crate::target::{Arch, Os, Target};
use crate::version::Version;
use std::time::Duration;
use ureq::ResponseExt;

const RELEASE_ROOT: &str = "https://github.com/yt-dlp/yt-dlp/releases";

const LATEST: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest";

const SUMS_FILE: &str = "SHA2-256SUMS";

const TIMEOUT: Duration = Duration::from_secs(30);

/// why: 上游把校验值按版本号发布，拿到版本与哈希才算一次完整的解析。
#[derive(Debug, Clone)]
pub struct Release {
    pub version: Version,
    pub url: String,
    pub sha256: String,
}

/// why: 各平台的产物名由上游固定，只随平台与架构变化，集中在这里避免调用处各拼一遍。
pub fn asset(target: Target) -> &'static str {
    match (target.os, target.arch) {
        (Os::MacOs, _) => "yt-dlp_macos",
        (Os::Windows, Arch::Arm64) => "yt-dlp_arm64.exe",
        (Os::Windows, Arch::X64) => "yt-dlp.exe",
        (Os::Linux, Arch::Arm64) => "yt-dlp_linux_aarch64",
        (Os::Linux, Arch::X64) => "yt-dlp_linux",
    }
}

/// why: 联网失败不能让整个安装停摆，调用方据此退回内置表并如实说明用的是哪一份。
pub fn latest(target: Target) -> Result<Release> {
    let version = latest_version()?;
    let tag = version.to_string();
    let sums = fetch_text(&format!("{RELEASE_ROOT}/download/{tag}/{SUMS_FILE}"))?;
    let name = asset(target);
    let sha256 = find_sum(&sums, name).ok_or_else(|| Error::Download {
        url: format!("{RELEASE_ROOT}/download/{tag}/{SUMS_FILE}"),
        detail: format!("校验清单里没有 {name}"),
    })?;
    Ok(Release {
        version,
        url: format!("{RELEASE_ROOT}/download/{tag}/{name}"),
        sha256,
    })
}

// why: releases/latest会重定向到当前稳定版标签，从最终地址里取出版本号，不依赖额外接口。
fn latest_version() -> Result<Version> {
    let agent = agent()?;
    let response = agent.get(LATEST).call().map_err(|err| Error::Download {
        url: String::from(LATEST),
        detail: err.to_string(),
    })?;
    let final_uri = response
        .get_uri()
        .path()
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_owned();
    Version::parse(&final_uri).ok_or_else(|| Error::Download {
        url: String::from(LATEST),
        detail: format!("未能从 {final_uri} 解析出版本号"),
    })
}

fn fetch_text(url: &str) -> Result<String> {
    let agent = agent()?;
    let mut response = agent.get(url).call().map_err(|err| Error::Download {
        url: url.to_owned(),
        detail: err.to_string(),
    })?;
    response
        .body_mut()
        .read_to_string()
        .map_err(|err| Error::Download {
            url: url.to_owned(),
            detail: err.to_string(),
        })
}

// why: 校验清单是`哈希 文件名`两列，按文件名精确匹配，避免前缀相似的名字串号。
fn find_sum(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?;
        (file == name && hash.len() == 64).then(|| String::from(hash))
    })
}

// why: 与下载走同一套代理来源，用户挂梯子时解析与下载才不会一半通一半不通。
fn agent() -> Result<ureq::Agent> {
    Ok(ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .proxy(ureq::Proxy::try_from_env())
        .build()
        .into())
}

/// why: 解析结果要能落到下载用的条目上，字段以拥有的字符串承载上游返回值。
pub fn matches(version: &str, sha256: &str) -> bool {
    Version::parse(version).is_some() && sha256.len() == 64
}

#[cfg(test)]
mod tests {
    use super::{asset, find_sum};
    use crate::target::{Arch, Os, Target};

    fn target(os: Os, arch: Arch) -> Target {
        Target { os, arch }
    }

    #[test]
    fn maps_each_platform_to_its_upstream_asset() {
        assert_eq!(asset(target(Os::MacOs, Arch::Arm64)), "yt-dlp_macos");
        assert_eq!(asset(target(Os::MacOs, Arch::X64)), "yt-dlp_macos");
        assert_eq!(asset(target(Os::Linux, Arch::X64)), "yt-dlp_linux");
        assert_eq!(
            asset(target(Os::Linux, Arch::Arm64)),
            "yt-dlp_linux_aarch64"
        );
        assert_eq!(asset(target(Os::Windows, Arch::X64)), "yt-dlp.exe");
        assert_eq!(asset(target(Os::Windows, Arch::Arm64)), "yt-dlp_arm64.exe");
    }

    // why: 实测清单里`yt-dlp_linux`与`yt-dlp_linux.zip`同页出现，按前缀取会串号。
    #[test]
    fn picks_the_sum_by_exact_file_name() {
        let plain = "a".repeat(64);
        let zip = "b".repeat(64);
        let native = "c".repeat(64);
        let sums = format!("{plain}  yt-dlp\n{zip}  yt-dlp_linux.zip\n{native}  yt-dlp_linux\n");
        assert_eq!(
            find_sum(&sums, "yt-dlp_linux").as_deref(),
            Some(native.as_str())
        );
        assert_eq!(find_sum(&sums, "yt-dlp_macos"), None);
    }

    #[test]
    fn ignores_lines_without_a_valid_hash() {
        assert_eq!(find_sum("short  yt-dlp_macos\n", "yt-dlp_macos"), None);
        assert_eq!(find_sum("", "yt-dlp_macos"), None);
    }

    #[test]
    fn accepts_only_well_formed_releases() {
        assert!(super::matches("2026.12.06", &"a".repeat(64)));
        assert!(!super::matches("not-a-version", &"a".repeat(64)));
        assert!(!super::matches("2026.12.06", "abc"));
    }
}
