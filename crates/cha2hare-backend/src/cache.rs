//! why: 表情图标按需下载并落盘，缓存目录由调用方在启动时给定，渲染中途不再回头问用户路径。
use crate::error::{Error, Result};
use std::io::Read;
use std::path::{Path, PathBuf};

// why: 单张表情图标正常不到100KB，给一个上限避免异常响应把整个缓存目录写满。
const MAX_BYTES: usize = 4 * 1024 * 1024;

const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// why: 取图要能替换成假实现，测试才不必联网，失败分支也能确定地覆盖。
pub trait Fetcher {
    fn fetch(&self, url: &str) -> Result<Vec<u8>>;
}

/// why: 表情图标来自公开CDN，只需GET与超时，不引入cookie与重定向策略。
#[derive(Debug, Clone, Copy, Default)]
pub struct Http;

impl Fetcher for Http {
    fn fetch(&self, url: &str) -> Result<Vec<u8>> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .build()
            .into();
        let mut response = agent
            .get(url)
            .header("User-Agent", &user_agent())
            .call()
            .map_err(|err| Error::Emoji {
                id: url.to_owned(),
                detail: err.to_string(),
            })?;
        let mut body = Vec::new();
        let mut reader = response.body_mut().as_reader().take(MAX_BYTES as u64 + 1);
        reader.read_to_end(&mut body).map_err(|err| Error::Emoji {
            id: url.to_owned(),
            detail: err.to_string(),
        })?;
        if body.len() > MAX_BYTES {
            return Err(Error::Emoji {
                id: url.to_owned(),
                detail: format!("图标超过 {MAX_BYTES} 字节上限"),
            });
        }
        Ok(body)
    }
}

fn user_agent() -> String {
    format!("cha2hare/{}", env!("CARGO_PKG_VERSION"))
}

// why: CDN偶发连接重置，一次重试就能过，不该让整份抓取因为单张图作废。
fn attempt(fetcher: &dyn Fetcher, url: &str) -> Result<Vec<u8>> {
    const ATTEMPTS: usize = 2;
    let mut last = None;
    for _ in 0..ATTEMPTS {
        match fetcher.fetch(url) {
            Ok(bytes) => return Ok(bytes),
            Err(err) => last = Some(err),
        }
    }
    Err(last.unwrap_or_else(|| Error::Emoji {
        id: url.to_owned(),
        detail: String::from("取图没有执行"),
    }))
}

/// why: 图标以内容嗅探方式读取，因此缓存文件不必按扩展名区分格式，名字只承担唯一性。
#[derive(Debug, Clone)]
pub struct Cache {
    root: PathBuf,
}

impl Cache {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// why: 没给缓存目录时退回用户数据目录，环境变量优先，测试与便携场景可以整体挪走。
    pub fn default_root() -> Option<PathBuf> {
        if let Some(dir) = std::env::var_os("CHA2HARE_CACHE_DIR") {
            return Some(PathBuf::from(dir));
        }
        dirs::data_local_dir().map(|base| base.join("cha2hare").join("cache"))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn icons_dir(&self) -> PathBuf {
        self.root.join("emoji")
    }

    /// why: id带斜杠与Unicode，直接拼路径会逃出缓存目录，用内容哈希做文件名才稳定且安全。
    pub fn icon(&self, id: &str) -> PathBuf {
        self.icons_dir().join(file_name(id))
    }

    pub fn get(&self, id: &str) -> Option<PathBuf> {
        let path = self.icon(id);
        path.is_file().then_some(path)
    }

    /// why: 先写临时文件再改名，下载中途失败不会留下半张图被当成已缓存。
    pub fn store(&self, id: &str, bytes: &[u8]) -> Result<PathBuf> {
        let path = self.icon(id);
        let dir = self.icons_dir();
        std::fs::create_dir_all(&dir).map_err(|err| Error::io(&dir, err))?;
        let staged = dir.join(format!("{}.part", file_name(id)));
        std::fs::write(&staged, bytes).map_err(|err| Error::io(&staged, err))?;
        std::fs::rename(&staged, &path).map_err(|err| Error::io(&path, err))?;
        Ok(path)
    }

    /// why: 命中缓存就不再发请求，缺图时才下载一次并落盘，后续渲染直接复用。
    pub fn ensure(&self, id: &str, url: &str, fetcher: &dyn Fetcher) -> Result<PathBuf> {
        if let Some(path) = self.get(id) {
            return Ok(path);
        }
        let bytes = attempt(fetcher, url)?;
        self.store(id, &bytes)
    }

    /// why: 取图失败要把表情id报出去，只有URL时调用方无法定位是哪个表情缺了。
    pub fn require(&self, id: &str, url: &str, fetcher: &dyn Fetcher) -> Result<PathBuf> {
        self.ensure(id, url, fetcher).map_err(|err| match err {
            Error::Emoji { detail, .. } => Error::Emoji {
                id: id.to_owned(),
                detail,
            },
            other => Error::Emoji {
                id: id.to_owned(),
                detail: other.to_string(),
            },
        })
    }
}

fn file_name(id: &str) -> String {
    format!("{:016x}-{}.img", hash(id), stem(id))
}

// why: 文件名带一段可读前缀，翻缓存目录时能认出是哪张表情，哈希负责唯一性。
fn stem(id: &str) -> String {
    let mut stem: String = id
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .take(16)
        .collect();
    if stem.is_empty() {
        stem.push_str("emoji");
    }
    stem
}

// why: 只为文件名取一个稳定短哈希，标准库没有稳定哈希算法，FNV-1a足够且不引入依赖。
fn hash(text: &str) -> u64 {
    let mut value: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        value ^= u64::from(*byte);
        value = value.wrapping_mul(0x0000_0100_0000_01b3);
    }
    value
}

