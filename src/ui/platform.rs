use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use slint::Weak;

use crate::MainWindow;
use crate::platform::{
    GlobalHotKey, MediaButton, PlatformEvent, PlatformIntegration, PlatformPlaybackState,
};
use crate::ui::dispatch::lock_state;
use crate::ui::render;
use crate::ui::state::AppState;
use bili_music_core::playback::{PlaybackCommand, PlaybackStatus};

/// 共享的平台集成槽位：UiController 持有用于退出释放，播放事件分发闭包读取用于 系统媒体控制器 同步。
pub(crate) type PlatformSlot = Arc<Mutex<Option<Arc<PlatformIntegration>>>>;
/// 平台事件与界面共用播放控制器。
pub(crate) type PlaybackSenderSlot = Arc<Mutex<Option<Sender<PlaybackCommand>>>>;

impl AppState {
    /// 当前播放位置（秒）：由最近一次进度事件的比例与当前曲目时长估算。
    pub(crate) fn current_position_secs(&self) -> f64 {
        let duration = self
            .playback_current_item()
            .map(|item| item.duration)
            .or_else(|| self.current_song.as_ref().map(|song| song.duration))
            .unwrap_or(0);
        if duration <= 0 {
            return 0.0;
        }
        let duration = duration as f64;
        (f64::from(self.progress.clamp(0.0, 1.0)) * duration).clamp(0.0, duration)
    }

    /// 供 系统媒体控制器 同步的当前曲目信息、播放状态与本地封面缩略图路径。
    pub(crate) fn platform_now_playing(
        &self,
    ) -> (
        String,
        String,
        PlatformPlaybackState,
        Option<std::path::PathBuf>,
    ) {
        let state = match self.playback_status {
            PlaybackStatus::Playing => PlatformPlaybackState::Playing,
            PlaybackStatus::Paused => PlatformPlaybackState::Paused,
            PlaybackStatus::Stopped | PlaybackStatus::Error => PlatformPlaybackState::Stopped,
        };
        let cover = self
            .current_song
            .as_ref()
            .and_then(|song| self.cover_path(&song.cover));
        if let Some(item) = self.playback_current_item() {
            return (item.title.clone(), item.artist.clone(), state, cover);
        }
        if let Some(song) = &self.current_song {
            return (song.title.clone(), song.artist.clone(), state, cover);
        }
        (String::new(), String::new(), state, None)
    }

    /// 处理平台事件（媒体键/休眠恢复），返回需要发送给播放控制器的命令。
    pub(crate) fn handle_platform_event(&mut self, event: PlatformEvent) -> Vec<PlaybackCommand> {
        match event {
            #[cfg(target_os = "linux")]
            PlatformEvent::Stop => vec![PlaybackCommand::Stop],
            #[cfg(target_os = "linux")]
            PlatformEvent::Raise
            | PlatformEvent::Quit
            | PlatformEvent::TrayAvailable(_)
            | PlatformEvent::Seek(..)
            | PlatformEvent::Volume(_) => Vec::new(),
            PlatformEvent::MediaButton(button) => match button {
                MediaButton::Play => {
                    // 用户显式播放优先于休眠恢复，丢弃待恢复位置。
                    self.suspend_resume_position = None;
                    match self.playback_status {
                        PlaybackStatus::Playing => Vec::new(),
                        PlaybackStatus::Paused => vec![PlaybackCommand::Play],
                        PlaybackStatus::Stopped | PlaybackStatus::Error => {
                            if self.playback_current_song_id().is_some() {
                                vec![PlaybackCommand::Play]
                            } else {
                                self.toggle_play_command().into_iter().collect()
                            }
                        }
                    }
                }
                MediaButton::Pause => vec![PlaybackCommand::Pause],
                MediaButton::Next => self.play_next_command().into_iter().collect(),
                MediaButton::Previous => self.play_prev_command().into_iter().collect(),
            },
            PlatformEvent::GlobalHotKey(hotkey) => match hotkey {
                // 与界面/托盘的播放按钮一致：复用现有切换语义并清除挂起待恢复位置。
                GlobalHotKey::PlayPause => self.toggle_play_command().into_iter().collect(),
                GlobalHotKey::Previous => self.play_prev_command().into_iter().collect(),
                GlobalHotKey::Next => self.play_next_command().into_iter().collect(),
                GlobalHotKey::ToggleWindow => Vec::new(),
            },
            PlatformEvent::Suspend => {
                if self.playback_status == PlaybackStatus::Playing {
                    self.suspend_resume_position = Some(self.current_position_secs());
                    vec![PlaybackCommand::Pause]
                } else {
                    self.suspend_resume_position = None;
                    Vec::new()
                }
            }
            PlatformEvent::Resume => match self.suspend_resume_position.take() {
                Some(position_secs) if self.playback_current_song_id().is_some() => {
                    vec![PlaybackCommand::RecoverAfterSuspend { position_secs }]
                }
                _ => Vec::new(),
            },
            PlatformEvent::ThemeChanged(light) => {
                self.light_theme = light;
                Vec::new()
            }
            PlatformEvent::HotKeysUpdated { failed } => {
                self.handle_hotkeys_updated(failed);
                Vec::new()
            }
        }
    }
}

