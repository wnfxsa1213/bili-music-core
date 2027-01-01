use super::{
    Emit, Error, GlobalHotKey, MediaButton, PlatformEvent, PlatformPlaybackState, Player, watch,
};
use futures_lite::StreamExt;
use ksni::{Icon, MenuItem, TrayMethods, menu::StandardItem};

struct Tray {
    emit: Emit,
    playing: bool,
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        env!("CARGO_PKG_NAME").into()
    }
    fn title(&self) -> String {
        self.id()
    }
    fn icon_pixmap(&self) -> Vec<Icon> {
        let mut data = include_bytes!("../../../assets/icon-32.rgba").to_vec();
        for rgba in data.as_chunks_mut::<4>().0 {
            rgba.rotate_right(1);
        }
        vec![Icon {
            width: 32,
            height: 32,
            data,
        }]
    }
    fn activate(&mut self, _: i32, _: i32) {
        (self.emit)(PlatformEvent::Raise);
    }
    fn secondary_activate(&mut self, _: i32, _: i32) {
        (self.emit)(PlatformEvent::GlobalHotKey(GlobalHotKey::PlayPause));
    }
    fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
        (self.emit)(PlatformEvent::TrayAvailable(false));
        true
    }
    fn watcher_online(&self) {
        (self.emit)(PlatformEvent::TrayAvailable(true));
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let item = |label: &str, event: PlatformEvent| {
            StandardItem {
                label: label.into(),
                activate: Box::new(move |this: &mut Self| (this.emit)(event.clone())),
                ..Default::default()
            }
            .into()
        };
        vec![
            item("显示主窗口", PlatformEvent::Raise),
            MenuItem::Separator,
            item("上一首", PlatformEvent::MediaButton(MediaButton::Previous)),
            item(
                if self.playing { "暂停" } else { "播放" },
                PlatformEvent::GlobalHotKey(GlobalHotKey::PlayPause),
            ),
            item("下一首", PlatformEvent::MediaButton(MediaButton::Next)),
            MenuItem::Separator,
            item("退出", PlatformEvent::Quit),
        ]
    }
}

pub(super) async fn run(mut rx: watch::Receiver<Player>, emit: Emit) -> Result<(), Error> {
    // 在桌面启动过程中，面板可能比播放器更晚上线。
    let conn = zbus::Connection::session().await?;
    let dbus = zbus::fdo::DBusProxy::new(&conn).await?;
    let name = "org.kde.StatusNotifierWatcher";
    let mut changes = dbus
        .receive_name_owner_changed_with_args(&[(0, name)])
        .await?;
    let mut playing = false;
    let handle = loop {
        match (Tray {
            emit: emit.clone(),
            playing,
        })
        .spawn()
        .await
        {
            Ok(handle) => break handle,
            Err(err) => {
                eprintln!("[bili-music] 等待系统托盘: {err}");
                if changes.next().await.is_none() {
                    return Err(err.into());
                }
            }
        }
    };
    emit(PlatformEvent::TrayAvailable(true));
    loop {
        let now = rx.borrow_and_update().status == PlatformPlaybackState::Playing;
        if now != playing {
            playing = now;
            if handle.update(|tray| tray.playing = now).await.is_none() {
                break;
            }
        }
        if rx.changed().await.is_err() {
            break;
        }
    }
    Ok(())
}
