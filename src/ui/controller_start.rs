//! UiController 的启动编排：按依赖顺序创建各后台线程与平台集成。
//!
//! 拆自 `controller.rs`，使控制器结构/消息转发的职责与启动编排分离。

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};

use bili_music_core::cache::{CacheCommand, CacheRuntime};
use bili_music_core::music::AppPreferences;
use bili_music_core::playback::{PlaybackCommand, PlaybackController};

use crate::platform::{HotKeyConfig, PlatformIntegration};
use crate::ui::cover_worker::start_cover_worker;
use crate::ui::dispatch::{
    dispatch_from_worker, dispatch_playback_event, dispatch_search_event, dispatch_update_event,
    lock_state,
};
use crate::ui::model::{CoverCommand, SearchCommand, UiError, UpdateCommand, WorkerCommand};
use crate::ui::platform::{PlaybackSenderSlot, dispatch_platform_event};
use crate::ui::search_worker::SearchWorker;
use crate::ui::service::load_startup_preferences;
use crate::ui::update_worker::UpdateWorker;
use crate::ui::worker::LibraryWorker;

use super::UiController;

impl UiController {
    /// 在事件循环启动后调用：创建后台 Service 线程并打开真实音乐库。
    pub fn start(&self) {
        if self.connection.borrow().is_some() {
            return;
        }
        let startup_prefs = load_startup_preferences();
        self.set_exit_on_close(!startup_prefs.close_to_tray);
        self.with_state(|state| state.apply_preferences(&startup_prefs));
        // 清理上次退出替换留下的命令脚本（只删残留脚本，不执行任何东西）。
        if cfg!(windows)
            && let Ok(dir) = bili_music_core::update::update_dir()
        {
            bili_music_core::update::cleanup_replacer_scripts(&dir);
        }
        let cover_sender = start_cover_worker(
            &self.cover_worker,
            Arc::clone(&self.state),
            self.ui.clone(),
            Arc::clone(&self.platform_slot),
        );
        let cache_runtime = match CacheRuntime::open_default() {
            Ok(runtime) => Some(runtime),
            Err(err) => {
                eprintln!("[bili-music] 初始化本地缓存失败，继续在线播放: {err}");
                None
            }
        };
        let cache_sender = cache_runtime
            .as_ref()
            .and_then(|runtime| self.start_cache(Arc::clone(runtime)));
        if cfg!(any(windows, target_os = "linux")) {
            self.start_update_worker();
        }
        let Some(library_sender) = self.start_library_worker(cover_sender.clone(), cache_sender)
        else {
            return;
        };
        self.start_search_worker(&library_sender, cover_sender.clone());
        let playback =
            self.start_playback(cache_runtime, &library_sender, cover_sender, &startup_prefs);
        let playback_sender: PlaybackSenderSlot = Arc::new(Mutex::new(playback.command_sender()));
        *self.playback.borrow_mut() = Some(playback);
        self.start_platform(&startup_prefs, playback_sender);
    }

    fn start_update_worker(&self) {
        let (update_sender, update_receiver) = mpsc::channel::<UpdateCommand>();
        let update_state = Arc::clone(&self.state);
        let update_ui = self.ui.clone();
        let update_worker = UpdateWorker::spawn_default(
            update_sender.clone(),
            update_receiver,
            move |event| {
                dispatch_update_event(event, Arc::clone(&update_state), update_ui.clone());
            },
        );
        if update_worker.is_alive() {
            *self.update_connection.borrow_mut() = Some((update_sender, update_worker));
        } else {
            eprintln!("[bili-music] 无法启动更新检查服务");
        }
    }