/// 播放事件更新 AppState 后同步 系统媒体控制器：进度事件只更新时间线，其余事件更新曲目与播放状态。
pub(crate) fn sync_platform(
    slot: &PlatformSlot,
    state: &Mutex<AppState>,
    progress: Option<(f64, f64)>,
) {
    let platform = match slot.lock() {
        Ok(slot) => slot.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    let Some(platform) = platform else {
        return;
    };
    if let Some((position_secs, duration_secs)) = progress {
        platform.update_progress(position_secs, duration_secs);
        return;
    }
    let state = lock_state(state);
    let (title, artist, playback_state, cover) = state.platform_now_playing();
    #[cfg(target_os = "linux")]
    platform.update_now_playing(
        state.playback_current_song_id(),
        &title,
        &artist,
        playback_state,
        cover.as_deref(),
        state.volume,
    );
    #[cfg(not(target_os = "linux"))]
    platform.update_now_playing(&title, &artist, playback_state, cover.as_deref());
}

/// 平台线程事件 → UI 线程：更新 AppState、发送播放命令并刷新界面。
pub(crate) fn dispatch_platform_event(
    event: PlatformEvent,
    state: Arc<Mutex<AppState>>,
    ui: Weak<MainWindow>,
    sender: PlaybackSenderSlot,
) {
    if let Err(err) = slint::invoke_from_event_loop(move || {
        let Some(ui) = ui.upgrade() else {
            return;
        };
        #[cfg(target_os = "linux")]
        {
            use slint::ComponentHandle;
            let desktop = ui.global::<crate::Desktop>();
            let show = || {
                let _ = ui.show();
                ui.window().set_minimized(false);
            };
            match event {
                PlatformEvent::Quit => return ui.invoke_quit_app(),
                PlatformEvent::Raise => return show(),
                PlatformEvent::TrayAvailable(available) => {
                    desktop.set_tray_available(available);
                    if !available && !ui.window().is_visible() {
                        show();
                    }
                    return;
                }
                PlatformEvent::Seek(pos, duration) => {
                    return ui.invoke_seek(pos as f32 / duration as f32);
                }
                PlatformEvent::Volume(value) => return ui.invoke_set_volume(value),
                PlatformEvent::GlobalHotKey(GlobalHotKey::ToggleWindow) => {
                    if !ui.window().is_visible() || ui.window().is_minimized() {
                        show();
                    } else if desktop.get_tray_available() {
                        let _ = ui.hide();
                    } else {
                        ui.window().set_minimized(true);
                    }
                    return;
                }
                _ => {}
            }
        }
        #[cfg(not(target_os = "linux"))]
        let toggle_window = matches!(
            event,
            PlatformEvent::GlobalHotKey(GlobalHotKey::ToggleWindow)
        );
        let commands = {
            let mut state = lock_state(&state);
            state.handle_platform_event(event)
        };
        if let Ok(sender) = sender.lock()
            && let Some(sender) = sender.as_ref()
        {
            for command in commands {
                let _ = sender.send(command);
            }
        }
        let snapshot = {
            let state = lock_state(&state);
            render::snapshot(&state)
        };
        snapshot.apply(&ui);
        #[cfg(not(target_os = "linux"))]
        if toggle_window {
            crate::tray::toggle_main_window(&ui);
        }
    }) {
        eprintln!("[bili-music] 无法投递平台事件: {err}");
    }
}
