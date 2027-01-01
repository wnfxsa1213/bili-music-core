use std::sync::atomic::Ordering;

use bili_music_core::cache::CacheCommand;
use bili_music_core::playback::PlaybackCommand;

use crate::MainWindow;
use crate::platform::HotKeyConfig;
use crate::ui::model::{SearchCommand, UpdateCommand};

use super::UiController;

impl UiController {
    pub(crate) fn set_exit_on_close(&self, exit: bool) {
        self.exit_on_close.store(exit, Ordering::Relaxed);
    }

    pub(crate) fn update_hotkeys(&self, config: HotKeyConfig) {
        let platform = self
            .platform_slot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if let Some(platform) = platform {
            platform.update_hotkeys(config);
        }
    }

    /// 退出前保存当前播放会话进度（发送到后台线程后按队列顺序处理）。
    pub(crate) fn persist_session_before_quit(&self) {
        self.with_state(|state| {
            let position = state.current_position_secs();
            state.queue_session_save(position);
        });
        self.flush_pending_worker();
    }

    /// 启动后延迟触发一次性更新检查（关闭模式下自动跳过）。
    pub fn startup_update_check(&self) {
        let mode = self.with_state(|state| state.request_startup_update_check());
        if let Some(mode) = mode {
            self.send_update_command(UpdateCommand::Check { mode });
            if let Some(ui) = self.ui.upgrade() {
                self.sync(&ui);
            }
        }
    }

    pub(crate) fn send_update_command(&self, command: UpdateCommand) {
        if let Some(connection) = self.update_connection.borrow().as_ref() {
            let _ = connection.0.send(command);
        }
    }

    /// 退出前交接已暂存的静默更新（静默模式下由各平台执行安装）。
    pub(crate) fn launch_staged_before_quit(&self) {
        if !cfg!(any(windows, target_os = "linux")) {
            return;
        }
        let silent = self.with_state(|state| {
            state.update_mode == bili_music_core::update::UpdateMode::Silent
        });
        if !silent {
            return;
        }
        let Ok(dir) = bili_music_core::update::update_dir() else {
            return;
        };
        let _ = bili_music_core::update::launch_if_ready(&dir);
    }

    pub(crate) fn apply_cache_command(&self, ui: &MainWindow, command: Option<CacheCommand>) {
        if let Some(command) = command {
            self.send_cache(vec![command]);
        }
        self.sync(ui);
    }

    pub(crate) fn apply_search_commands(&self, ui: &MainWindow, commands: Vec<SearchCommand>) {
        if let Some(connection) = self.search_connection.borrow().as_ref() {
            for command in commands {
                let _ = connection.0.send(command);
            }
        }
        self.sync(ui);
    }

    pub(crate) fn apply_playback_command(&self, ui: &MainWindow, command: Option<PlaybackCommand>) {
        #[cfg(target_os = "linux")]
        if matches!(command, Some(PlaybackCommand::SetVolume(_))) {
            crate::ui::platform::sync_platform(&self.platform_slot, &self.state, None);
        }
        if let Some(command) = command
            && let Some(playback) = self.playback.borrow().as_ref()
        {
            playback.send(command);
        }
        self.flush_pending_playback();
        self.flush_pending_worker();
        self.sync(ui);
    }

    /// 把状态层排队的播放命令（如确认清空队列）发送给播放控制器。
    pub(crate) fn flush_pending_playback(&self) {
        let commands = self.with_state(|state| state.take_pending_playback());
        if commands.is_empty() {
            return;
        }
        if let Some(playback) = self.playback.borrow().as_ref() {
            for command in commands {
                playback.send(command);
            }
        }
    }
}
