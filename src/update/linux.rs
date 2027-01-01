//! Linux x86_64 便携版使用独立签名。缓存内容在退出时重新验证。
//! 目标永远从正在运行的程序获取，下载内容和暂存标记不能指定安装路径。
use super::{
    Manifest, UPDATE_PUBKEY_HEX, UpdateError, Version, current, download_update, staged_exe_path,
};
use std::fs::{self, File, Permissions};
use std::io::{self, Read, Seek, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

const RECEIPT: &str = "pending-linux-x86_64.json";
const LIMIT: u64 = 512 * 1024 * 1024;

fn install_error(e: impl std::fmt::Display) -> UpdateError {
    UpdateError::Install(e.to_string())
}

pub(super) fn validate_asset(m: &Manifest) -> Result<Version, UpdateError> {
    let version =
        Version::parse(&m.version).ok_or_else(|| UpdateError::InvalidVersion(m.version.clone()))?;
    let v = format!("{}.{}.{}", version.major, version.minor, version.patch);
    if !cfg!(target_arch = "x86_64")
        || version.pre
        || m.version != v
        || !version.is_newer_than(&current())
    {
        return Err(UpdateError::InvalidVersion(m.version.clone()));
    }
    let expected = format!(
        "https://github.com/wnfxsa1213/bili-music-core/releases/download/linux-v{v}/bili-music-core-linux-x86_64"
    );
    if m.url != expected {
        return Err(UpdateError::Download("更新包不属于 Linux 独立仓库".into()));
    }
    Ok(version)
}

fn target() -> Result<PathBuf, UpdateError> {
    let exe = std::env::current_exe().map_err(install_error)?;
    let home = std::env::home_dir().and_then(|path| path.canonicalize().ok());
    let running = fs::metadata("/proc/self/exe").map_err(install_error)?;
    let uid = fs::metadata("/proc/self").map_err(install_error)?.uid();
    let file = fs::symlink_metadata(&exe).map_err(install_error)?;
    let dir = fs::metadata(exe.parent().ok_or_else(|| install_error("缺少安装目录"))?)
        .map_err(install_error)?;
    if uid == 0
        || file.uid() != uid
        || dir.uid() != uid
        || !file.is_file()
        || file.nlink() != 1
        || file.dev() != running.dev()
        || file.ino() != running.ino()
        || file.mode() & 0o6022 != 0
        || dir.mode() & 0o022 != 0
        || dir.mode() & 0o200 == 0
        || !home.is_some_and(|p| exe.starts_with(p))
        || !matches!(
            exe.file_name().and_then(|x| x.to_str()),
            Some("bili-music-core" | "bili-music-core-linux-x86_64")
        )
        || exe.ends_with("target/debug/bili-music-core")
        || exe.ends_with("target/release/bili-music-core")
    {
        return Err(install_error(
            "静默更新仅适用于主目录内独立安装的便携版，请使用原安装方式升级",
        ));
    }
    Ok(exe)
}

pub fn stage_manifest(
    dir: &Path,
    m: &Manifest,
    progress: impl FnMut(usize, Option<usize>),
) -> Result<PathBuf, UpdateError> {
    m.verify()?;
    let version = validate_asset(m)?;
    target()?;
    let path = download_update(dir, &version, &m.url, &m.sha256, progress)?;
    write_receipt(dir, m)?;
    Ok(path)
}

fn write_receipt(dir: &Path, m: &Manifest) -> Result<(), UpdateError> {
    let mut tmp = NamedTempFile::new_in(dir).map_err(install_error)?;
    serde_json::to_writer(&mut tmp, m).map_err(install_error)?;
    tmp.flush().map_err(install_error)?;
    tmp.as_file().sync_all().map_err(install_error)?;
    tmp.persist(dir.join(RECEIPT)).map_err(install_error)?;
    Ok(())
}

fn digest(file: &mut NamedTempFile) -> Result<String, UpdateError> {
    use sha2::{Digest, Sha256};
    file.rewind().map_err(install_error)?;
    let mut hash = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        let n = file.read(&mut buf).map_err(install_error)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(super::encode_hex(&hash.finalize()))
}

fn install(dir: &Path, exe: &Path, pubkey: &str) -> Result<(), UpdateError> {
    let receipt = dir.join(RECEIPT);
    let m: Manifest =
        serde_json::from_reader(File::open(&receipt).map_err(install_error)?.take(65537))
            .map_err(install_error)?;
    m.verify_with(pubkey)?;
    validate_asset(&m)?;
    let asset = staged_exe_path(dir, &m.version).ok_or_else(|| install_error("版本号非法"))?;
    let meta = fs::symlink_metadata(&asset).map_err(install_error)?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err(install_error("无效的更新包"));
    }
    let original = fs::symlink_metadata(exe).map_err(install_error)?;
    if !original.is_file() {
        return Err(install_error("程序路径已改变"));
    }
    let mut src = File::open(&asset).map_err(install_error)?.take(LIMIT + 1);
    let parent = exe.parent().ok_or_else(|| install_error("缺少安装目录"))?;
    let mut temp = NamedTempFile::new_in(parent).map_err(install_error)?;
    let len = io::copy(&mut src, &mut temp).map_err(install_error)?;
    temp.rewind().map_err(install_error)?;
    let mut header = [0u8; 64];
    temp.read_exact(&mut header).map_err(install_error)?;
    if len > LIMIT
        || &header[..7] != b"\x7fELF\x02\x01\x01"
        || !matches!(&header[16..18], [2 | 3, 0])
        || header[18..20] != [62, 0]
        || !m.matches_sha256(&digest(&mut temp)?)
    {
        return Err(install_error("Linux 更新包格式或摘要不符"));
    }
    let mode = original.mode() & 0o755;
    temp.as_file()
        .set_permissions(Permissions::from_mode(mode | 0o700))
        .map_err(install_error)?;
    temp.as_file().sync_all().map_err(install_error)?;
    // 若同时运行的实例已经更新了目标，禁止再用旧进程的版本判断覆盖它。
    let latest = fs::symlink_metadata(exe).map_err(install_error)?;
    if (original.dev(), original.ino()) != (latest.dev(), latest.ino()) {
        return Err(install_error("安装期间程序已被替换"));
    }
    temp.persist(exe).map_err(install_error)?;
    let _ = File::open(parent).and_then(|f| f.sync_all());
    let _ = fs::remove_file(receipt);
    let _ = fs::remove_file(asset);
    Ok(())
}

