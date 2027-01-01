use super::*;
use ed25519_dalek::{Signer, SigningKey};

const TEST_SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn manifest() -> Manifest {
    Manifest {
        version: "0.2.0".into(),
        pub_date: "2026-12-30T10:00:00Z".into(),
        notes: String::new(),
        url: "https://github.com/bd-dxg/bili-music-core/releases/download/v0.2.0/bili-music-core-v0.2.0-win-x64.exe".into(),
        sha256: TEST_SHA.into(),
        signature: String::new(),
    }
}

fn test_signing_key() -> SigningKey {
    // 固定测试密钥，仅用于验证逻辑，不是发布密钥
    SigningKey::from_bytes(&[7u8; 32])
}

fn signed_manifest() -> (Manifest, String) {
    let key = test_signing_key();
    let pub_hex = encode_hex(&key.verifying_key().to_bytes());
    let mut m = manifest();
    m.signature = encode_hex(&key.sign(m.payload().as_bytes()).to_bytes());
    (m, pub_hex)
}

#[test]
fn payload_binds_version_and_lowercase_digest() {
    let m = manifest();
    assert!(is_sha256_hex(&m.sha256), "摘要应为合法 64 位十六进制");
    assert_eq!(
        m.payload(),
        format!("{PAYLOAD_TAG}\n0.2.0\n{TEST_SHA}")
    );

    let upper = payload_text("0.2.0", &TEST_SHA.to_ascii_uppercase());
    assert_eq!(upper, m.payload(), "摘要应规范为小写");
    assert_ne!(m.payload(), payload_text("0.3.0", TEST_SHA), "版本必须进载荷");
}

#[test]
fn hex_roundtrip_and_validation() {
    assert_eq!(decode_hex("00ff10"), Some(vec![0x00, 0xff, 0x10]));
    assert_eq!(encode_hex(&[0x00, 0xff, 0x10]), "00ff10");
    assert_eq!(decode_hex("0"), None, "奇数长度应拒绝");
    assert_eq!(decode_hex("zz"), None, "非法字符应拒绝");
    let bytes: Vec<u8> = (0..40).collect();
    assert_eq!(decode_hex(&encode_hex(&bytes)), Some(bytes));
}

#[test]
fn signature_detects_tampering() {
    let (m, pub_hex) = signed_manifest();
    assert_eq!(m.verify_with(&pub_hex), Ok(()), "正确签名应通过");

    let mut tampered = m.clone();
    tampered.version = "0.1.0".into();
    assert_eq!(
        tampered.verify_with(&pub_hex),
        Err(UpdateError::VerificationFailed),
        "改版本号应验签失败"
    );

    let mut tampered = m.clone();
    tampered.sha256 = "deadbeef".into();
    assert_eq!(
        tampered.verify_with(&pub_hex),
        Err(UpdateError::VerificationFailed),
        "改摘要应验签失败"
    );

    let mut tampered = m.clone();
    tampered.signature = encode_hex(&[0u8; 64]);
    assert_eq!(
        tampered.verify_with(&pub_hex),
        Err(UpdateError::VerificationFailed),
        "换签名应验签失败"
    );

    let mut tampered = m.clone();
    tampered.signature = "xyz".into();
    assert_eq!(
        tampered.verify_with(&pub_hex),
        Err(UpdateError::InvalidSignatureFormat),
        "非法签名格式应失败"
    );
}

#[test]
fn verified_manifest_rejects_invalid_fields() {
    let key = test_signing_key();
    let pub_hex = encode_hex(&key.verifying_key().to_bytes());

    let mut bad_version = manifest();
    bad_version.version = "1.2.3.4".into();
    bad_version.signature = encode_hex(&key.sign(bad_version.payload().as_bytes()).to_bytes());
    assert_eq!(
        bad_version.verify_with(&pub_hex),
        Err(UpdateError::InvalidVersion("1.2.3.4".into())),
        "四段版本号应拒绝"
    );

    let mut bad_digest = manifest();
    bad_digest.sha256 = "abcd".into();
    bad_digest.signature = encode_hex(&key.sign(bad_digest.payload().as_bytes()).to_bytes());
    assert_eq!(
        bad_digest.verify_with(&pub_hex),
        Err(UpdateError::InvalidSha256),
        "非 64 位摘要应拒绝"
    );

    assert_eq!(
        m_with_invalid_pubkey(&key).verify_with("not-hex"),
        Err(UpdateError::InvalidPublicKey)
    );
}

fn m_with_invalid_pubkey(key: &SigningKey) -> Manifest {
    let mut m = manifest();
    m.signature = encode_hex(&key.sign(m.payload().as_bytes()).to_bytes());
    m
}

#[test]
fn digest_comparison_is_case_insensitive() {
    let m = manifest();
    assert!(m.matches_sha256(TEST_SHA));
    assert!(m.matches_sha256(&TEST_SHA.to_ascii_uppercase()));
    assert!(!m.matches_sha256("deadbeef"));
    assert!(is_sha256_hex(TEST_SHA));
    assert!(!is_sha256_hex("abcd"));
    assert!(!is_sha256_hex(&"z".repeat(64)));
}

