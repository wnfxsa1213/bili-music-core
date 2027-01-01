#[cfg(windows)]
mod aumid;
#[cfg(windows)]
mod smtc;
#[cfg(windows)]
mod theme;
mod types;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::PlatformIntegration;
#[cfg(windows)]
mod chrome;
#[cfg(windows)]
mod win;
#[cfg(windows)]
mod window;

pub use types::{
    GlobalHotKey, HotKeyConfig, MediaButton, PlatformEvent, PlatformPlaybackState,
    action_from_index, action_label, parse_key_token,
};

#[cfg(windows)]
pub use aumid::init_app_identity;
#[cfg(windows)]
pub use chrome::apply_window_chrome;
#[cfg(windows)]
pub(crate) use chrome::find_main_window;
#[cfg(windows)]
pub use theme::system_uses_light_theme;
#[cfg(windows)]
pub use win::PlatformIntegration;
#[cfg(not(any(windows, target_os = "linux")))]
pub use stub::PlatformIntegration;

#[cfg(not(windows))]
pub fn init_app_identity() {}

#[cfg(not(windows))]
pub fn apply_window_chrome() -> bool {
    true
}

#[cfg(not(windows))]
pub fn system_uses_light_theme() -> bool {
    false
}

#[cfg(not(any(windows, target_os = "linux")))]
mod stub {
    use super::{HotKeyConfig, PlatformEvent, PlatformPlaybackState};

    pub struct PlatformIntegration;

    impl PlatformIntegration {
        pub fn start(
            _initial_hotkeys: HotKeyConfig,
            _on_event: impl Fn(PlatformEvent) + Send + Sync + 'static,
        ) -> Result<Self, String> {
            Ok(Self)
        }

        pub fn update_hotkeys(&self, _config: HotKeyConfig) {}

        pub fn update_now_playing(
            &self,
            _title: &str,
            _artist: &str,
            _state: PlatformPlaybackState,
            _cover: Option<&std::path::Path>,
        ) {
        }

        pub fn update_progress(&self, _position_secs: f64, _duration_secs: f64) {}
    }
}