pub fn launch_if_ready(dir: &Path) -> bool {
    if !dir.join(RECEIPT).is_file() {
        return false;
    }
    match target().and_then(|path| install(dir, &path, UPDATE_PUBKEY_HEX)) {
        Ok(()) => true,
        Err(err) => {
            eprintln!("[bili-music] 未安装 Linux 更新: {err}");
            false
        }
    }
}

#[cfg(all(test, target_arch = "x86_64"))]
mod tests {
    use super::*;
    use crate::update::{download::download_from_candidates, encode_hex};
    use ed25519_dalek::{Signer, SigningKey};
    use sha2::{Digest, Sha256};
    use std::net::TcpListener;

    fn signed(data: &[u8], v: &str) -> (Manifest, String) {
        let mut m = Manifest {
            version: v.into(),
            notes: String::new(),
            pub_date: String::new(),
            url: format!(
                "https://github.com/wnfxsa1213/bili-music-core/releases/download/linux-v{v}/bili-music-core-linux-x86_64"
            ),
            sha256: encode_hex(&Sha256::digest(data)),
            signature: String::new(),
        };
        let key = SigningKey::from_bytes(&[42; 32]);
        m.signature = encode_hex(&key.sign(m.payload().as_bytes()).to_bytes());
        (m, encode_hex(&key.verifying_key().to_bytes()))
    }

    fn serve(data: Vec<u8>) -> String {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/asset", server.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut sock, _) = server.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = sock.read(&mut buf).unwrap();
            write!(
                sock,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                data.len()
            )
            .unwrap();
            sock.write_all(&data).unwrap();
        });
        url
    }

    #[test]
    fn signed_loopback_update_installs_and_cleans_up() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let target = dir.join("bili-music-core");
        fs::write(&target, b"old").unwrap();
        let data = fs::read("/bin/true").unwrap();
        let (m, key) = signed(&data, "900.2.3");
        let result = crate::update::check::check_from_candidates_with_key(
            &[serve(serde_json::to_vec(&m).unwrap())],
            &current(),
            &key,
        )
        .unwrap();
        let crate::update::UpdateCheck::Available { manifest, version } = result else {
            panic!()
        };
        assert_eq!(validate_asset(&manifest).unwrap(), version);
        let asset =
            download_from_candidates(&[serve(data.clone())], dir, &version, &m.sha256, |_, _| {})
                .unwrap();
        write_receipt(dir, &manifest).unwrap();
        install(dir, &target, &key).unwrap();
        assert_eq!(fs::read(&target).unwrap(), data);
        assert_eq!(fs::metadata(&target).unwrap().mode() & 0o700, 0o700);
        assert!(!dir.join(RECEIPT).exists() && !asset.exists());
    }

    #[test]
    fn invalid_assets_leave_running_file_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let target = dir.join("bili-music-core");
        fs::write(&target, b"old").unwrap();
        let good = fs::read("/bin/true").unwrap();
        let mut arm = good.clone();
        arm[18] = 183;
        for (data, v) in [
            (&b"MZ"[..], "900.2.3"),
            (&arm, "900.2.3"),
            (&good, "0.0.1"),
            (&good, "900.2.3-rc1"),
        ] {
            let (m, key) = signed(data, v);
            write_receipt(dir, &m).unwrap();
            fs::write(staged_exe_path(dir, v).unwrap(), data).unwrap();
            assert!(install(dir, &target, &key).is_err());
            assert_eq!(fs::read(&target).unwrap(), b"old");
        }
        let (mut m, key) = signed(&good, "900.2.3");
        write_receipt(dir, &m).unwrap();
        let path = staged_exe_path(dir, &m.version).unwrap();
        let mut corrupt = good.clone();
        corrupt.push(1);
        fs::write(&path, corrupt).unwrap();
        assert!(install(dir, &target, &key).is_err());
        fs::write(&path, &good).unwrap();
        assert!(install(dir, &target, UPDATE_PUBKEY_HEX).is_err());
        m.url.push_str(".exe");
        write_receipt(dir, &m).unwrap();
        assert!(install(dir, &target, &key).is_err());
        m.url.truncate(m.url.len() - 4);
        m.signature = "00".repeat(64);
        write_receipt(dir, &m).unwrap();
        assert!(install(dir, &target, &key).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"old");
    }
}
