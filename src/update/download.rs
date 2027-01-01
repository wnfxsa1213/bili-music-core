//! 更新包下载：镜像优先、流式写盘、增量 SHA-256，校验后落盘。
//!
//! 生产入口只接受 HTTPS（镜像前缀与 GitHub 规范地址均为 HTTPS）；
//! 单测通过内部候选列表入口访问本机 loopback HTTP 服务。

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::Client;
use reqwest::header::ACCEPT;
use sha2::{Digest, Sha256};

use super::endpoints;
use super::{UpdateError, Version, encode_hex, is_sha256_hex};

/// 单次下载总超时上限。
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// 建立连接超时：镜像挂掉时快速切换下一候选。
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// 最多跟随的重定向次数。
const MAX_REDIRECTS: usize = 10;
/// 更新包最大允许大小（防异常/恶意响应把磁盘写满）。
const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;

/// 暂存 exe 文件名（由版本号推导，与暂存标记配套）。
pub(super) fn staged_file_name(version: &Version) -> String {
    let extension = if cfg!(target_os = "linux") {
        "linux-x86_64"
    } else {
        "exe"
    };
    format!(
        "bili-music-core-update-{}.{}.{}.{extension}",
        version.major, version.minor, version.patch
    )
}

/// 是否允许下载的地址：生产仅 HTTPS；单测额外允许本机 loopback HTTP。
pub(super) fn is_allowed_url(url: &str) -> bool {
    #[cfg(test)]
    {
        url.starts_with("https://") || is_loopback_http(url)
    }
    #[cfg(not(test))]
    {
        url.starts_with("https://")
    }
}

#[cfg(test)]
fn is_loopback_http(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or(rest);
    host == "127.0.0.1"
        || host.starts_with("127.0.0.1:")
        || host == "localhost"
        || host.starts_with("localhost:")
        || host == "[::1]"
        || host.starts_with("[::1]:")
}

pub(super) fn build_client(timeout: Duration) -> Result<Client, UpdateError> {
    Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                return attempt.error("重定向次数过多");
            }
            if is_allowed_url(attempt.url().as_str()) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|e| UpdateError::Download(format!("创建下载客户端失败：{e}")))
}

/// 从 GitHub 规范地址下载更新包到 `dest_dir`，按镜像顺序逐个尝试。
///
/// 成功返回落盘路径；写盘通过临时 `.part` 文件完成，摘要校验通过后才重命名为最终文件。
pub fn download_update(
    dest_dir: &Path,
    version: &Version,
    url: &str,
    expected_sha256: &str,
    on_progress: impl FnMut(usize, Option<usize>),
) -> Result<PathBuf, UpdateError> {
    if !url.starts_with("https://") {
        return Err(UpdateError::Download(format!(
            "不支持的下载地址（仅允许 HTTPS）：{url}"
        )));
    }
    download_from_candidates(
        &endpoints::candidates(url),
        dest_dir,
        version,
        expected_sha256,
        on_progress,
    )
}

