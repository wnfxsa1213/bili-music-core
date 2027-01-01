//! 静默暂存与失败退避：下载校验通过后写暂存标记，退出程序时交给替换脚本（下次启动生效）。
//!
//! Windows 在 `%LOCALAPPDATA%\bili-music-core\update` 中保存以下文件：
//! - `bili-music-core-update-<版本>.exe`：已校验的更新包；
//! - `pending-update.txt`：版本与已校验的 SHA-256；
//! - `update-failed.txt`：失败过的版本，避免每次启动重复下载。

use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

#[cfg(not(target_os = "linux"))]
use super::install;
use super::{UpdateError, Version, encode_hex, is_sha256_hex};

pub const PENDING_FILE: &str = "pending-update.txt";
pub const FAILED_FILE: &str = "update-failed.txt";
/// 标记文件合理上限，超过视为损坏。
const MARKER_MAX_BYTES: u64 = 256;

/// 已暂存的更新：版本号与已校验的摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Staged {
    pub version: String,
    pub sha256: String,
}

/// 可交给替换脚本的已校验暂存包。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchPlan {
    pub staged: Staged,
    pub exe: PathBuf,
}

/// 暂存包属于可清理缓存。Linux 使用独立的已签名清单。
pub fn update_dir() -> Result<PathBuf, UpdateError> {
    let base = crate::app_dirs::cache_dir().map_err(UpdateError::Staging)?;
    Ok(base.join("update"))
}

fn canonical_version(text: &str) -> String {
    match Version::parse(text) {
        Some(v) => format!("{}.{}.{}", v.major, v.minor, v.patch),
        None => text.trim().to_string(),
    }
}

/// 暂存更新包路径，由版本号推导；非法版本返回 None。
pub fn staged_exe_path(dir: &Path, version: &str) -> Option<PathBuf> {
    let v = Version::parse(version)?;
    Some(dir.join(super::download::staged_file_name(&v)))
}

/// 流式计算文件 SHA-256（小写十六进制）。
pub fn file_sha256(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buf).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Some(encode_hex(&hasher.finalize()))
}

/// 写入暂存标记（第一行版本，第二行摘要）。
pub fn write_staged(dir: &Path, version: &str, sha256: &str) -> Result<(), UpdateError> {
    if Version::parse(version).is_none() {
        return Err(UpdateError::Staging(format!("版本号非法：{version}")));
    }
    if !is_sha256_hex(sha256) {
        return Err(UpdateError::Staging("摘要格式非法".to_string()));
    }
    std::fs::create_dir_all(dir)
        .map_err(|e| UpdateError::Staging(format!("创建更新目录失败：{e}")))?;
    let body = format!(
        "{}\n{}\n",
        version.trim(),
        sha256.trim().to_ascii_lowercase()
    );
    std::fs::write(dir.join(PENDING_FILE), body)
        .map_err(|e| UpdateError::Staging(format!("写入暂存标记失败：{e}")))
}

/// 读取暂存标记；不存在或格式非法返回 None。
pub fn read_staged(dir: &Path) -> Option<Staged> {
    let path = dir.join(PENDING_FILE);
    let meta = std::fs::metadata(&path).ok()?;
    if meta.len() > MARKER_MAX_BYTES {
        return None;
    }
    let text = std::fs::read_to_string(&path).ok()?;
    let mut lines = text.lines();
    let version = lines.next()?.trim();
    Version::parse(version)?;
    let sha256 = lines.next()?.trim().to_ascii_lowercase();
    if !is_sha256_hex(&sha256) {
        return None;
    }
    Some(Staged {
        version: canonical_version(version),
        sha256,
    })
}

/// 清除暂存标记。
pub fn clear_staged(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(PENDING_FILE));
}

/// 该版本是否已失败过（失败退避）。
pub fn failed_for(dir: &Path, version: &str) -> bool {
    let path = dir.join(FAILED_FILE);
    let Ok(meta) = std::fs::metadata(&path) else {
        return false;
    };
    if meta.len() > MARKER_MAX_BYTES {
        return false;
    }
    let Ok(text) = std::fs::read_to_string(&path) else {
        return false;
    };
    canonical_version(text.trim()) == canonical_version(version)
}

/// 记录失败版本。
pub fn mark_failed(dir: &Path, version: &str) -> Result<(), UpdateError> {
    std::fs::create_dir_all(dir)
        .map_err(|e| UpdateError::Staging(format!("创建更新目录失败：{e}")))?;
    std::fs::write(
        dir.join(FAILED_FILE),
        format!("{}\n", canonical_version(version)),
    )
    .map_err(|e| UpdateError::Staging(format!("写入失败记录失败：{e}")))
}

/// 清除失败记录。
pub fn clear_failed(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(FAILED_FILE));
}