#[cfg(test)]
mod tests {
    use super::{Cache, Fetcher};
    use crate::error::{Error, Result};
    use std::cell::Cell;

    struct Fake {
        bytes: Vec<u8>,
        calls: Cell<usize>,
        fail: bool,
    }

    impl Fake {
        fn ok(bytes: &[u8]) -> Self {
            Self {
                bytes: bytes.to_vec(),
                calls: Cell::new(0),
                fail: false,
            }
        }

        fn broken() -> Self {
            Self {
                bytes: Vec::new(),
                calls: Cell::new(0),
                fail: true,
            }
        }
    }

    impl Fetcher for Fake {
        fn fetch(&self, url: &str) -> Result<Vec<u8>> {
            self.calls.set(self.calls.get() + 1);
            if self.fail {
                return Err(Error::Emoji {
                    id: url.to_owned(),
                    detail: String::from("测试故意失败"),
                });
            }
            Ok(self.bytes.clone())
        }
    }

    fn scratch(name: &str) -> Cache {
        let dir =
            std::env::temp_dir().join(format!("cha2hare-cache-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Cache::new(dir)
    }

    #[test]
    fn misses_before_anything_is_stored() {
        let cache = scratch("miss");
        assert!(cache.get("smile").is_none());
    }

    #[test]
    fn stores_and_then_hits() {
        let cache = scratch("store");
        let path = cache.store("smile", b"bytes").unwrap();
        assert!(path.is_file());
        assert_eq!(cache.get("smile"), Some(path));
    }

    #[test]
    fn keeps_ids_with_slashes_inside_the_cache_directory() {
        let cache = scratch("slash");
        let path = cache.icon("UCtUPMdTy_lRonu43mjOg3vg/TGoXaq3eHdqys8IP5YL0sQk");
        assert_eq!(path.parent(), Some(cache.icons_dir().as_path()));
        let name = path.file_name().and_then(|name| name.to_str()).unwrap();
        assert!(!name.contains('/'), "{name}");
    }

    #[test]
    fn gives_distinct_names_to_distinct_ids() {
        let cache = scratch("distinct");
        assert_ne!(cache.icon("a/b"), cache.icon("a_b"));
        assert_ne!(cache.icon("✨"), cache.icon("💤"));
        assert_eq!(cache.icon("same"), cache.icon("same"));
    }

    #[test]
    fn ensure_downloads_once_then_serves_from_cache() {
        let cache = scratch("ensure");
        let fake = Fake::ok(b"image-bytes");
        let first = cache
            .ensure("smile", "https://example.invalid/a.png", &fake)
            .unwrap();
        assert_eq!(fake.calls.get(), 1);
        let second = cache
            .ensure("smile", "https://example.invalid/a.png", &fake)
            .unwrap();
        assert_eq!(fake.calls.get(), 1);
        assert_eq!(first, second);
        assert_eq!(std::fs::read(&first).unwrap(), b"image-bytes");
    }

    #[test]
    fn ensure_leaves_no_partial_file_on_failure() {
        let cache = scratch("partial");
        let fake = Fake::broken();
        assert!(
            cache
                .ensure("smile", "https://example.invalid/a.png", &fake)
                .is_err()
        );
        assert!(cache.get("smile").is_none());
        assert!(!cache.icons_dir().join("smile.part").exists());
    }

    #[test]
    fn required_fetch_reports_the_emoji_id_not_the_url() {
        let cache = scratch("required");
        let fake = Fake::broken();
        let err = cache
            .require("smile", "https://example.invalid/a.png", &fake)
            .unwrap_err();
        let text = format!("{err}");
        assert!(text.contains("smile"), "{text}");
        assert!(!text.contains("https://example.invalid/a.png"), "{text}");
    }
}