/// 按给定候选地址顺序下载并校验。每个候选失败都会清理临时文件后尝试下一个。
pub(super) fn download_from_candidates(
    candidates: &[String],
    dest_dir: &Path,
    version: &Version,
    expected_sha256: &str,
    mut on_progress: impl FnMut(usize, Option<usize>),
) -> Result<PathBuf, UpdateError> {
    if !is_sha256_hex(expected_sha256) {
        return Err(UpdateError::InvalidSha256);
    }
    let expected = expected_sha256.trim().to_ascii_lowercase();
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| UpdateError::Download(format!("创建更新目录失败：{e}")))?;
    let final_path = dest_dir.join(staged_file_name(version));
    #[cfg(not(target_os = "linux"))]
    let part_path = dest_dir.join(format!("{}.part", staged_file_name(version)));
    let client = build_client(DOWNLOAD_TIMEOUT)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| UpdateError::Download(format!("创建下载运行时失败：{e}")))?;

    let mut last_error = UpdateError::Download("没有可用的下载线路".to_string());
    for candidate in candidates {
        if !is_allowed_url(candidate) {
            last_error = UpdateError::Download(format!("不支持的下载地址：{candidate}"));
            continue;
        }
        #[cfg(target_os = "linux")]
        let mut part = tempfile::NamedTempFile::new_in(dest_dir)
            .map_err(|e| UpdateError::Download(e.to_string()))?;
        #[cfg(not(target_os = "linux"))]
        let mut part = File::create(&part_path)
            .map_err(|e| UpdateError::Download(format!("创建临时文件失败：{e}")))?;
        #[cfg(target_os = "linux")]
        let file = part.as_file_mut();
        #[cfg(not(target_os = "linux"))]
        let file = &mut part;
        let result = runtime.block_on(fetch_candidate(
            &client,
            candidate,
            file,
            &expected,
            &mut on_progress,
        ));
        #[cfg(not(target_os = "linux"))]
        drop(part);
        match result {
            Ok(()) => {
                #[cfg(target_os = "linux")]
                part.persist(&final_path)
                    .map_err(|e| UpdateError::Download(format!("更新包落盘失败：{e}")))?;
                #[cfg(not(target_os = "linux"))]
                if let Err(err) = std::fs::rename(&part_path, &final_path) {
                    let _ = std::fs::remove_file(&part_path);
                    return Err(UpdateError::Download(format!("更新包落盘失败：{err}")));
                }
                return Ok(final_path);
            }
            Err(err) => {
                #[cfg(not(target_os = "linux"))]
                let _ = std::fs::remove_file(&part_path);
                last_error = err;
            }
        }
    }
    Err(last_error)
}

async fn fetch_candidate(
    client: &Client,
    url: &str,
    file: &mut File,
    expected: &str,
    on_progress: &mut impl FnMut(usize, Option<usize>),
) -> Result<(), UpdateError> {
    let response = client
        .get(url)
        .header(ACCEPT, "*/*")
        .send()
        .await
        .map_err(|e| UpdateError::Download(format!("连接下载地址失败：{}", e.without_url())))?;
    if !is_allowed_url(response.url().as_str()) {
        return Err(UpdateError::Download(
            "下载地址被重定向到不支持的协议".into(),
        ));
    }
    let status = response.status();
    if !status.is_success() {
        return Err(UpdateError::Download(format!(
            "下载返回 HTTP {}",
            status.as_u16()
        )));
    }
    let total = response.content_length().map(|n| n as usize);
    if total.is_some_and(|len| len as u64 > MAX_DOWNLOAD_BYTES) {
        return Err(UpdateError::Download(format!(
            "更新包超过最大允许大小（{} MB）",
            MAX_DOWNLOAD_BYTES / (1024 * 1024)
        )));
    }
    let mut hasher = Sha256::new();
    let mut received = 0usize;
    let mut response = response;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| UpdateError::Download(format!("下载中断：{}", e.without_url())))?
    {
        if chunk.is_empty() {
            continue;
        }
        let next_received = received.saturating_add(chunk.len());
        if next_received as u64 > MAX_DOWNLOAD_BYTES {
            return Err(UpdateError::Download(format!(
                "更新包超过最大允许大小（{} MB）",
                MAX_DOWNLOAD_BYTES / (1024 * 1024)
            )));
        }
        file.write_all(&chunk)
            .map_err(|e| UpdateError::Download(format!("写入更新包失败：{e}")))?;
        hasher.update(&chunk);
        received = next_received;
        on_progress(received, total);
    }
    file.flush()
        .map_err(|e| UpdateError::Download(format!("写入更新包失败：{e}")))?;
    file.sync_all()
        .map_err(|e| UpdateError::Download(e.to_string()))?;
    let actual = encode_hex(&hasher.finalize());
    if actual != expected {
        return Err(UpdateError::Download(format!(
            "更新包校验失败（期望 {expected}，实际 {actual}）"
        )));
    }
    Ok(())
}
