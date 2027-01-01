//! 生成更新签名密钥对。
//!
//! 用法：`cargo run --example update-keygen`
//!
//! - Linux 私钥写到 ~/.bili-music-core/linux-update.key，Windows 私钥写到 `%USERPROFILE%\.bili-music-core\update.key`（不入库、不外传）；
//! - 公钥打印到标准输出，填进 `src/update/manifest.rs` 的 `UPDATE_PUBKEY_HEX`。
//!
//! 已存在私钥时默认不覆盖；确实要换密钥加 `--force`，旧客户端将无法再更新。

use std::path::PathBuf;

use bili_music_core::update::encode_hex;
use ed25519_dalek::SigningKey;
use rand_core::{OsRng, RngCore};

fn main() {
    let force = std::env::args().any(|arg| arg == "--force");
    let dir = std::env::var(if cfg!(target_os = "linux") {
        "HOME"
    } else {
        "USERPROFILE"
    })
    .map(PathBuf::from)
    .expect("缺少用户主目录")
    .join(".bili-music-core");
    let key_path = dir.join(if cfg!(target_os = "linux") {
        "linux-update.key"
    } else {
        "update.key"
    });

    if key_path.exists() && !force {
        eprintln!("私钥已存在：{}（换密钥请加 --force）", key_path.display());
        std::process::exit(1);
    }

    let mut seed = [0u8; 32];
    OsRng.fill_bytes(&mut seed);
    let key = SigningKey::from_bytes(&seed);
    let pub_hex = encode_hex(&key.verifying_key().to_bytes());
    let secret_hex = encode_hex(&key.to_bytes());

    if std::fs::create_dir_all(&dir).is_err() {
        eprintln!("创建私钥目录失败：{}", dir.display());
        std::process::exit(1);
    }
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options
        .write(true)
        .create_new(!force)
        .create(force)
        .truncate(force);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    if let Err(err) = options
        .open(&key_path)
        .and_then(|mut f| f.write_all(secret_hex.as_bytes()))
    {
        eprintln!("写入私钥失败（{}）：{err}", key_path.display());
        std::process::exit(1);
    }

    println!("私钥：{}", key_path.display());
    println!("公钥：{pub_hex}");
    println!();
    println!("下一步：把上面的公钥填进 src/update/manifest.rs 的 UPDATE_PUBKEY_HEX");
}
