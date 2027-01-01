//! 为更新清单生成签名。
//!
//! 用法：
//! `cargo run --example update-sign -- --version 0.2.0 --sha256 <exe 的 sha256>`
//!
//! Linux 默认使用 ~/.bili-music-core/linux-update.key，Windows 默认读 `%USERPROFILE%\.bili-music-core\update.key`，可用 `--key <路径>` 指定。
//! 输出即清单的 `signature` 字段，签名载荷与客户端 `Manifest::payload()` 一致。

use std::path::PathBuf;

use bili_music_core::update::{Version, decode_hex, encode_hex, is_sha256_hex, payload_text};
use ed25519_dalek::{Signer, SigningKey};

fn main() {
    let mut version = String::new();
    let mut sha256 = String::new();
    let mut key_arg: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--version" => version = args.next().unwrap_or_default(),
            "--sha256" => sha256 = args.next().unwrap_or_default(),
            "--key" => match args.next() {
                Some(path) => key_arg = Some(PathBuf::from(path)),
                None => {
                    eprintln!("--key 缺少私钥路径");
                    std::process::exit(2);
                }
            },
            other => {
                eprintln!("未知参数：{other}");
                std::process::exit(2);
            }
        }
    }
    let version = version.trim();
    let sha256 = sha256.trim();
    if version.is_empty() || sha256.is_empty() {
        eprintln!("用法：update-sign --version <版本> --sha256 <摘要> [--key <私钥路径>]");
        std::process::exit(2);
    }
    if Version::parse(version).is_none() {
        eprintln!("版本号非法：{version}");
        std::process::exit(2);
    }
    if !is_sha256_hex(sha256) {
        eprintln!("摘要应为 64 位十六进制：{sha256}");
        std::process::exit(2);
    }

    let key_path = key_arg.unwrap_or_else(|| {
        std::env::var(if cfg!(target_os = "linux") {
            "HOME"
        } else {
            "USERPROFILE"
        })
        .map(PathBuf::from)
        .expect("缺少用户主目录")
        .join(".bili-music-core")
        .join(if cfg!(target_os = "linux") {
            "linux-update.key"
        } else {
            "update.key"
        })
    });
    let Ok(secret_hex) = std::fs::read_to_string(&key_path) else {
        eprintln!("读不到私钥：{}（先跑 update-keygen）", key_path.display());
        std::process::exit(1);
    };
    let Some(secret) = decode_hex(&secret_hex) else {
        eprintln!("私钥格式非法（应为 64 位十六进制）");
        std::process::exit(1);
    };
    let Ok(seed) = <[u8; 32]>::try_from(secret.as_slice()) else {
        eprintln!("私钥长度应为 32 字节");
        std::process::exit(1);
    };

    let payload = payload_text(version, sha256);
    let signature = SigningKey::from_bytes(&seed).sign(payload.as_bytes());
    println!("{}", encode_hex(&signature.to_bytes()));
}
