//! 更新下载端点：GitHub 直连在部分网络不可用，优先走加速镜像。
//!
//! 镜像只是 URL 前缀，后面原样接 GitHub 规范地址；清单里保存规范地址，
//! 更换镜像不需要重新发版。

/// GitHub 规范地址：最新版清单。
#[cfg(target_os = "linux")]
pub const LATEST_MANIFEST: &str =
    "https://github.com/wnfxsa1213/bili-music-core/releases/latest/download/latest-linux-x86_64.json";

#[cfg(not(target_os = "linux"))]
pub const LATEST_MANIFEST: &str =
    "https://github.com/bd-dxg/bili-music-core/releases/latest/download/latest.json";

/// 加速镜像前缀（按优先顺序尝试）。
#[cfg(target_os = "linux")]
pub const MIRRORS: [&str; 0] = [];

#[cfg(not(target_os = "linux"))]
pub const MIRRORS: [&str; 3] = [
    "https://gh-proxy.org/",
    "https://cdn.gh-proxy.org/",
    "https://v4.gh-proxy.org/",
];

/// 某个地址的全部候选下载地址：镜像在前，直连兜底。
///
/// 非 GitHub 地址不加镜像前缀，原样返回。
pub fn candidates(url: &str) -> Vec<String> {
    if !url.starts_with("https://github.com/") {
        return vec![url.to_string()];
    }
    let mut list: Vec<String> = MIRRORS
        .iter()
        .map(|mirror| format!("{mirror}{url}"))
        .collect();
    list.push(url.to_string());
    list
}
