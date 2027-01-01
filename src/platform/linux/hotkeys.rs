use super::{Emit, Error, GlobalHotKey, HotKeyConfig, MediaButton, PlatformEvent, watch};
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use futures_lite::StreamExt;
use std::os::fd::AsFd;
use tokio::io::unix::AsyncFd;
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xproto::{ConnectionExt, GrabMode, ModMask},
    },
};

const ACTIONS: [(GlobalHotKey, &str); 4] = [
    (GlobalHotKey::PlayPause, "play-pause"),
    (GlobalHotKey::Previous, "previous"),
    (GlobalHotKey::Next, "next"),
    (GlobalHotKey::ToggleWindow, "toggle-window"),
];

pub(super) async fn run(mut rx: watch::Receiver<HotKeyConfig>, emit: Emit) {
    let wayland = std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland")
        || std::env::var_os("WAYLAND_DISPLAY").is_some();
    loop {
        let config = *rx.borrow_and_update();
        let result = if wayland {
            portal(config, &mut rx, &emit).await
        } else {
            x11(config, &mut rx, &emit).await
        };
        if let Err(err) = result {
            eprintln!("[bili-music] 全局快捷键不可用: {err}");
            emit(PlatformEvent::HotKeysUpdated {
                failed: HotKeyConfig::actions().to_vec(),
            });
            if rx.changed().await.is_err() {
                return;
            }
        }
        if rx.has_changed().is_err() {
            return;
        }
    }
}

fn key(vk: u32) -> (u32, String) {
    match vk {
        0x25 => (0xff51, "Left".into()),
        0x26 => (0xff52, "Up".into()),
        0x27 => (0xff53, "Right".into()),
        0x28 => (0xff54, "Down".into()),
        _ => {
            let ch = char::from_u32(vk).unwrap_or_default().to_ascii_lowercase();
            (ch as u32, ch.to_string())
        }
    }
}

async fn portal(
    config: HotKeyConfig,
    rx: &mut watch::Receiver<HotKeyConfig>,
    emit: &Emit,
) -> Result<(), Error> {
    let proxy = GlobalShortcuts::new().await?;
    let session = proxy.create_session(Default::default()).await?;
    let handle: String = serde_json::from_value(serde_json::to_value(&session)?)?;
    let mut closed = session.receive_closed().await?;
    let mut activations = proxy.receive_activated().await?;
    let shortcuts = ACTIONS.map(|(action, id)| {
        let trigger = format!("CTRL+ALT+{}", key(config.vk_for(action)).1);
        NewShortcut::new(id, crate::platform::action_label(action))
            .preferred_trigger(trigger.as_str())
    });
    let result = tokio::select! {
        result = proxy.bind_shortcuts(&session, &shortcuts, None, Default::default()) => result?.response()?,
        _ = rx.changed() => { session.close().await?; return Ok(()); }
    };
    let failed = ACTIONS
        .into_iter()
        .filter(|(_, id)| {
            !result
                .shortcuts()
                .iter()
                .any(|s| s.id() == *id && !s.trigger_description().is_empty())
        })
        .map(|(action, _)| action)
        .collect();
    emit(PlatformEvent::HotKeysUpdated { failed });
    loop {
        tokio::select! {
            _ = rx.changed() => { session.close().await?; return Ok(()); }
            _ = closed.next() => return Err("快捷键会话已关闭".into()),
            event = activations.next() => {
                let event = event.ok_or("桌面快捷键连接已关闭")?;
                if event.session_handle().as_str() != handle { continue; }
                if let Some((action, _)) = ACTIONS.iter().find(|(_, id)| *id == event.shortcut_id()) {
                    emit(PlatformEvent::GlobalHotKey(*action));
                }
            }
        }
    }
}

