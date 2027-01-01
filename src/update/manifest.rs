//! 更新清单 `latest.json` 的结构与签名校验。
//!
//! 清单与更新包放在同一个 Release，能换包的人也能改清单里的 sha256，
//! 因此防篡改依赖离线私钥签名：客户端内置 ed25519 公钥，验签不通过直接拒绝。
//! 签名载荷绑定版本号与摘要，同时防止降级和拼接（新版本号配旧包）。

use ed25519_dalek::{Signature, VerifyingKey};

/// 签名载荷的格式版本前缀；改格式时同步变更，旧客户端会判定无效。
#[cfg(target_os = "linux")]
pub const PAYLOAD_TAG: &str = "wnfxsa1213/bili-music-core/linux-x86_64/v1";
#[cfg(not(target_os = "linux"))]
pub const PAYLOAD_TAG: &str = "bili-music-core-update-v1";

/// 内置更新公钥（ed25519 32 字节，十六进制）。
///
/// 对应私钥不在仓库中，仅由发布机保存在 `%USERPROFILE%\.bili-music-core\update.key`。
/// 生成方式：`cargo run --example update-keygen`。
#[cfg(not(target_os = "linux"))]
pub const UPDATE_PUBKEY_HEX: &str = "bb73a366628a9ab51365627758c75b990bc1a510614fd5d58798cdb93f4b7b45";

/// Linux fork 的独立发布公钥。
#[cfg(target_os = "linux")]
pub const UPDATE_PUBKEY_HEX: &str = "9ad7f25626d178602ba6ec24a95166a86299413becc93f140e27f21c54ac3566";

/// 更新清单校验错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    InvalidPublicKey,
    InvalidSignatureFormat,
    VerificationFailed,
    InvalidVersion(String),
    InvalidSha256,
    Download(String),
    Staging(String),
    Install(String),
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidPublicKey => write!(f, "更新公钥无效"),
            Self::InvalidSignatureFormat => write!(f, "清单签名格式非法"),
            Self::VerificationFailed => {
                write!(f, "更新清单验签失败（可能被篡改，或公钥与本版本不匹配）")
            }
            Self::InvalidVersion(version) => write!(f, "清单版本号非法：{version}"),
            Self::InvalidSha256 => write!(f, "清单摘要不是 64 位十六进制"),
            Self::Download(msg) => write!(f, "{msg}"),
            Self::Staging(msg) => write!(f, "暂存更新失败：{msg}"),
            Self::Install(msg) => write!(f, "启动更新器失败：{msg}"),
        }
    }
}

impl std::error::Error for UpdateError {}

/// 更新清单。
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Manifest {
    /// 新版本号，如 `0.2.0`。
    pub version: String,
    /// 发布时间（ISO 8601，仅展示）。
    #[serde(default)]
    pub pub_date: String,
    /// 更新说明（可选）。
    #[serde(default)]
    pub notes: String,
    /// 更新文件 GitHub 规范地址（镜像前缀由客户端套用）。
    pub url: String,
    /// 更新文件 SHA-256（小写十六进制）。
    pub sha256: String,
    /// 对 `payload()` 的 ed25519 签名（十六进制，128 字符）。
    pub signature: String,
}

/// 拼接签名载荷：标签、版本、小写摘要各占一行。
pub fn payload_text(version: &str, sha256: &str) -> String {
    format!(
        "{PAYLOAD_TAG}\n{}\n{}",
        version.trim(),
        sha256.trim().to_ascii_lowercase()
    )
}

impl Manifest {
    /// 被签名的规范化文本。
    pub fn payload(&self) -> String {
        payload_text(&self.version, &self.sha256)
    }

    /// 用内置公钥验签，并校验基本字段格式。
    pub fn verify(&self) -> Result<(), UpdateError> {
        self.verify_with(UPDATE_PUBKEY_HEX)
    }

    /// 用指定公钥验签（单测可注入测试密钥）。
    pub fn verify_with(&self, pubkey_hex: &str) -> Result<(), UpdateError> {
        let key_bytes = decode_hex(pubkey_hex).ok_or(UpdateError::InvalidPublicKey)?;
        let key: [u8; 32] = key_bytes
            .try_into()
            .map_err(|_| UpdateError::InvalidPublicKey)?;
        let verifying_key =
            VerifyingKey::from_bytes(&key).map_err(|_| UpdateError::InvalidPublicKey)?;
        let sig_bytes = decode_hex(&self.signature).ok_or(UpdateError::InvalidSignatureFormat)?;
        let sig: [u8; 64] = sig_bytes
            .try_into()
            .map_err(|_| UpdateError::InvalidSignatureFormat)?;
        let signature = Signature::from_bytes(&sig);
        verifying_key
            .verify_strict(self.payload().as_bytes(), &signature)
            .map_err(|_| UpdateError::VerificationFailed)?;
        self.validate_fields()
    }

    /// 验签通过后校验字段：版本号可解析、摘要为 64 位十六进制。
    fn validate_fields(&self) -> Result<(), UpdateError> {
        if super::version::Version::parse(&self.version).is_none() {
            return Err(UpdateError::InvalidVersion(self.version.clone()));
        }
        if !is_sha256_hex(&self.sha256) {
            return Err(UpdateError::InvalidSha256);
        }
        Ok(())
    }

    /// 比对清单摘要与实际文件摘要（十六进制，大小写不敏感）。
    pub fn matches_sha256(&self, actual_hex: &str) -> bool {
        self.sha256.trim().eq_ignore_ascii_case(actual_hex.trim())
    }
}

/// 是否为 64 位十六进制 SHA-256 摘要。
pub fn is_sha256_hex(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
}

/// 十六进制字符串 → 字节；非法字符或奇数长度返回 None。
pub fn decode_hex(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    for pair in text.as_bytes().as_chunks::<2>().0 {
        let hi = (pair[0] as char).to_digit(16)?;
        let lo = (pair[1] as char).to_digit(16)?;
        out.push(((hi as u8) << 4) | lo as u8);
    }
    Some(out)
}

/// 字节 → 小写十六进制字符串。
pub fn encode_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}
