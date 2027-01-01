//! 桌面服务各自订阅最新状态。一个服务不可用时，其余服务仍可运行。
mod hotkeys;
mod mpris;
mod tray;

use super::{GlobalHotKey, HotKeyConfig, MediaButton, PlatformEvent, PlatformPlaybackState};
use ashpd::desktop::settings::{ColorScheme, Settings};
use futures_lite::StreamExt;
use std::sync::Arc;
use tokio::sync::watch;

type Emit = Arc<dyn Fn(PlatformEvent) + Send + Sync>;
type Error = Box<dyn std::error::Error + Send + Sync>;

#[derive(Clone, PartialEq)]
struct Track {
    id: Option<i64>,
    title: String,
    artist: String,
    art: Option<url::Url>,
    length: i64,
}

#[derive(Clone)]
struct Player {
    track: Arc<Track>,
    status: PlatformPlaybackState,
    position: i64,
    volume: f64,
}

pub struct PlatformIntegration {
    keys: watch::Sender<HotKeyConfig>,
    player: watch::Sender<Player>,
    _stop: tokio::sync::oneshot::Sender<()>,
}

impl PlatformIntegration {
    pub fn start(
        initial: HotKeyConfig,
        callback: impl Fn(PlatformEvent) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let emit: Emit = Arc::new(callback);
        let (keys, key_rx) = watch::channel(initial);
        let (player, rx) = watch::channel(Player {
            track: Arc::new(Track {
                id: None,
                title: String::new(),
                artist: String::new(),
                art: None,
                length: 0,
            }),
            status: PlatformPlaybackState::Stopped,
            position: 0,
            volume: 0.7,
        });
        let (stop, shutdown) = tokio::sync::oneshot::channel();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        std::thread::Builder::new()
            .name("bili-linux-desktop".into())
            .spawn(move || {
                runtime.block_on(async move {
                    let tray_events = emit.clone();
                    let tray_rx = rx.clone();
                    tokio::spawn(async move {
                        if let Err(err) = tray::run(tray_rx, tray_events.clone()).await {
                            eprintln!("[bili-music] 托盘不可用: {err}");
                        }
                        tray_events(PlatformEvent::TrayAvailable(false));
                    });
                    let media = emit.clone();
                    tokio::spawn(async move {
                        if let Err(err) = mpris::run(rx, media).await {
                            eprintln!("[bili-music] MPRIS 不可用: {err}");
                        }
                    });
                    let theme = emit.clone();
                    tokio::spawn(async move {
                        if let Err(err) = follow_theme(theme).await {
                            eprintln!("[bili-music] 系统配色不可用: {err}");
                        }
                    });
                    tokio::spawn(hotkeys::run(key_rx, emit));
                    let _ = shutdown.await;
                });
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            keys,
            player,
            _stop: stop,
        })
    }

    pub fn update_hotkeys(&self, config: HotKeyConfig) {
        self.keys.send_replace(config);
    }

    pub fn update_now_playing(
        &self,
        id: Option<i64>,
        title: &str,
        artist: &str,
        status: PlatformPlaybackState,
        cover: Option<&std::path::Path>,
        volume: f32,
    ) {
        self.player.send_modify(|p| {
            let same = id == p.track.id;
            let track = Track {
                id,
                title: title.to_owned(),
                artist: artist.to_owned(),
                art: cover.and_then(|path| url::Url::from_file_path(path).ok()),
                length: if same { p.track.length } else { 0 },
            };
            if *p.track != track {
                p.track = Arc::new(track);
            }
            if !same || status == PlatformPlaybackState::Stopped {
                p.position = 0;
            }
            p.status = status;
            p.volume = volume.into();
        });
    }

    pub fn update_progress(&self, position: f64, duration: f64) {
        self.player.send_modify(|p| {
            p.position = micros(position);
            let length = micros(duration);
            if p.track.length != length {
                Arc::make_mut(&mut p.track).length = length;
            }
        });
    }
}

fn micros(seconds: f64) -> i64 {
    (seconds.max(0.) * 1_000_000.).round() as i64
}

async fn follow_theme(emit: Emit) -> Result<(), Error> {
    let settings = Settings::new().await?;
    let mut changes = settings.receive_color_scheme_changed().await?;
    let apply = |scheme| {
        emit(PlatformEvent::ThemeChanged(
            scheme != ColorScheme::PreferDark,
        ))
    };
    if let Ok(scheme) = settings.color_scheme().await {
        apply(scheme);
    }
    while let Some(scheme) = changes.next().await {
        apply(scheme);
    }
    Ok(())
}