/// 校验暂存包：标记存在、文件存在且重新计算的摘要一致；
/// 不一致时清掉失效标记与残包。
pub fn verify_staged(dir: &Path) -> Option<(Staged, PathBuf)> {
    let staged = read_staged(dir)?;
    let exe = staged_exe_path(dir, &staged.version)?;
    let actual = file_sha256(&exe)?;
    if !actual.eq_ignore_ascii_case(&staged.sha256) {
        clear_staged(dir);
        let _ = std::fs::remove_file(&exe);
        return None;
    }
    Some((staged, exe))
}

/// 下载更新包并完成二次校验后写入暂存标记。
///
/// 失败（含摘要不符、标记写入失败）会记录该版本失败，后续自动更新跳过该版本。
pub fn stage_update(
    dir: &Path,
    version: &Version,
    url: &str,
    sha256: &str,
    on_progress: impl FnMut(usize, Option<usize>),
) -> Result<PathBuf, UpdateError> {
    let version_text = format!("{}.{}.{}", version.major, version.minor, version.patch);
    if failed_for(dir, &version_text) {
        return Err(UpdateError::Staging(format!(
            "版本 {version_text} 曾更新失败，已跳过"
        )));
    }
    let path = match super::download::download_update(dir, version, url, sha256, on_progress) {
        Ok(path) => path,
        Err(err) => {
            let _ = mark_failed(dir, &version_text);
            return Err(err);
        }
    };
    if let Err(err) = finalize_staged(dir, &version_text, sha256, &path) {
        let _ = mark_failed(dir, &version_text);
        return Err(err);
    }
    Ok(path)
}

/// 暂存收尾：二次校验磁盘文件摘要 → 写标记 → 清除失败记录。
/// 校验或写标记失败时删除已下载文件。
pub(super) fn finalize_staged(
    dir: &Path,
    version: &str,
    sha256: &str,
    downloaded: &Path,
) -> Result<(), UpdateError> {
    let actual = file_sha256(downloaded)
        .ok_or_else(|| UpdateError::Staging("读取暂存更新包失败".to_string()))?;
    if !actual.eq_ignore_ascii_case(sha256.trim()) {
        let _ = std::fs::remove_file(downloaded);
        return Err(UpdateError::Staging(
            "暂存更新包二次校验失败".to_string(),
        ));
    }
    if let Err(err) = write_staged(dir, version, sha256) {
        let _ = std::fs::remove_file(downloaded);
        return Err(err);
    }
    clear_failed(dir);
    Ok(())
}

/// 取出可安装的暂存包：校验通过且不在失败退避名单内；
/// 失败退避的标记与残包会被清理。
pub fn take_verified_staged(dir: &Path) -> Option<LaunchPlan> {
    let (staged, exe) = verify_staged(dir)?;
    if failed_for(dir, &staged.version) {
        clear_staged(dir);
        let _ = std::fs::remove_file(&exe);
        return None;
    }
    Some(LaunchPlan { staged, exe })
}

/// 残留替换脚本最少保留时长：避开退出后立即重启时脚本仍在执行的窗口。
const REPLACER_SCRIPT_MIN_AGE: std::time::Duration = std::time::Duration::from_secs(300);

/// 清理历史退出替换脚本残留（`update-<pid>.cmd`）；不影响其他文件。
/// 只删足够旧的脚本，避免误删刚启动、可能仍在执行的替换脚本。
pub fn cleanup_replacer_scripts(dir: &Path) {
    cleanup_replacer_scripts_older_than(dir, REPLACER_SCRIPT_MIN_AGE);
}

pub(super) fn cleanup_replacer_scripts_older_than(dir: &Path, min_age: std::time::Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_script = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("update-") && name.ends_with(".cmd"));
        if !is_script {
            continue;
        }
        let old_enough = std::fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age >= min_age);
        if old_enough {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// 若暂存校验通过则启动替换脚本，返回是否已启动（调用方据此退出进程）。
///
/// 替换脚本只覆盖 exe、不自动重启；启动成功后清除暂存标记并记录该版本，
/// 避免替换失败旧版再次启动后重复循环；启动失败则记录失败并清理残包。
#[cfg(not(target_os = "linux"))]
pub fn launch_if_ready(dir: &Path) -> bool {
    let Some(plan) = take_verified_staged(dir) else {
        return false;
    };
    let Ok(target) = install::current_exe() else {
        return false;
    };
    if install::spawn_replacer(dir, &plan.exe, &target).is_err() {
        let _ = mark_failed(dir, &plan.staged.version);
        clear_staged(dir);
        let _ = std::fs::remove_file(&plan.exe);
        return false;
    }
    let _ = mark_failed(dir, &plan.staged.version);
    clear_staged(dir);
    true
}
