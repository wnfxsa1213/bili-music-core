#[cfg(windows)]
use std::path::PathBuf;
#[cfg(windows)]
use std::sync::OnceLock;

#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;

const WINDOW_ICON_SIZE: u32 = 64;
#[cfg(not(target_os = "linux"))]
const TRAY_ICON_SIZE: u32 = 32;
const WINDOW_ICON_RGBA: &[u8] = include_bytes!("../assets/icon-64.rgba");
#[cfg(not(target_os = "linux"))]
const TRAY_ICON_RGBA: &[u8] = include_bytes!("../assets/icon-32.rgba");
#[cfg(windows)]
const SHORTCUT_ICON_ICO: &[u8] = include_bytes!("../assets/icon.ico");
const REWARD_CODE_PNG: &[u8] = include_bytes!("../assets/reward-code.png");
const REWARD_IMAGE_SIZE: u32 = 256;

pub fn window_icon() -> slint::Image {
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(
        WINDOW_ICON_SIZE,
        WINDOW_ICON_SIZE,
    );
    buffer
        .make_mut_bytes()
        .copy_from_slice(WINDOW_ICON_RGBA);
    slint::Image::from_rgba8(buffer)
}

/// 关于页微信赞赏码：解码并缩放为 2x 展示尺寸的 RGBA 缓冲。
pub fn reward_image() -> slint::Image {
    match reward_image_from_png(REWARD_CODE_PNG) {
        Ok(image) => image,
        Err(err) => {
            eprintln!("[bili-music] 加载赞赏码图片失败: {err}");
            slint::Image::default()
        }
    }
}

fn reward_image_from_png(bytes: &[u8]) -> Result<slint::Image, String> {
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(|err| err.to_string())?;
    let resized = image.resize_exact(
        REWARD_IMAGE_SIZE,
        REWARD_IMAGE_SIZE,
        image::imageops::FilterType::Triangle,
    );
    let rgba = resized.to_rgba8();
    let mut buffer =
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(rgba.width(), rgba.height());
    buffer.make_mut_bytes().copy_from_slice(rgba.as_raw());
    Ok(slint::Image::from_rgba8(buffer))
}

#[cfg(not(target_os = "linux"))]
pub fn tray_icon() -> Result<tray_icon::Icon, String> {
    tray_icon::Icon::from_rgba(
        TRAY_ICON_RGBA.to_vec(),
        TRAY_ICON_SIZE,
        TRAY_ICON_SIZE,
    )
    .map_err(|err| format!("创建托盘图标失败: {err}"))
}

/// 将多尺寸 ICO 写入本地应用数据目录，供开始菜单快捷方式引用。
#[cfg(windows)]
pub fn write_shortcut_icon() -> Result<PathBuf, String> {
    SHORTCUT_ICON_PATH
        .get_or_init(write_shortcut_icon_once)
        .clone()
}

#[cfg(windows)]
fn write_shortcut_icon_once() -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| "缺少 LOCALAPPDATA 环境变量".to_string())?;
    let dir = base.join("bili-music-core");
    std::fs::create_dir_all(&dir).map_err(|err| format!("创建图标目录失败: {err}"))?;
    let path = dir.join("app.ico");
    let needs_write = match std::fs::read(&path) {
        Ok(existing) => existing != SHORTCUT_ICON_ICO,
        Err(_) => true,
    };
    if needs_write {
        std::fs::write(&path, SHORTCUT_ICON_ICO).map_err(|err| format!("写入图标失败: {err}"))?;
    }
    Ok(path)
}

#[cfg(windows)]
static SHORTCUT_ICON_PATH: OnceLock<Result<PathBuf, String>> = OnceLock::new();

/// Slint 只设置小图标；额外为主窗口设置大图标，供任务栏与 Alt+Tab 使用。
/// 返回 true 表示处理完成（已设置或无需重试），false 表示窗口尚未就绪。
#[cfg(windows)]
pub fn apply_taskbar_icon() -> bool {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        ICON_BIG, IMAGE_ICON, LR_DEFAULTSIZE, LR_LOADFROMFILE, LoadImageW, SendMessageW, WM_SETICON,
    };
    use windows::core::PCWSTR;

    let path = match write_shortcut_icon() {
        Ok(path) => path,
        Err(err) => {
            eprintln!("[bili-music] 加载任务栏图标失败: {err}");
            return true;
        }
    };
    let mut path_wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let Some(hwnd) = crate::platform::find_main_window() else {
        return false;
    };
    let hicon = match unsafe {
        LoadImageW(
            None,
            PCWSTR(path_wide.as_mut_ptr()),
            IMAGE_ICON,
            0,
            0,
            LR_LOADFROMFILE | LR_DEFAULTSIZE,
        )
    } {
        Ok(icon) => icon,
        Err(err) => {
            eprintln!("[bili-music] 加载任务栏图标失败: {err}");
            return true;
        }
    };
    unsafe {
        SendMessageW(
            hwnd,
            WM_SETICON,
            Some(WPARAM(ICON_BIG as usize)),
            Some(LPARAM(hicon.0 as isize)),
        );
    }
    true
}

#[cfg(not(windows))]
pub fn apply_taskbar_icon() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_reward_image_decodes() {
        assert!(
            reward_image_from_png(REWARD_CODE_PNG).is_ok(),
            "内嵌赞赏码 PNG 应可解码为 Slint 图像"
        );
    }
}
