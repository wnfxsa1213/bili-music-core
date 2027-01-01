//! MPRIS 仅公开曲目信息和本地封面，不传递播放地址。
use super::{
    Emit, Error, GlobalHotKey, MediaButton, PlatformEvent, PlatformPlaybackState, Player, watch,
};
use std::collections::HashMap;
use zbus::{
    interface,
    object_server::SignalEmitter,
    zvariant::{ObjectPath, Value},
};

const PATH: &str = "/org/mpris/MediaPlayer2";
struct Root(Emit);

#[interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {
        (self.0)(PlatformEvent::Raise);
    }
    fn quit(&self) {
        (self.0)(PlatformEvent::Quit);
    }
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn identity(&self) -> &str {
        env!("CARGO_PKG_NAME")
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec![]
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        vec![]
    }
}

struct Controls {
    emit: Emit,
    rx: watch::Receiver<Player>,
}

fn track_path(id: i64) -> ObjectPath<'static> {
    ObjectPath::try_from(format!("/org/mpris/MediaPlayer2/track/{:x}", id as u64)).unwrap()
}

impl Controls {
    fn jump(&self, position: i64, duration: i64) {
        if duration > 0 {
            (self.emit)(PlatformEvent::Seek(position.clamp(0, duration), duration));
        }
    }
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Controls {
    fn play(&self) {
        (self.emit)(PlatformEvent::MediaButton(MediaButton::Play));
    }
    fn pause(&self) {
        (self.emit)(PlatformEvent::MediaButton(MediaButton::Pause));
    }
    fn play_pause(&self) {
        (self.emit)(PlatformEvent::GlobalHotKey(GlobalHotKey::PlayPause));
    }
    fn next(&self) {
        (self.emit)(PlatformEvent::MediaButton(MediaButton::Next));
    }
    fn previous(&self) {
        (self.emit)(PlatformEvent::MediaButton(MediaButton::Previous));
    }
    fn stop(&self) {
        (self.emit)(PlatformEvent::Stop);
    }
    fn seek(&self, offset: i64) {
        let p = self.rx.borrow();
        let pos = p.position.saturating_add(offset);
        if pos > p.track.length && p.track.length > 0 {
            self.next();
        } else {
            self.jump(pos, p.track.length);
        }
    }
    fn set_position(&self, track_id: ObjectPath<'_>, position: i64) {
        let p = self.rx.borrow();
        if p.track.id.map(track_path).as_ref() == Some(&track_id)
            && (0..=p.track.length).contains(&position)
        {
            self.jump(position, p.track.length);
        }
    }
    fn open_uri(&self, _uri: &str) -> zbus::fdo::Result<()> {
        Err(zbus::fdo::Error::NotSupported("不支持打开外部地址".into()))
    }
    #[zbus(property)]
    fn playback_status(&self) -> &str {
        match self.rx.borrow().status {
            PlatformPlaybackState::Playing => "Playing",
            PlatformPlaybackState::Paused => "Paused",
            PlatformPlaybackState::Stopped => "Stopped",
        }
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, Value<'static>> {
        let p = self.rx.borrow();
        let t = &p.track;
        let mut m = HashMap::new();
        if let Some(id) = t.id {
            m.insert("mpris:trackid".into(), Value::from(track_path(id)));
            m.insert("xesam:title".into(), Value::from(t.title.clone()));
            m.insert("xesam:artist".into(), Value::from(vec![t.artist.clone()]));
            if t.length > 0 {
                m.insert("mpris:length".into(), Value::from(t.length));
            }
            if let Some(url) = &t.art {
                m.insert("mpris:artUrl".into(), Value::from(url.to_string()));
            }
        }
        m
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        self.rx.borrow().position
    }
    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.rx.borrow().volume
    }
    #[zbus(property)]
    fn set_volume(&mut self, value: f64) {
        if value.is_finite() {
            (self.emit)(PlatformEvent::Volume(value.clamp(0., 1.) as f32));
        }
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.
    }
    #[zbus(property)]
    fn set_rate(&mut self, value: f64) -> zbus::fdo::Result<()> {
        if value == 1. {
            Ok(())
        } else {
            Err(zbus::fdo::Error::NotSupported("仅支持原速".into()))
        }
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.rx.borrow().track.length > 0
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
    #[zbus(signal)]
    async fn seeked(emitter: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;
}

pub(super) async fn run(mut rx: watch::Receiver<Player>, emit: Emit) -> Result<(), Error> {
    let conn = zbus::connection::Builder::session()?
        .serve_at(PATH, Root(emit.clone()))?
        .serve_at(
            PATH,
            Controls {
                emit,
                rx: rx.clone(),
            },
        )?
        .name("org.mpris.MediaPlayer2.bili_music_core")?
        .build()
        .await?;
    let iface = conn.object_server().interface::<_, Controls>(PATH).await?;
    let out = iface.signal_emitter();
    let mut prev = rx.borrow_and_update().clone();
    while rx.changed().await.is_ok() {
        let now = rx.borrow_and_update().clone();
        let player = iface.get().await;
        if prev.status != now.status {
            player.playback_status_changed(out).await?;
        }
        if prev.volume != now.volume {
            player.volume_changed(out).await?;
        }
        if !std::sync::Arc::ptr_eq(&prev.track, &now.track) {
            player.metadata_changed(out).await?;
            if (prev.track.length > 0) != (now.track.length > 0) {
                player.can_seek_changed(out).await?;
            }
        } else if now.position < prev.position || now.position - prev.position > 1_500_000 {
            Controls::seeked(out, now.position).await?;
        }
        prev = now;
    }
    Ok(())
}
