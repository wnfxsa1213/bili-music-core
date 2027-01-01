#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum MediaButton {
    Play,
    Pause,
    Next,
    Previous,
}

/// 全局快捷键：应用隐藏/托盘/未聚焦时由平台线程触发。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlobalHotKey {
    PlayPause,
    Previous,
    Next,
    ToggleWindow,
}

pub const VK_DEFAULT_PLAY_PAUSE: u32 = b'P' as u32;
pub const VK_DEFAULT_PREVIOUS: u32 = 0x25; // VK_LEFT
pub const VK_DEFAULT_NEXT: u32 = 0x27; // VK_RIGHT
pub const VK_DEFAULT_TOGGLE_WINDOW: u32 = b'H' as u32;

/// 全局快捷键配置：修饰键固定 Ctrl+Alt，仅自定义按键（虚拟键码）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HotKeyConfig {
    pub play_pause: u32,
    pub previous: u32,
    pub next: u32,
    pub toggle_window: u32,
}

impl Default for HotKeyConfig {
    fn default() -> Self {
        Self {
            play_pause: VK_DEFAULT_PLAY_PAUSE,
            previous: VK_DEFAULT_PREVIOUS,
            next: VK_DEFAULT_NEXT,
            toggle_window: VK_DEFAULT_TOGGLE_WINDOW,
        }
    }
}

impl HotKeyConfig {
    pub fn from_json(json: &str) -> Self {
        let trimmed = json.trim();
        if trimmed.is_empty() {
            return Self::default();
        }
        match serde_json::from_str::<Self>(trimmed) {
            Ok(config) if config.is_valid() => config,
            _ => Self::default(),
        }
    }

    pub fn to_json(self) -> String {
        serde_json::to_string(&self).unwrap_or_default()
    }

    pub fn is_valid(&self) -> bool {
        let all = [
            self.play_pause,
            self.previous,
            self.next,
            self.toggle_window,
        ];
        all.iter().all(|vk| is_supported_vk(*vk))
            && all
                .iter()
                .enumerate()
                .all(|(i, vk)| all.iter().skip(i + 1).all(|other| other != vk))
    }

    pub fn vk_for(&self, action: GlobalHotKey) -> u32 {
        match action {
            GlobalHotKey::PlayPause => self.play_pause,
            GlobalHotKey::Previous => self.previous,
            GlobalHotKey::Next => self.next,
            GlobalHotKey::ToggleWindow => self.toggle_window,
        }
    }

    pub fn set_vk(&mut self, action: GlobalHotKey, vk: u32) {
        match action {
            GlobalHotKey::PlayPause => self.play_pause = vk,
            GlobalHotKey::Previous => self.previous = vk,
            GlobalHotKey::Next => self.next = vk,
            GlobalHotKey::ToggleWindow => self.toggle_window = vk,
        }
    }

    pub fn conflicts_with(&self, action: GlobalHotKey, vk: u32) -> bool {
        Self::actions()
            .into_iter()
            .any(|other| other != action && self.vk_for(other) == vk)
    }

    pub fn label_for(&self, action: GlobalHotKey) -> String {
        format!("Ctrl+Alt+{}", key_name(self.vk_for(action)))
    }

    pub fn actions() -> [GlobalHotKey; 4] {
        [
            GlobalHotKey::PlayPause,
            GlobalHotKey::Previous,
            GlobalHotKey::Next,
            GlobalHotKey::ToggleWindow,
        ]
    }
}

pub fn action_from_index(index: i32) -> Option<GlobalHotKey> {
    match index {
        1 => Some(GlobalHotKey::PlayPause),
        2 => Some(GlobalHotKey::Previous),
        3 => Some(GlobalHotKey::Next),
        4 => Some(GlobalHotKey::ToggleWindow),
        _ => None,
    }
}

pub fn action_label(action: GlobalHotKey) -> &'static str {
    match action {
        GlobalHotKey::PlayPause => "播放 / 暂停",
        GlobalHotKey::Previous => "上一首",
        GlobalHotKey::Next => "下一首",
        GlobalHotKey::ToggleWindow => "显示 / 隐藏主窗口",
    }
}

pub fn key_name(vk: u32) -> String {
    match vk {
        0x25 => "←".to_string(),
        0x26 => "↑".to_string(),
        0x27 => "→".to_string(),
        0x28 => "↓".to_string(),
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk)
            .map(|ch| ch.to_string())
            .unwrap_or_else(|| format!("VK{vk}")),
        _ => format!("VK{vk}"),
    }
}

