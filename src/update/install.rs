//! 独立替换脚本：运行中的 exe 不能被覆盖，因此主进程退出后由 cmd 脚本完成覆盖与重启。

#[cfg(not(target_os = "linux"))]
use std::path::{Path, PathBuf};
#[cfg(not(target_os = "linux"))]
use std::process::Command;

#[cfg(not(target_os = "linux"))]
use super::UpdateError;

/// 替换脚本正文。参数：`%1` 父进程 pid、`%2` 新 exe、`%3` 当前 exe。
///
/// - 轮询等父进程退出；
/// - `copy /y` 覆盖为新版本（不自动重启，下次用户启动即新版本）；
/// - 删除下载包。脚本文件本身由下次启动时清理残留（`cleanup_replacer_scripts`）。
pub(super) const REPLACER_SCRIPT: &str = r#"@echo off
:wait
tasklist /FI "PID eq %1" /NH 2>nul | find " %1 " >nul
if not errorlevel 1 (
  ping -n 2 127.0.0.1 >nul
  goto wait
)
copy /y "%~2" "%~3" >nul
del "%~2" >nul 2>nul
"#;

/// 当前运行程序路径。
#[cfg(not(target_os = "linux"))]
pub fn current_exe() -> Result<PathBuf, UpdateError> {
    std::env::current_exe()
        .map_err(|e| UpdateError::Install(format!("获取当前程序路径失败：{e}")))
}

/// 写入并启动替换脚本。调用方随后必须让主进程退出（否则脚本会一直等待）。
#[cfg(not(target_os = "linux"))]
pub fn spawn_replacer(dir: &Path, new_exe: &Path, target_exe: &Path) -> Result<(), UpdateError> {
    std::fs::create_dir_all(dir)
        .map_err(|e| UpdateError::Install(format!("创建更新目录失败：{e}")))?;
    let script = dir.join(format!("update-{}.cmd", std::process::id()));
    std::fs::write(&script, REPLACER_SCRIPT)
        .map_err(|e| UpdateError::Install(format!("写入替换脚本失败：{e}")))?;

    let mut cmd = Command::new("cmd");
    cmd.arg("/c")
        .arg(&script)
        .arg(std::process::id().to_string())
        .arg(new_exe)
        .arg(target_exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map_err(|e| {
        let _ = std::fs::remove_file(&script);
        UpdateError::Install(format!("启动更新器失败：{e}"))
    })?;
    Ok(())
}
