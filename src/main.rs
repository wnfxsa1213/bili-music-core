#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

// Phase 0 本地 WAV 引擎保留编译以维持依赖与既有文件不变，Phase 3B 不实例化也不调用它。
#[allow(dead_code)]
mod audio;
mod app_icon;
mod platform;
#[cfg(not(target_os = "linux"))]
mod tray;
mod ui;

slint::include_modules!();

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use slint::{CloseRequestResponse, ComponentHandle};
use ui::UiController;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    platform::init_app_identity();
    let ui = MainWindow::new()?;
    ui.global::<Desktop>().set_linux(cfg!(target_os = "linux"));
    let weak = ui.as_weak();
    ui.on_minimize_app(move || {
        if let Some(ui) = weak.upgrade() {
            ui.window().set_minimized(true);
        }
    });
    ui.set_app_icon(app_icon::window_icon());
    ui.set_reward_image(app_icon::reward_image());
    let exit_on_close = Arc::new(AtomicBool::new(false));
    let controller = UiController::new(ui.as_weak(), Arc::clone(&exit_on_close));
    controller.bind(&ui);
    controller.sync(&ui);

    let close_controller = Rc::clone(&controller);
    let close_exit_flag = Arc::clone(&exit_on_close);
    let weak = ui.as_weak();
    ui.window().on_close_requested(move || {
        let tray_available = !cfg!(target_os = "linux") || weak.upgrade()
            .is_some_and(|ui| ui.global::<Desktop>().get_tray_available());
        if !tray_available || close_exit_flag.load(Ordering::Relaxed) {
            close_controller.persist_session_before_quit();
            close_controller.launch_staged_before_quit();
            slint::quit_event_loop().ok();
        }
        CloseRequestResponse::HideWindow
    });

    ui.show()?;
    #[cfg(not(target_os = "linux"))]
    let _tray = tray::Tray::new(&ui)?;

    let starter = Rc::clone(&controller);
    slint::Timer::single_shot(Duration::from_millis(0), move || {
        starter.start();
    });
    if cfg!(any(windows, target_os = "linux")) {
        let update_starter = Rc::clone(&controller);
        slint::Timer::single_shot(Duration::from_secs(3), move || {
            update_starter.startup_update_check();
        });
    }
    apply_window_chrome_when_ready(0);

    println!("bili-music-core 已启动（连接本地音乐库）");
    slint::run_event_loop_until_quit()?;

    #[cfg(not(target_os = "linux"))]
    drop(_tray);
    drop(controller);
    println!("已退出");
    Ok(())
}

/// 主窗口创建/显示是异步的：首次立即尝试，之后短暂等待重试任务栏大图标、启动居中与 DWM 圆角，最多约 1 秒。
fn apply_window_chrome_when_ready(attempt: u8) {
    let delay_ms = if attempt == 0 { 0 } else { 100 };
    slint::Timer::single_shot(Duration::from_millis(delay_ms), move || {
        let icon_done = app_icon::apply_taskbar_icon();
        let chrome_done = platform::apply_window_chrome();
        if !(icon_done && chrome_done) && attempt < 10 {
            apply_window_chrome_when_ready(attempt + 1);
        }
    });
}
