//! 自动更新核心：清单、版本比较、镜像候选与签名校验。
//!
//! Linux 使用独立的发布源和签名，退出时在程序所在目录原子替换。

mod check;
mod download;
mod endpoints;
#[cfg(any(not(target_os = "linux"), test))]
mod install;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{launch_if_ready, stage_manifest};
mod manifest;
mod mode;
mod staged;
mod version;

pub use check::{UpdateCheck, check_for_update};
pub use download::download_update;
pub use endpoints::{LATEST_MANIFEST, MIRRORS, candidates};
pub use manifest::{
    Manifest, PAYLOAD_TAG, UPDATE_PUBKEY_HEX, UpdateError, decode_hex, encode_hex,
    is_sha256_hex, payload_text,
};
pub use mode::UpdateMode;
pub use staged::{
    FAILED_FILE, LaunchPlan, PENDING_FILE, Staged, cleanup_replacer_scripts, clear_failed,
    clear_staged, failed_for, file_sha256, mark_failed, read_staged, stage_update,
    staged_exe_path, take_verified_staged, update_dir, verify_staged, write_staged,
};
#[cfg(not(target_os = "linux"))]
pub use staged::launch_if_ready;
pub use version::{Version, current};

#[cfg(test)]
mod check_tests;
#[cfg(test)]
mod download_tests;
#[cfg(test)]
mod staged_tests;
#[cfg(test)]
mod update_tests;
