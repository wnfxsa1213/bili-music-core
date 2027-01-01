use crate::platform::{GlobalHotKey, HotKeyConfig};
use crate::ui::model::{WorkerCommand, WorkerEvent};
use crate::ui::test_support::Harness;

#[test]
fn close_action_toggle_updates_state_and_persists() {
    let mut harness = Harness::in_memory();
    assert!(harness.state.close_to_tray);
    let commands = harness.state.set_close_to_tray_command(false);
    assert!(!harness.state.close_to_tray);
    assert!(matches!(
        commands.as_slice(),
        [WorkerCommand::SavePreferences {
            close_to_tray: Some(false),
            ..
        }]
    ));
    harness.drive(commands);
    assert!(!harness.service.preferences().load().unwrap().close_to_tray);
    let commands = harness.state.set_close_to_tray_command(true);
    harness.drive(commands);
    assert!(harness.service.preferences().load().unwrap().close_to_tray);
}

#[test]
fn hotkey_capture_validates_conflicts_and_persists() {
    let mut harness = Harness::in_memory();
    harness.state.open_settings();
    assert!(harness.state.settings_open);
    harness.state.begin_hotkey_capture(1);
    assert_eq!(harness.state.hotkey_capture_title(), "设置「播放 / 暂停」快捷键");
    assert!(harness.state.confirm_hotkey_capture("k").is_some());
    assert_eq!(harness.state.hotkey_capturing, 0);
    assert_eq!(
        harness.state.hotkeys.label_for(GlobalHotKey::PlayPause),
        "Ctrl+Alt+K"
    );

    // 与其他动作重复被拒绝，保持捕获状态并显示错误。
    harness.state.begin_hotkey_capture(2);
    assert!(harness.state.confirm_hotkey_capture("k").is_none());
    assert_eq!(harness.state.hotkey_capturing, 2);
    assert!(harness.state.settings_error.contains("占用"));
    // 非法输入被拒绝。
    assert!(harness.state.confirm_hotkey_capture("abc").is_none());
    assert!(harness.state.confirm_hotkey_capture("!").is_none());
    // 方向键标记可用。
    let config = harness.state.confirm_hotkey_capture("↑").unwrap();
    assert_eq!(config.vk_for(GlobalHotKey::Previous), 0x26);

    let commands = vec![WorkerCommand::SavePreferences {
        volume: None,
        play_mode: None,
        close_to_tray: None,
        hotkeys_json: Some(config.to_json()),
        update_mode: None,
    }];
    harness.drive(commands);
    let stored = harness.service.preferences().load().unwrap().hotkeys_json;
    assert_eq!(HotKeyConfig::from_json(&stored), config);

    let reset = harness.state.reset_hotkeys();
    assert_eq!(reset, HotKeyConfig::default());
    assert_eq!(
        harness.state.hotkeys.label_for(GlobalHotKey::Previous),
        "Ctrl+Alt+←"
    );
}

#[test]
fn platform_hotkey_failures_surface_in_settings_error() {
    let mut harness = Harness::in_memory();
    harness.state.open_settings();
    harness
        .state
        .handle_event(WorkerEvent::PreferencesSaved { result: Ok(()) });
    harness
        .state
        .handle_platform_event(crate::platform::PlatformEvent::HotKeysUpdated {
            failed: vec![GlobalHotKey::Next],
        });
    assert!(harness.state.settings_error.contains("下一首"));
    harness
        .state
        .handle_platform_event(crate::platform::PlatformEvent::HotKeysUpdated { failed: vec![] });
    assert!(harness.state.settings_error.is_empty());
}

#[test]
fn open_and_close_settings_resets_capture_state() {
    let mut harness = Harness::in_memory();
    harness.state.open_settings();
    harness.state.begin_hotkey_capture(3);
    harness.state.close_settings();
    assert!(!harness.state.settings_open);
    assert_eq!(harness.state.hotkey_capturing, 0);
    assert!(harness.state.settings_error.is_empty());
}

#[test]
fn background_hotkey_errors_survive_opening_settings() {
    let mut harness = Harness::in_memory();
    harness.state.handle_hotkeys_updated(vec![GlobalHotKey::Previous]);
    harness.state.open_settings();
    assert!(harness.state.settings_error.contains("上一首"));
    harness.state.handle_hotkeys_updated(vec![]);
    harness.state.close_settings();
    harness.state.open_settings();
    assert!(harness.state.settings_error.is_empty());
}
