#[cfg(target_os = "linux")]
const TEST_FILE: &str = "bili-music-core-update-9.8.7.linux-x86_64";
#[cfg(not(target_os = "linux"))]
const TEST_FILE: &str = "bili-music-core-update-9.8.7.exe";

use super::install::REPLACER_SCRIPT;
use super::staged::finalize_staged;
use super::*;
use std::ffi::OsStr;
use std::path::PathBuf;

const SHA_A: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "bili-music-core-staged-test-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建测试目录");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn test_version() -> Version {
    Version::parse("9.8.7").expect("测试版本")
}

#[test]
fn update_dir_is_under_bili_music_core() {
    let dir = update_dir().expect("应能确定更新目录");
    assert_eq!(dir.file_name(), Some(OsStr::new("update")));
    assert_eq!(
        dir.parent().and_then(|p| p.file_name()),
        Some(OsStr::new("bili-music-core"))
    );
}

#[test]
fn staged_marker_roundtrip() {
    let dir = TempDir::new("marker");
    write_staged(&dir.0, "1.2.3", SHA_A).expect("写标记");
    let staged = read_staged(&dir.0).expect("读回标记");
    assert_eq!(
        staged,
        Staged {
            version: "1.2.3".into(),
            sha256: SHA_A.into()
        }
    );
    clear_staged(&dir.0);
    assert!(read_staged(&dir.0).is_none(), "清除后不应再读到");
}

#[test]
fn invalid_markers_are_ignored() {
    let dir = TempDir::new("invalid-marker");
    std::fs::write(dir.0.join(PENDING_FILE), "not-a-version\n").expect("写入");
    assert!(read_staged(&dir.0).is_none());
    std::fs::write(dir.0.join(PENDING_FILE), "1.2.3\nshort\n").expect("写入");
    assert!(read_staged(&dir.0).is_none());
    let huge = format!("1.2.3\n{SHA_A}\n{}", "x".repeat(300));
    std::fs::write(dir.0.join(PENDING_FILE), huge).expect("写入");
    assert!(read_staged(&dir.0).is_none(), "超长标记视为损坏");
}

#[test]
fn failed_record_is_per_version() {
    let dir = TempDir::new("failed");
    assert!(!failed_for(&dir.0, "1.2.3"));
    mark_failed(&dir.0, "1.2.3").expect("写失败记录");
    assert!(failed_for(&dir.0, "1.2.3"));
    assert!(failed_for(&dir.0, "v1.2.3"), "版本前缀应规范化后比较");
    assert!(!failed_for(&dir.0, "1.2.4"), "其它版本不受影响");
    clear_failed(&dir.0);
    assert!(!failed_for(&dir.0, "1.2.3"));
}

#[test]
fn staged_exe_path_follows_version() {
    let dir = PathBuf::from("C:/tmp/update");
    let path = staged_exe_path(&dir, "9.8.7").expect("应能解析");
    assert!(path.ends_with(TEST_FILE));
    assert!(staged_exe_path(&dir, "乱写").is_none());
}

#[test]
fn verify_staged_rejects_tampered_exe_and_cleans_up() {
    let dir = TempDir::new("tamper");
    let exe = staged_exe_path(&dir.0, "9.8.7").expect("路径");
    std::fs::write(&exe, b"not the real package").expect("写残包");
    write_staged(&dir.0, "9.8.7", &"0".repeat(64)).expect("写标记");
    assert!(verify_staged(&dir.0).is_none(), "摘要不符必须拒装");
    assert!(read_staged(&dir.0).is_none(), "失效标记应清掉");
    assert!(!exe.exists(), "残包应删除");
}

#[test]
fn verify_staged_accepts_intact_file_with_streaming_hash() {
    let dir = TempDir::new("intact");
    let exe = staged_exe_path(&dir.0, "9.8.7").expect("路径");
    let body: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
    std::fs::write(&exe, &body).expect("写包");
    let sha = file_sha256(&exe).expect("流式摘要");
    assert_eq!(sha.len(), 64);
    write_staged(&dir.0, "9.8.7", &sha).expect("写标记");
    let (staged, path) = verify_staged(&dir.0).expect("完整包应通过校验");
    assert_eq!(staged.version, "9.8.7");
    assert_eq!(path, exe);
}

