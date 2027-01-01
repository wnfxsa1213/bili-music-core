use std::fs;
use std::path::{Path, PathBuf};

use crate::cache::types::{CacheError, CacheKey};

const FINAL_EXT: &str = "m4s";
const PART_EXT: &str = "part";

/// 本地音频缓存目录：文件名使用 (bvid, cid) 的不透明哈希，防止路径穿越与目录暴露。
#[derive(Clone, Debug)]
pub struct CacheStore {
    root: PathBuf,
}

impl CacheStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// 使用平台的用户缓存目录。
    pub fn open_default() -> Result<Self, CacheError> {
        let base = crate::app_dirs::cache_dir().map_err(CacheError::Io)?;
        let store = Self::new(base.join("audio_cache"));
        store.ensure_dir()?;
        Ok(store)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn ensure_dir(&self) -> Result<(), CacheError> {
        fs::create_dir_all(&self.root)?;
        Ok(())
    }

    pub fn file_name(key: &CacheKey) -> Result<String, CacheError> {
        validate_key(key)?;
        Ok(stable_key_hash(key))
    }

    pub fn final_path(&self, key: &CacheKey) -> Result<PathBuf, CacheError> {
        Ok(self
            .root
            .join(format!("{}.{}", Self::file_name(key)?, FINAL_EXT)))
    }

    pub fn part_path(&self, key: &CacheKey) -> Result<PathBuf, CacheError> {
        Ok(self
            .root
            .join(format!("{}.{}", Self::file_name(key)?, PART_EXT)))
    }

    pub fn final_len(&self, key: &CacheKey) -> u64 {
        self.final_path(key)
            .ok()
            .and_then(|path| fs::metadata(path).ok())
            .map(|meta| meta.len())
            .unwrap_or(0)
    }

    pub fn part_len(&self, key: &CacheKey) -> u64 {
        self.part_path(key)
            .ok()
            .and_then(|path| fs::metadata(path).ok())
            .map(|meta| meta.len())
            .unwrap_or(0)
    }

    pub fn final_exists(&self, key: &CacheKey) -> bool {
        self.final_path(key).is_ok_and(|path| path.is_file())
    }

    /// 原子提交：将 `.part` 重命名为正式缓存文件；返回最终文件大小。
    pub fn commit_part(&self, key: &CacheKey) -> Result<u64, CacheError> {
        let part = self.part_path(key)?;
        let final_path = self.final_path(key)?;
        if final_path.exists() {
            let _ = fs::remove_file(&final_path);
        }
        fs::rename(&part, &final_path)?;
        let size = fs::metadata(&final_path).map(|m| m.len()).unwrap_or(0);
        Ok(size)
    }

    pub fn remove_entry(&self, key: &CacheKey) {
        if let Ok(path) = self.final_path(key) {
            let _ = fs::remove_file(path);
        }
        if let Ok(path) = self.part_path(key) {
            let _ = fs::remove_file(path);
        }
    }

    /// 清空缓存目录内由本应用管理的音频/临时文件（不递归删除其他文件）。
    pub fn clear(&self) -> Result<(), CacheError> {
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err.into()),
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let is_managed = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case(FINAL_EXT) || ext.eq_ignore_ascii_case(PART_EXT)
                });
            if is_managed && entry.file_type().is_ok_and(|ft| ft.is_file()) {
                let _ = fs::remove_file(path);
            }
        }
        Ok(())
    }
}

fn validate_key(key: &CacheKey) -> Result<(), CacheError> {
    let bvid = &key.bvid;
    if bvid.is_empty()
        || bvid.len() > 64
        || !bvid
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(CacheError::InvalidKey(format!("bvid 非法: {bvid}")));
    }
    if key.cid <= 0 {
        return Err(CacheError::InvalidKey("cid 必须大于 0".to_string()));
    }
    Ok(())
}

/// 128 位确定性哈希（两路 FNV-1a），避免把 bvid/cid 直接暴露为文件名。
fn stable_key_hash(key: &CacheKey) -> String {
    const PRIME: u64 = 0x100000001b3;
    let material = format!("{}:{}", key.bvid, key.cid);
    let bytes = material.as_bytes();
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
