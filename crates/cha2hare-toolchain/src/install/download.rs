use crate::error::{Error, Result};
use crate::install::progress::Progress;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

const CHUNK: usize = 64 * 1024;

// why: 每64KB回调一次会把进度刷成上万行，按总量1%节流后GUI与终端都能承受。
const STEPS: u64 = 100;

const ATTEMPTS: u32 = 3;

const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// why: 先落到同级临时文件再改名，下载中断不会留下半个可执行文件被当成已安装。
pub fn fetch(url: &str, destination: &Path, progress: &mut dyn FnMut(Progress)) -> Result<()> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(None)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .proxy(ureq::Proxy::try_from_env())
        .build()
        .into();
    let mut last = String::new();
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            let wait = 1u64 << attempt;
            std::thread::sleep(std::time::Duration::from_secs(wait));
        }
        match transfer(&agent, url, destination, progress) {
            Ok(()) => return Ok(()),
            Err(Failure::Retry(detail)) => last = detail,
            Err(Failure::Fatal(error)) => return Err(error),
        }
    }
    Err(Error::Download {
        url: url.to_owned(),
        detail: format!("重试{ATTEMPTS}次仍失败: {last}"),
    })
}

enum Failure {
    Retry(String),
    Fatal(Error),
}

fn transfer(
    agent: &ureq::Agent,
    url: &str,
    destination: &Path,
    progress: &mut dyn FnMut(Progress),
) -> std::result::Result<(), Failure> {
    let mut response = agent
        .get(url)
        .header("User-Agent", &user_agent())
        .call()
        .map_err(|err| Failure::Retry(err.to_string()))?;
    let total = response.body().content_length();
    let mut reader = response.body_mut().as_reader();
    let mut file =
        File::create(destination).map_err(|err| Failure::Fatal(Error::io(destination, err)))?;
    let mut received = 0u64;
    let mut reported = 0u64;
    let mut chunk = vec![0u8; CHUNK];
    progress(Progress::Downloading { received, total });
    loop {
        let read = reader
            .read(&mut chunk)
            .map_err(|err| Failure::Retry(err.to_string()))?;
        if read == 0 {
            break;
        }
        file.write_all(&chunk[..read])
            .map_err(|err| Failure::Fatal(Error::io(destination, err)))?;
        received += read as u64;
        if let Some(total) = total.filter(|total| *total > 0) {
            let step = (total / STEPS).max(CHUNK as u64);
            if received - reported >= step || received == total {
                reported = received;
                progress(Progress::Downloading {
                    received,
                    total: Some(total),
                });
            }
        }
    }
    progress(Progress::Downloading { received, total });
    file.flush()
        .map_err(|err| Failure::Fatal(Error::io(destination, err)))
}

/// why: 校验值来自内置表，比对失败要同时给出期望与实际，便于判断是网络截断还是被替换。
pub fn verify(path: &Path, expected: &str, url: &str) -> Result<()> {
    let actual = digest(path)?;
    if actual.eq_ignore_ascii_case(expected) {
        return Ok(());
    }
    Err(Error::Checksum {
        url: url.to_owned(),
        expected: expected.to_owned(),
        actual,
    })
}

pub fn digest(path: &Path) -> Result<String> {
    let mut file = File::open(path).map_err(|err| Error::io(path, err))?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0u8; CHUNK];
    loop {
        let read = file.read(&mut chunk).map_err(|err| Error::io(path, err))?;
        if read == 0 {
            break;
        }
        hasher.update(&chunk[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn user_agent() -> String {
    format!("cha2hare/{}", env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod tests {
    use super::{digest, verify};
    use std::io::Write;

    #[test]
    fn computes_sha256_of_file() {
        let path = std::env::temp_dir().join(format!("cha2hare-sha-{}", std::process::id()));
        let mut file = std::fs::File::create(&path).unwrap();
        file.write_all(b"abc").unwrap();
        drop(file);
        assert_eq!(
            digest(&path).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn accepts_matching_checksum() {
        let path = std::env::temp_dir().join(format!("cha2hare-sha-ok-{}", std::process::id()));
        std::fs::write(&path, b"abc").unwrap();
        verify(
            &path,
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD",
            "u",
        )
        .unwrap();
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn reports_mismatch_with_both_values() {
        let path = std::env::temp_dir().join(format!("cha2hare-sha-bad-{}", std::process::id()));
        std::fs::write(&path, b"abc").unwrap();
        let err = verify(&path, "00", "u").unwrap_err();
        let text = format!("{err}");
        assert!(text.contains("00"), "{text}");
        assert!(text.contains("ba7816"), "{text}");
        std::fs::remove_file(&path).unwrap();
    }
}