#[test]
fn manifest_json_deserializes_with_optional_fields() {
    let text = r#"{
        "version": "0.2.0",
        "url": "https://github.com/bd-dxg/bili-music-core/releases/download/v0.2.0/a.exe",
        "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "signature": "00"
    }"#;
    let m: Manifest = serde_json::from_str(text).expect("清单应为合法 JSON");
    assert_eq!(m.version, "0.2.0");
    assert!(m.pub_date.is_empty());
    assert!(m.notes.is_empty());
}

#[test]
fn builtin_pubkey_is_valid() {
    let bytes = decode_hex(UPDATE_PUBKEY_HEX).expect("内置公钥应为十六进制");
    assert_eq!(bytes.len(), 32, "公钥应为 32 字节");
    let key: [u8; 32] = bytes.try_into().expect("长度应为 32");
    assert!(
        ed25519_dalek::VerifyingKey::from_bytes(&key).is_ok(),
        "内置公钥应能解析"
    );
}

#[test]
fn version_parse_and_compare() {
    let parse = |s: &str| Version::parse(s).unwrap_or_else(|| panic!("应能解析 {s}"));

    assert_eq!(parse("v0.2.0").major, 0);
    assert_eq!(parse("1.2").patch, 0, "缺段按 0 补");
    assert!(Version::parse("1.2.3.4").is_none(), "四段应拒绝");
    assert!(Version::parse("1.2.3-").is_none(), "空的预发布后缀应拒绝");
    assert!(Version::parse("abc").is_none());

    assert!(parse("0.2.0").is_newer_than(&parse("0.1.0")));
    assert!(parse("0.1.1").is_newer_than(&parse("0.1.0")));
    assert!(!parse("0.1.0").is_newer_than(&parse("0.1.0")), "同版本不算更新");
    assert!(!parse("0.0.9").is_newer_than(&parse("0.1.0")), "旧版本不算更新");
    assert!(!parse("0.2.0-beta").is_newer_than(&parse("0.2.0")), "预发布不推正式版");
    assert!(parse("0.2.0").is_newer_than(&parse("0.2.0-beta")), "正式版覆盖预发布");
}

#[test]
fn current_version_matches_package_version() {
    assert_eq!(
        current(),
        Version::parse(env!("CARGO_PKG_VERSION")).expect("包版本应可解析")
    );
}

#[test]
fn version_rejects_repeated_v_prefix() {
    assert!(Version::parse("v0.1.0").is_some());
    assert!(Version::parse("vv0.1.0").is_none(), "只允许单个 v 前缀");
}

#[test]
fn mirrors_come_first_and_direct_is_last() {
    let list = candidates(LATEST_MANIFEST);
    assert_eq!(list.len(), MIRRORS.len() + 1);
    let tail = LATEST_MANIFEST.trim_start_matches("https://");
    for (i, mirror) in MIRRORS.iter().enumerate() {
        assert_eq!(list[i], format!("{mirror}https://{tail}"), "第 {i} 个应为镜像");
    }
    assert_eq!(list.last().unwrap(), LATEST_MANIFEST, "直连兜底在最后");
    assert!(
        LATEST_MANIFEST.contains("bili-music-core"),
        "清单地址应指向本仓库"
    );
}

#[test]
fn update_mode_roundtrip_and_default() {
    assert_eq!(UpdateMode::default(), UpdateMode::Silent, "默认模式应为静默");
    for mode in [UpdateMode::Off, UpdateMode::Notify, UpdateMode::Silent] {
        assert_eq!(UpdateMode::parse(mode.key()), Some(mode));
    }
    assert_eq!(UpdateMode::parse("unknown"), None);
}

#[test]
fn non_github_url_is_untouched() {
    let url = "https://example.com/app.exe";
    assert_eq!(candidates(url), vec![url.to_string()]);
}

/// 端到端：发布脚本生成的 `dist/latest.json` 必须能用内置公钥验签。
#[test]
#[ignore = "需要先生成当前平台的发布清单"]
fn verifies_release_manifest() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(if cfg!(target_os = "linux") { "dist/latest-linux-x86_64.json" } else { "dist/latest.json" });
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("读不到 {}：{e}", path.display()));
    let manifest: Manifest = serde_json::from_str(&text).expect("清单应为合法 JSON");
    manifest.verify().unwrap_or_else(|e| panic!("清单未通过内置公钥验签：{e}"));
    #[cfg(target_os = "linux")]
    {
        assert_eq!(manifest.version, env!("CARGO_PKG_VERSION"));
        let file = path.with_file_name("bili-music-core-linux-x86_64");
        assert!(manifest.matches_sha256(&file_sha256(&file).unwrap()));
        assert_eq!(manifest.url, format!("https://github.com/wnfxsa1213/bili-music-core/releases/download/linux-v{}/bili-music-core-linux-x86_64",manifest.version));
    }
}
