use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::cover::{CoverError, DEFAULT_COVER_LIMIT_BYTES};

const THUMB_EXT: &str = "jpg";
const PART_EXT: &str = "part";

/// 封面缩略图缓存目录：文件名是 URL 的 128 位确定性哈希，按最近访问时间做 LRU 清理。
#[derive(Clone, Debug)]
pub struct CoverStore {
    root: PathBuf,
    limit_bytes: u64,
}

impl CoverStore {
    pub fn new(root: impl Into<PathBuf>, limit_bytes: u64) -> Self {
        Self {
            root: root.into(),
            limit_bytes,
        }
    }

    /// 使用平台的用户缓存目录。
    pub fn open_default() -> Result<Self, CoverError> {
        let base = crate::app_dirs::cache_dir().map_err(CoverError::Io)?;
        let store = Self::new(base.join("covers"), DEFAULT_COVER_LIMIT_BYTES);
        store.ensure_dir()?;
        Ok(store)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn limit_bytes(&self) -> u64 {
        self.limit_bytes
    }

    pub fn ensure_dir(&self) -> Result<(), CoverError> {
        fs::create_dir_all(&self.root)?;
        Ok(())
    }

    /// URL 的不透明哈希文件名（不含扩展名），不暴露原始地址。
    pub fn file_name(url: &str) -> String {
        stable_url_hash(url)
    }

    pub fn path_for(&self, url: &str) -> PathBuf {
        self.root
            .join(format!("{}.{THUMB_EXT}", Self::file_name(url)))
    }

    fn part_path(&self, url: &str) -> PathBuf {
        self.root
            .join(format!("{}.{PART_EXT}", Self::file_name(url)))
    }

    /// 读取已缓存缩略图；命中时刷新访问时间供 LRU 使用。
    pub fn read_cached(&self, url: &str) -> Option<Vec<u8>> {
        let path = self.path_for(url);
        let bytes = fs::read(&path).ok()?;
        touch_file(&path);
        Some(bytes)
    }

    /// 原子写入缩略图（`.part` -> 正式文件），返回正式文件路径。
    pub fn write_cached(&self, url: &str, thumbnail: &[u8]) -> Result<PathBuf, CoverError> {
        self.ensure_dir()?;
        let part = self.part_path(url);
        let path = self.path_for(url);
        fs::write(&part, thumbnail)?;
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
        fs::rename(&part, &path)?;
        touch_file(&path);
        Ok(path)
    }

    /// 超过上限时按修改时间从最旧开始删除，返回清理后的总字节数。
    pub fn prune(&self) -> Result<u64, CoverError> {
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(err) => return Err(err.into()),
        };
        let mut files: Vec<(PathBuf, SystemTime, u64)> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !is_thumbnail_path(&path) || !entry.file_type().is_ok_and(|ft| ft.is_file()) {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            files.push((path, modified, meta.len()));
        }
        let mut total: u64 = files.iter().map(|(_, _, size)| *size).sum();
        if total <= self.limit_bytes {
            return Ok(total);
        }
        files.sort_by_key(|(_, modified, _)| *modified);
        for (path, _, size) in files {
            if total <= self.limit_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(size);
            }
        }
        Ok(total)
    }
}

fn is_thumbnail_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(THUMB_EXT))
}

fn touch_file(path: &Path) {
    if let Ok(file) = File::options().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

/// 128 位确定性哈希（两路 FNV-1a），避免把封面 URL 直接暴露为文件名。
fn stable_url_hash(url: &str) -> String {
    const PRIME: u64 = 0x100000001b3;
    let bytes = url.as_bytes();
    let mut h1: u64 = 0xcbf29ce484222325;
    for byte in bytes {
        h1 ^= u64::from(*byte);
        h1 = h1.wrapping_mul(PRIME);
    }
    let mut h2: u64 = 0x84222325cbf29ce4;
    for byte in bytes.iter().rev() {
        h2 ^= u64::from(*byte).wrapping_add(0x9e3779b97f4a7c15);
        h2 = h2.wrapping_mul(PRIME);
    }
    format!("{h1:016x}{h2:016x}")
}