/// 把界面输入解析为虚拟键码：字母/数字单字符或方向键标记。
pub fn parse_key_token(input: &str) -> Option<u32> {
    let trimmed = input.trim();
    match trimmed {
        "←" | "LEFT" => Some(0x25),
        "↑" | "UP" => Some(0x26),
        "→" | "RIGHT" => Some(0x27),
        "↓" | "DOWN" => Some(0x28),
        _ => {
            let mut chars = trimmed.chars();
            let ch = chars.next()?;
            if chars.next().is_some() || !ch.is_ascii_alphanumeric() {
                return None;
            }
            let upper = ch.to_ascii_uppercase();
            let vk = upper as u32;
            is_supported_vk(vk).then_some(vk)
        }
    }
}

pub fn is_supported_vk(vk: u32) -> bool {
    (0x41..=0x5A).contains(&vk)
        || (0x30..=0x39).contains(&vk)
        || (0x25..=0x28).contains(&vk)
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum PlatformEvent {
    #[cfg(target_os = "linux")]
    TrayAvailable(bool),
    #[cfg(target_os = "linux")]
    Raise,
    #[cfg(target_os = "linux")]
    Quit,
    #[cfg(target_os = "linux")]
    Stop,
    #[cfg(target_os = "linux")]
    Seek(i64, i64),
    #[cfg(target_os = "linux")]
    Volume(f32),
    MediaButton(MediaButton),
    GlobalHotKey(GlobalHotKey),
    Suspend,
    Resume,
    ThemeChanged(bool),
    HotKeysUpdated {
        failed: Vec<GlobalHotKey>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformPlaybackState {
    Stopped,
    Playing,
    Paused,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg(windows)]
pub(crate) enum PlatformCommand {
    NowPlaying {
        title: String,
        artist: String,
        state: PlatformPlaybackState,
        cover: Option<std::path::PathBuf>,
    },
    Progress {
        position_secs: f64,
        duration_secs: f64,
    },
    UpdateHotKeys {
        config: super::types::HotKeyConfig,
    },
    Shutdown,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_from_json_falls_back_to_default() {
        assert_eq!(HotKeyConfig::from_json(""), HotKeyConfig::default());
        assert_eq!(HotKeyConfig::from_json("not json"), HotKeyConfig::default());
        let duplicate = r#"{"play_pause":80,"previous":80,"next":39,"toggle_window":72}"#;
        assert_eq!(HotKeyConfig::from_json(duplicate), HotKeyConfig::default());
        let valid = r#"{"play_pause":75,"previous":37,"next":39,"toggle_window":72}"#;
        let parsed = HotKeyConfig::from_json(valid);
        assert_eq!(parsed.vk_for(GlobalHotKey::PlayPause), b'K' as u32);
        assert_eq!(HotKeyConfig::from_json(&parsed.to_json()), parsed);
    }

    #[test]
    fn parse_key_token_supports_letters_digits_and_arrows() {
        assert_eq!(parse_key_token("k"), Some(b'K' as u32));
        assert_eq!(parse_key_token(" 7 "), Some(b'7' as u32));
        assert_eq!(parse_key_token("←"), Some(0x25));
        assert_eq!(parse_key_token("DOWN"), Some(0x28));
        assert_eq!(parse_key_token(""), None);
        assert_eq!(parse_key_token("ab"), None);
        assert_eq!(parse_key_token("!"), None);
    }

    #[test]
    fn labels_and_conflicts_match_config() {
        let mut config = HotKeyConfig::default();
        assert_eq!(config.label_for(GlobalHotKey::PlayPause), "Ctrl+Alt+P");
        assert_eq!(config.label_for(GlobalHotKey::Next), "Ctrl+Alt+→");
        assert!(config.conflicts_with(GlobalHotKey::Next, b'P' as u32));
        assert!(!config.conflicts_with(GlobalHotKey::PlayPause, b'P' as u32));
        config.set_vk(GlobalHotKey::PlayPause, b'K' as u32);
        assert!(config.is_valid());
        assert_eq!(config.label_for(GlobalHotKey::PlayPause), "Ctrl+Alt+K");
        assert_eq!(action_from_index(4), Some(GlobalHotKey::ToggleWindow));
        assert_eq!(action_from_index(0), None);
    }
}