#[test]
fn finalize_staged_checks_digest_and_clears_failed() {
    let dir = TempDir::new("finalize");
    mark_failed(&dir.0, "9.8.7").expect("写失败记录");
    let exe = staged_exe_path(&dir.0, "9.8.7").expect("路径");
    std::fs::write(&exe, b"final payload").expect("写包");
    let sha = file_sha256(&exe).expect("摘要");
    finalize_staged(&dir.0, "9.8.7", &sha, &exe).expect("暂存收尾应成功");
    assert!(read_staged(&dir.0).is_some(), "应写入暂存标记");
    assert!(!failed_for(&dir.0, "9.8.7"), "成功暂存应清除失败记录");

    let bad_exe = dir.0.join("bad.exe");
    std::fs::write(&bad_exe, b"tampered").expect("写坏包");
    let err = finalize_staged(&dir.0, "9.8.8", SHA_A, &bad_exe)
        .expect_err("摘要不符应失败");
    assert!(matches!(err, UpdateError::Staging(_)));
    assert!(!bad_exe.exists(), "坏包应删除");
}

#[test]
fn stage_update_skips_failed_version_without_network() {
    let dir = TempDir::new("skip");
    mark_failed(&dir.0, "9.8.7").expect("写失败记录");
    let err = stage_update(
        &dir.0,
        &test_version(),
        "https://github.com/bd-dxg/bili-music-core/releases/download/x.exe",
        SHA_A,
        |_, _| {},
    )
    .expect_err("失败版本应跳过");
    assert!(err.to_string().contains("跳过"), "错误应说明跳过：{err}");
}

#[test]
fn stage_update_download_failure_marks_failed_version() {
    let dir = TempDir::new("dl-fail");
    let url = "https://127.0.0.1:1/bili-music-core.exe";
    let err = stage_update(&dir.0, &test_version(), url, SHA_A, |_, _| {})
        .expect_err("不可达地址应失败");
    assert!(matches!(err, UpdateError::Download(_)), "{err}");
    assert!(failed_for(&dir.0, "9.8.7"), "下载失败应记录失败版本");
    let err = stage_update(&dir.0, &test_version(), url, SHA_A, |_, _| {})
        .expect_err("失败版本应跳过");
    assert!(err.to_string().contains("跳过"), "{err}");
}

#[test]
fn take_verified_staged_cleans_failed_or_tampered() {
    let dir = TempDir::new("take");
    let exe = staged_exe_path(&dir.0, "9.8.7").expect("路径");
    std::fs::write(&exe, b"valid payload").expect("写包");
    let sha = file_sha256(&exe).expect("摘要");
    write_staged(&dir.0, "9.8.7", &sha).expect("写标记");

    mark_failed(&dir.0, "9.8.7").expect("写失败记录");
    assert!(take_verified_staged(&dir.0).is_none(), "失败退避版本应丢弃");
    assert!(read_staged(&dir.0).is_none());
    assert!(!exe.exists());

    std::fs::write(&exe, b"valid payload").expect("重写包");
    clear_failed(&dir.0);
    write_staged(&dir.0, "9.8.7", &sha).expect("重写标记");
    let plan = take_verified_staged(&dir.0).expect("正常应可取出");
    assert_eq!(plan.exe, exe);
    assert_eq!(plan.staged.version, "9.8.7");
}

#[test]
fn replacer_script_has_required_steps() {
    for needle in ["tasklist", "copy /y", "del \"%~2\""] {
        assert!(
            REPLACER_SCRIPT.contains(needle),
            "替换脚本缺少 {needle}"
        );
    }
    assert!(
        !REPLACER_SCRIPT.contains("start \"\""),
        "退出替换后不应自动重启新进程"
    );
    assert!(!REPLACER_SCRIPT.contains("%~f0"), "脚本不应尝试自删");
}

#[test]
fn cleanup_removes_stale_replacer_scripts_only() {
    use std::time::Duration;

    let dir = TempDir::new("cleanup-scripts");
    let script = dir.0.join("update-1234.cmd");
    let staged = dir.0.join("bili-music-core-update-9.9.9.exe");
    let marker = dir.0.join("pending-update.txt");
    std::fs::write(&script, b"@echo off").unwrap();
    std::fs::write(&staged, b"exe").unwrap();
    std::fs::write(&marker, b"9.9.9\n").unwrap();
    // 新脚本不清理，避免删掉刚启动、可能仍在执行的替换脚本。
    cleanup_replacer_scripts(&dir.0);
    assert!(script.exists());
    // 超过保留时长的旧脚本才清理，其他文件不动。
    super::staged::cleanup_replacer_scripts_older_than(&dir.0, Duration::ZERO);
    assert!(!script.exists());
    assert!(staged.exists());
    assert!(marker.exists());
}
