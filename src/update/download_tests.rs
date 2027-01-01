#[cfg(target_os = "linux")]
const TEST_FILE: &str = "bili-music-core-update-9.8.7.linux-x86_64";
#[cfg(not(target_os = "linux"))]
const TEST_FILE: &str = "bili-music-core-update-9.8.7.exe";

use super::download::{download_from_candidates, download_update};
use super::*;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::thread;

fn sha_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    encode_hex(&hasher.finalize())
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "bili-music-core-dl-test-{tag}-{}",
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

/// 启动只响应一次的本地 HTTP 服务，返回下载地址。
fn serve_body(body: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("绑定本地端口");
    let addr = listener.local_addr().expect("本地地址");
    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(&body);
            let _ = stream.flush();
        }
    });
    format!("http://127.0.0.1:{}/update.exe", addr.port())
}

fn test_version() -> Version {
    Version::parse("9.8.7").expect("测试版本")
}

/// 启动只写固定响应头的本地 HTTP 服务。
fn serve_raw(head: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("绑定本地端口");
    let addr = listener.local_addr().expect("本地地址");
    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.flush();
        }
    });
    format!("http://127.0.0.1:{}/update.exe", addr.port())
}

#[test]
fn downloads_verifies_and_reports_progress() {
    let dir = TempDir::new("ok");
    let body = b"fake exe bytes for update".to_vec();
    let url = serve_body(body.clone());
    let expected = sha_hex(&body);
    let mut progress = Vec::new();
    let path = download_from_candidates(
        &[url],
        &dir.0,
        &test_version(),
        &expected,
        |received, total| progress.push((received, total)),
    )
    .expect("下载应成功");
    assert_eq!(std::fs::read(&path).expect("读取"), body);
    assert!(path.ends_with(TEST_FILE));
    assert!(
        !dir.0.join(format!("{TEST_FILE}.part")).exists(),
        "临时文件应已重命名"
    );
    let last = progress.last().copied().expect("应有进度回调");
    assert_eq!(last.0, body.len());
    assert_eq!(last.1, Some(body.len()));
}

#[test]
fn digest_mismatch_cleans_up_and_fails() {
    let dir = TempDir::new("mismatch");
    let url = serve_body(b"tampered".to_vec());
    let wrong = "0".repeat(64);
    let err = download_from_candidates(&[url], &dir.0, &test_version(), &wrong, |_, _| {})
        .expect_err("摘要不符应失败");
    assert!(matches!(err, UpdateError::Download(_)));
    assert!(
        !dir.0.join(TEST_FILE).exists(),
        "不应留下最终文件"
    );
    assert!(
        !dir.0.join(format!("{TEST_FILE}.part")).exists(),
        "不应留下临时文件"
    );
}

#[test]
fn falls_back_to_next_candidate() {
    let dir = TempDir::new("fallback");
    let good_body = b"good update payload".to_vec();
    let expected = sha_hex(&good_body);
    let bad_url = serve_body(b"broken candidate".to_vec());
    let good_url = serve_body(good_body.clone());
    let path = download_from_candidates(
        &[bad_url, good_url],
        &dir.0,
        &test_version(),
        &expected,
        |_, _| {},
    )
    .expect("第二个候选应成功");
    assert_eq!(std::fs::read(path).expect("读取"), good_body);
}

#[test]
fn production_entry_rejects_non_https_url() {
    let dir = TempDir::new("https");
    let err = download_update(
        &dir.0,
        &test_version(),
        "http://example.com/app.exe",
        &"0".repeat(64),
        |_, _| {},
    )
    .expect_err("非 HTTPS 地址应拒绝");
    assert!(matches!(err, UpdateError::Download(_)));
}

#[test]
fn rejects_oversized_response() {
    let dir = TempDir::new("oversize");
    let url = serve_raw(
        "HTTP/1.1 200 OK\r\nContent-Length: 999999999999\r\nConnection: close\r\n\r\n"
            .to_string(),
    );
    let err = download_from_candidates(&[url], &dir.0, &test_version(), &"0".repeat(64), |_, _| {})
        .expect_err("超大响应应拒绝");
    assert!(matches!(err, UpdateError::Download(_)));
    assert!(err.to_string().contains("最大允许大小"), "{err}");
    assert!(
        !dir.0.join(format!("{TEST_FILE}.part")).exists(),
        "不应留下临时文件"
    );
}

#[test]
fn invalid_expected_digest_rejected_before_network() {
    let dir = TempDir::new("digest");
    let err = download_from_candidates(&[], &dir.0, &test_version(), "not-a-digest", |_, _| {})
        .expect_err("非法摘要应拒绝");
    assert_eq!(err, UpdateError::InvalidSha256);
}
