//! 检查更新：按镜像顺序取 `latest.json` → 验签 → 与当前版本比较。

use std::time::Duration;

use reqwest::Client;
use reqwest::header::ACCEPT;

use super::download;
use super::endpoints;
use super::manifest::UPDATE_PUBKEY_HEX;
use super::version;
use super::{Manifest, UpdateError, Version};

/// 检查清单请求的总超时。
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
/// 清单响应上限（正常只有几百字节）。
const MAX_MANIFEST_BYTES: usize = 64 * 1024;

/// 检查结果。
#[derive(Debug, Clone, PartialEq)]
pub enum UpdateCheck {
    /// 当前已是最新版本。
    UpToDate,
    /// 发现已验签的新版本。
    Available { manifest: Manifest, version: Version },
}

/// 请求线上清单并检查是否有新版本。
pub fn check_for_update() -> Result<UpdateCheck, UpdateError> {
    if cfg!(all(target_os = "linux", not(target_arch = "x86_64"))) {
        return Err(UpdateError::Download("暂未提供该架构的 Linux 更新包".into()));
    }
    let result = check_from_candidates_with_key(
        &endpoints::candidates(endpoints::LATEST_MANIFEST),
        &version::current(),
        UPDATE_PUBKEY_HEX,
    )?;
    #[cfg(target_os = "linux")]
    if let UpdateCheck::Available { manifest, .. } = &result {
        super::linux::validate_asset(manifest)?;
    }
    Ok(result)
}

/// 按给定候选地址与公钥检查更新（单测注入测试密钥）。
pub(super) fn check_from_candidates_with_key(
    candidates: &[String],
    current: &Version,
    pubkey_hex: &str,
) -> Result<UpdateCheck, UpdateError> {
    let client = download::build_client(CHECK_TIMEOUT)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| UpdateError::Download(format!("创建检查运行时失败：{e}")))?;
    let mut last_error = UpdateError::Download("没有可用的更新清单线路".to_string());
    for candidate in candidates {
        if !download::is_allowed_url(candidate) {
            last_error = UpdateError::Download(format!("不支持的清单地址：{candidate}"));
            continue;
        }
        let manifest = match runtime.block_on(fetch_manifest(&client, candidate)) {
            Ok(manifest) => manifest,
            Err(err) => {
                last_error = err;
                continue;
            }
        };
        // 验签先于字段读取：任何用于决策的字段都必须先通过签名校验。
        if let Err(err) = manifest.verify_with(pubkey_hex) {
            last_error = err;
            continue;
        }
        let remote = Version::parse(&manifest.version)
            .ok_or_else(|| UpdateError::InvalidVersion(manifest.version.clone()))?;
        if remote.is_newer_than(current) {
            return Ok(UpdateCheck::Available { manifest, version: remote });
        }
        return Ok(UpdateCheck::UpToDate);
    }
    Err(last_error)
}

async fn fetch_manifest(client: &Client, url: &str) -> Result<Manifest, UpdateError> {
    let response = client
        .get(url)
        .header(ACCEPT, "*/*")
        .send()
        .await
        .map_err(|e| UpdateError::Download(format!("获取更新清单失败：{}", e.without_url())))?;
    if !download::is_allowed_url(response.url().as_str()) {
        return Err(UpdateError::Download(
            "更新清单地址被重定向到不支持的协议".to_string(),
        ));
    }
    let status = response.status();
    #[cfg(target_os = "linux")]
    if status.as_u16() == 404 && url == endpoints::LATEST_MANIFEST {
        return Err(UpdateError::Download("独立仓库暂无 Linux 更新清单".into()));
    }
    if !status.is_success() {
        return Err(UpdateError::Download(format!(
            "获取更新清单返回 HTTP {}",
            status.as_u16()
        )));
    }
    if response
        .content_length()
        .is_some_and(|len| len as usize > MAX_MANIFEST_BYTES)
    {
        return Err(UpdateError::Download("更新清单响应过大".to_string()));
    }
    let mut body = Vec::new();
    let mut response = response;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| UpdateError::Download(format!("读取更新清单失败：{}", e.without_url())))?
    {
        if body.len() + chunk.len() > MAX_MANIFEST_BYTES {
            return Err(UpdateError::Download("更新清单响应过大".to_string()));
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body)
        .map_err(|e| UpdateError::Download(format!("清单格式非法：{e}")))
}
