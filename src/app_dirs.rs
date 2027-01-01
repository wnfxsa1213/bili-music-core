//! 持久音乐库和可清理缓存分别使用平台的用户目录。
use std::path::PathBuf;

const APP: &str = "bili-music-core";

#[cfg(target_os = "linux")]
fn xdg_dir(value: Option<PathBuf>, home: Option<PathBuf>, fallback: &str) -> Option<PathBuf> {
    value
        .filter(|path| path.is_absolute())
        .or_else(|| {
            home.filter(|path| path.is_absolute())
                .map(|p| p.join(fallback))
        })
        .map(|path| path.join(APP))
}

#[cfg(target_os = "linux")]
fn resolve(key: &str, fallback: &str) -> Option<PathBuf> {
    xdg_dir(
        std::env::var_os(key).map(PathBuf::from),
        std::env::var_os("HOME").map(PathBuf::from),
        fallback,
    )
}

pub(crate) fn data_dir() -> Result<PathBuf, String> {
    #[cfg(target_os = "linux")]
    let base = resolve("XDG_DATA_HOME", ".local/share");
    #[cfg(not(target_os = "linux"))]
    let base = std::env::var_os("LOCALAPPDATA")
        .filter(|dir| !dir.is_empty())
        .map(|dir| PathBuf::from(dir).join(APP));
    base.ok_or_else(|| "无法确定用户数据目录".to_string())
}

pub(crate) fn cache_dir() -> Result<PathBuf, String> {
    #[cfg(target_os = "linux")]
    {
        resolve("XDG_CACHE_HOME", ".cache").ok_or_else(|| "无法确定缓存目录".to_string())
    }
    #[cfg(not(target_os = "linux"))]
    data_dir()
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn absolute_xdg_dir_takes_priority_and_needs_no_home() {
        for home in [None, Some(PathBuf::from("/home/test"))] {
            assert_eq!(
                xdg_dir(Some("/srv/data".into()), home, ".local/share"),
                Some("/srv/data/bili-music-core".into())
            );
        }
    }

    #[test]
    fn invalid_or_missing_xdg_uses_home_and_separate_roots() {
        for value in [None, Some(PathBuf::new()), Some("relative".into())] {
            let home = Some(PathBuf::from("/home/test"));
            assert_eq!(
                xdg_dir(value.clone(), home.clone(), ".local/share"),
                Some("/home/test/.local/share/bili-music-core".into())
            );
            assert_eq!(
                xdg_dir(value, home, ".cache"),
                Some("/home/test/.cache/bili-music-core".into())
            );
        }
    }

    #[test]
    fn missing_roots_never_fall_back_to_working_directory() {
        assert_eq!(xdg_dir(None, None, ".cache"), None);
        assert_eq!(xdg_dir(None, Some("relative".into()), ".cache"), None);
    }
}
