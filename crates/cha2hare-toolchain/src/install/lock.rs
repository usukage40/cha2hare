use crate::error::{Error, Result};
use crate::tool::Tool;
use std::path::{Path, PathBuf};

/// why: 两个进程同时装同一个工具会互相覆盖，用原子创建锁文件让后到者直接失败而不是半装。
#[derive(Debug)]
pub struct Lock {
    path: PathBuf,
}

impl Lock {
    pub fn acquire(root: &Path, tool: Tool) -> Result<Self> {
        let dir = root.join(tool.binary());
        std::fs::create_dir_all(&dir).map_err(|err| Error::io(&dir, err))?;
        let path = dir.join(".install.lock");
        if path.exists() && stale(&path) {
            let _ = std::fs::remove_file(&path);
        }
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|err| match err.kind() {
                std::io::ErrorKind::AlreadyExists => Error::Locked { path: path.clone() },
                _ => Error::io(&path, err),
            })?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

// why: 进程被强杀时锁文件会留下，超过一小时的锁按陈旧处理，避免永久卡死。
fn stale(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return true;
    };
    let Ok(modified) = metadata.modified() else {
        return true;
    };
    modified
        .elapsed()
        .map(|age| age.as_secs() > 3600)
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::Lock;
    use crate::tool::Tool;

    #[test]
    fn blocks_second_install() {
        let root = std::env::temp_dir().join(format!("cha2hare-lock-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let first = Lock::acquire(&root, Tool::Ffmpeg).unwrap();
        let path = first.path().to_path_buf();
        assert!(path.exists());
        let err = Lock::acquire(&root, Tool::Ffmpeg).unwrap_err();
        assert!(format!("{err}").contains("占用"), "{err}");
        drop(first);
        assert!(!path.exists());
        assert!(Lock::acquire(&root, Tool::Ffmpeg).is_ok());
    }

    #[test]
    fn releases_lock_on_drop() {
        let root = std::env::temp_dir().join(format!("cha2hare-lock-drop-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        {
            let _lock = Lock::acquire(&root, Tool::Node).unwrap();
        }
        assert!(Lock::acquire(&root, Tool::Node).is_ok());
    }
}