    fn start_library_worker(
        &self,
        cover_sender: Option<Sender<CoverCommand>>,
        cache_sender: Option<Sender<CacheCommand>>,
    ) -> Option<Sender<WorkerCommand>> {
        let (sender, receiver) = mpsc::channel();
        let state = Arc::clone(&self.state);
        let ui_weak = self.ui.clone();
        let event_sender = sender.clone();
        let worker = LibraryWorker::spawn_default(sender.clone(), receiver, move |event| {
            dispatch_from_worker(
                event,
                Arc::clone(&state),
                ui_weak.clone(),
                event_sender.clone(),
                cache_sender.clone(),
                cover_sender.clone(),
            );
        });
        if !worker.is_alive() {
            drop(sender);
            let mut state = lock_state(&self.state);
            state.load_fatal(UiError {
                message: "无法启动音乐库后台服务，请重启应用".to_string(),
            });
            drop(state);
            if let Some(ui) = self.ui.upgrade() {
                self.sync(&ui);
            }
            return None;
        }
        *self.connection.borrow_mut() = Some((sender.clone(), worker));
        Some(sender)
    }

    fn start_search_worker(
        &self,
        library_sender: &Sender<WorkerCommand>,
        cover_sender: Option<Sender<CoverCommand>>,
    ) {
        let (search_sender, search_receiver) = mpsc::channel::<SearchCommand>();
        let search_state = Arc::clone(&self.state);
        let search_ui = self.ui.clone();
        let library_sender = library_sender.clone();
        let search_worker =
            SearchWorker::spawn_default(search_sender.clone(), search_receiver, move |event| {
                dispatch_search_event(
                    event,
                    Arc::clone(&search_state),
                    search_ui.clone(),
                    library_sender.clone(),
                    cover_sender.clone(),
                );
            });
        if !search_worker.is_alive() {
            let mut state = lock_state(&self.state);
            state.set_error("无法启动搜索服务，请重启应用");
            drop(state);
            if let Some(ui) = self.ui.upgrade() {
                self.sync(&ui);
            }
        } else {
            *self.search_connection.borrow_mut() = Some((search_sender, search_worker));
        }
    }

    fn start_playback(
        &self,
        cache_runtime: Option<Arc<CacheRuntime>>,
        library_sender: &Sender<WorkerCommand>,
        cover_sender: Option<Sender<CoverCommand>>,
        startup_prefs: &AppPreferences,
    ) -> PlaybackController {
        let state = Arc::clone(&self.state);
        let ui = self.ui.clone();
        let platform = Arc::clone(&self.platform_slot);
        let library = library_sender.clone();
        let playback = match cache_runtime {
            Some(runtime) => PlaybackController::spawn_with_cache(
                move |event| {
                    dispatch_playback_event(
                        event,
                        Arc::clone(&state),
                        ui.clone(),
                        Arc::clone(&platform),
                        cover_sender.clone(),
                        library.clone(),
                    );
                },
                runtime,
            ),
            None => PlaybackController::spawn(move |event| {
                dispatch_playback_event(
                    event,
                    Arc::clone(&state),
                    ui.clone(),
                    Arc::clone(&platform),
                    cover_sender.clone(),
                    library.clone(),
                );
            }),
        };
        playback.send(PlaybackCommand::SetVolume(startup_prefs.volume));
        playback.send(PlaybackCommand::SetMode(startup_prefs.play_mode));
        playback
    }

    fn start_platform(&self, startup_prefs: &AppPreferences, playback_sender: PlaybackSenderSlot) {
        let platform_state = Arc::clone(&self.state);
        let platform_ui = self.ui.clone();
        match PlatformIntegration::start(
            HotKeyConfig::from_json(&startup_prefs.hotkeys_json),
            move |event| {
                dispatch_platform_event(
                    event,
                    Arc::clone(&platform_state),
                    platform_ui.clone(),
                    Arc::clone(&playback_sender),
                );
            },
        ) {
            Ok(platform) => {
                let mut slot = self
                    .platform_slot
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                *slot = Some(Arc::new(platform));
                drop(slot);
                crate::ui::platform::sync_platform(&self.platform_slot, &self.state, None);
            }
            Err(err) => {
                eprintln!("[bili-music] 初始化平台集成失败，继续以无系统媒体控制运行: {err}")
            }
        }
    }
}