async fn x11(
    config: HotKeyConfig,
    rx: &mut watch::Receiver<HotKeyConfig>,
    emit: &Emit,
) -> Result<(), Error> {
    // 每次改键释放整个连接，避免遗留旧的被动抓取。
    let (conn, screen) = x11rb::connect(None)?;
    let setup = conn.setup();
    let root = setup.roots[screen].root;
    let first = setup.min_keycode;
    let map = conn
        .get_keyboard_mapping(first, setup.max_keycode - first + 1)?
        .reply()?;
    let lookup = |sym| {
        map.keysyms
            .chunks_exact(map.keysyms_per_keycode as usize)
            .position(|syms| syms[0] == sym || syms.get(1) == Some(&sym))
            .map(|index| first + index as u8)
    };
    let mut bound = Vec::new();
    let mut failed = Vec::new();
    let base = ModMask::CONTROL | ModMask::M1;
    let masks = [
        base,
        base | ModMask::LOCK,
        base | ModMask::M2,
        base | ModMask::M2 | ModMask::LOCK,
    ];
    for action in HotKeyConfig::actions() {
        let Some(code) = lookup(key(config.vk_for(action)).0) else {
            failed.push(action);
            continue;
        };
        let mut grabbed = Vec::new();
        for mask in masks {
            if conn
                .grab_key(false, root, mask, code, GrabMode::ASYNC, GrabMode::ASYNC)?
                .check()
                .is_err()
            {
                break;
            }
            grabbed.push(mask);
        }
        if grabbed.len() == masks.len() {
            bound.push((code, PlatformEvent::GlobalHotKey(action)));
        } else {
            for mask in grabbed {
                conn.ungrab_key(code, root, mask)?.check()?;
            }
            failed.push(action);
        }
    }
    // 简单窗口管理器可能没有 MPRIS 媒体键转发器。仅注册桌面未占用的 XF86 键。
    for (sym, event) in [
        (
            0x1008ff14,
            PlatformEvent::GlobalHotKey(GlobalHotKey::PlayPause),
        ),
        (0x1008ff15, PlatformEvent::Stop),
        (
            0x1008ff16,
            PlatformEvent::MediaButton(MediaButton::Previous),
        ),
        (0x1008ff17, PlatformEvent::MediaButton(MediaButton::Next)),
        (0x1008ff31, PlatformEvent::MediaButton(MediaButton::Pause)),
    ] {
        // 只取主键值，避免把带有第二层多媒体功能的普通按键注册为媒体键。
        let Some(code) = map
            .keysyms
            .chunks_exact(map.keysyms_per_keycode as usize)
            .position(|syms| syms[0] == sym)
            .map(|i| first + i as u8)
        else {
            continue;
        };
        let mut active = false;
        for mask in [
            ModMask::default(),
            ModMask::LOCK,
            ModMask::M2,
            ModMask::LOCK | ModMask::M2,
        ] {
            if conn
                .grab_key(false, root, mask, code, GrabMode::ASYNC, GrabMode::ASYNC)?
                .check()
                .is_ok()
            {
                active = true;
            }
        }
        if active {
            bound.push((code, event));
        }
    }
    emit(PlatformEvent::HotKeysUpdated { failed });
    // SAFETY: AsyncFd 独占一份 OwnedFd，整个监听期间描述符有效且保持不变。
    let fd = unsafe {
        AsyncFd::register_with_interest(
            conn.stream().as_fd().try_clone_to_owned()?,
            tokio::io::Interest::READABLE,
        )?
    };
    loop {
        while let Some(event) = conn.poll_for_event()? {
            match event {
                Event::KeyPress(e) => {
                    if let Some((_, action)) = bound.iter().find(|(code, _)| *code == e.detail) {
                        emit(action.clone());
                    }
                }
                Event::MappingNotify(_) => return Ok(()),
                _ => {}
            }
        }
        tokio::select! {
            _ = rx.changed() => return Ok(()),
            ready = fd.readable() => ready?.clear_ready(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arrow_codes_are_not_ascii_punctuation() {
        assert_eq!(key(0x25), (0xff51, "Left".into()));
        assert_eq!(key(0x28), (0xff54, "Down".into()));
        assert_eq!(key(0x50), (112, "p".into()));
        assert_eq!(key(0x39), (57, "9".into()));
    }
}
