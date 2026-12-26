//! Trình phát trên Linux, qua MPRIS trên D-Bus.

use super::super::web::Client;
use super::{Clock, Command, Current, LIMIT, MAX_COVER, Playing, Track};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Instant, SystemTime};
use zbus::blocking::{Connection, connection::Builder, fdo::DBusProxy};
use zbus::zvariant::{Array, ObjectPath, OwnedValue, Value};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
/// Chỉ chuyển tiếp trình phát khác, nên sẽ bị đếm hai lần.
const PROXY: &str = "org.mpris.MediaPlayer2.playerctld";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

type Fields = HashMap<String, OwnedValue>;

pub fn open() -> zbus::Result<Connection> {
    // App treo thì lời gọi phải tự hết hạn.
    Builder::session()?.method_timeout(LIMIT).build()
}

/// Những gì cần nhớ giữa các lượt đọc.
#[derive(Default)]
pub struct Memory {
    /// Kết nối, tên trình phát và mã bài, để gửi lệnh.
    player: Option<(Connection, String, Option<String>)>,
    current: Current,
    clock: Clock,
    /// Ảnh đã tải qua mạng, để không tải lại.
    fetched: String,
}

impl Memory {
    pub fn run(&mut self, command: Command) -> zbus::Result<()> {
        let Some((bus, name, track)) = &self.player else { return Ok(()) };
        let call = |method: &str| {
            bus.call_method(Some(name.as_str()), PATH, Some(PLAYER), method, &()).map(drop)
        };
        match command {
            Command::Play => call("Play"),
            Command::Pause => call("Pause"),
            Command::Next => call("Next"),
            Command::Back => call("Previous"),
            Command::Seek(to) => {
                let Some(track) = track.as_deref().and_then(|t| ObjectPath::try_from(t).ok())
                else {
                    return Ok(());
                };
                let body = (track, (to * 1e6) as i64);
                bus.call_method(Some(name.as_str()), PATH, Some(PLAYER), "SetPosition", &body)?;
                self.clock.sought = Some((to, Instant::now()));
                Ok(())
            }
        }
    }

    pub fn read(&mut self, bus: &Connection) -> zbus::Result<Option<Playing>> {
        let last = self.player.as_ref().map(|(_, name, _)| name.as_str());
        let Some((name, fields)) = pick(bus, last)? else {
            *self = Self::default();
            return Ok(None);
        };
        let info = Info::new(&fields);
        self.player = Some((bus.clone(), name, info.id.clone()));
        if info.track.title.is_empty() && info.track.artist.is_empty() {
            return Ok(None);
        }
        if self.current.set(&info.track) {
            self.fetched.clear();
        }
        if self.current.wants_cover()
            && let Some(bytes) = self.cover_bytes(&info.art)
        {
            self.current.set_cover(bytes);
        }
        let read = Instant::now();
        // Vị trí trong MPRIS là lúc hỏi. App chỉ báo một số cố định thì `Clock` tự đếm tiếp.
        let mark = (info.at, None);
        let at = self.clock.position(mark, info.playing, info.rate, read, SystemTime::now());
        Ok(Some(Playing {
            track: info.track,
            cover: self.current.cover.clone(),
            playing: info.playing,
            can_toggle: info.can_toggle,
            can_next: info.can_next,
            can_back: info.can_back,
            can_seek: info.can_seek,
            length: info.length,
            rate: info.rate,
            at: at.clamp(0., info.length.unwrap_or(f64::MAX)),
            read,
        }))
    }

    fn cover_bytes(&mut self, url: &str) -> Option<Vec<u8>> {
        if let Some(path) = local(url) {
            let about = std::fs::metadata(&path).ok()?;
            return (about.is_file() && about.len() <= MAX_COVER)
                .then(|| std::fs::read(path).ok())
                .flatten();
        }
        if !url.starts_with("https://") || url == self.fetched {
            return None;
        }
        url.clone_into(&mut self.fetched);
        Client::new(LIMIT)
            .and_then(|client| client.bytes(url, MAX_COVER))
            .inspect_err(|e| eprintln!("không tải được ảnh bìa: {e}"))
            .ok()
    }
}

/// Trình phát đang phát, ưu tiên cái vừa theo dõi. Không có thì giữ nguyên cái đó.
fn pick(bus: &Connection, last: Option<&str>) -> zbus::Result<Option<(String, Fields)>> {
    let mut names: Vec<_> = DBusProxy::new(bus)?
        .list_names()?
        .into_iter()
        .map(|n| n.to_string())
        .filter(|n| n.starts_with(PREFIX) && n != PROXY)
        .collect();
    names.sort_by_key(|n| (Some(n.as_str()) != last, n.clone()));
    let mut quiet = None;
    for name in names {
        // Một app không trả lời thì bỏ qua, vẫn xem các app khác.
        let Ok(fields) = fields(bus, &name) else { continue };
        if text(&fields, "PlaybackStatus") == "Playing" {
            return Ok(Some((name, fields)));
        }
        if quiet.is_none() {
            quiet = Some((name, fields));
        }
    }
    Ok(quiet)
}

fn fields(bus: &Connection, name: &str) -> zbus::Result<Fields> {
    let properties = Some("org.freedesktop.DBus.Properties");
    bus.call_method(Some(name), PATH, properties, "GetAll", &PLAYER)?.body().deserialize()
}

struct Info {
    track: Track,
    id: Option<String>,
    art: String,
    playing: bool,
    can_toggle: bool,
    can_next: bool,
    can_back: bool,
    can_seek: bool,
    length: Option<f64>,
    rate: f64,
    at: f64,
}

impl Info {
    fn new(fields: &Fields) -> Self {
        let about: Fields = fields
            .get("Metadata")
            .and_then(|v| v.try_clone().ok())
            .and_then(|v| v.try_into().ok())
            .unwrap_or_default();
        let mut artist = text(&about, "xesam:artist");
        if artist.is_empty() {
            artist = text(&about, "xesam:albumArtist");
        }
        let track = Track {
            title: text(&about, "xesam:title"),
            artist,
            album: text(&about, "xesam:album"),
        };
        let id = Some(text(&about, "mpris:trackid"))
            .filter(|id| ObjectPath::try_from(id.as_str()).is_ok());
        let on = |key| matches!(fields.get(key).map(|v| &**v), Some(Value::Bool(true)));
        let control = on("CanControl");
        let playing = text(fields, "PlaybackStatus") == "Playing";
        let length = number(&about, "mpris:length").map(|us| us / 1e6).filter(|s| *s > 0.5);
        Self {
            track,
            playing,
            can_toggle: control && on(if playing { "CanPause" } else { "CanPlay" }),
            can_next: control && on("CanGoNext"),
            can_back: control && on("CanGoPrevious"),
            can_seek: control && on("CanSeek") && length.is_some() && id.is_some(),
            id,
            art: text(&about, "mpris:artUrl"),
            length,
            rate: number(fields, "Rate").filter(|r| *r > 0.).unwrap_or(1.),
            at: number(fields, "Position").unwrap_or(0.) / 1e6,
        }
    }
}

/// Chữ, đường dẫn hoặc danh sách chữ; kiểu khác thì để trống.
fn text(fields: &Fields, key: &str) -> String {
    fn read(value: &Value<'_>) -> String {
        match value {
            Value::Str(s) => s.trim().to_owned(),
            Value::ObjectPath(p) => p.to_string(),
            Value::Value(inner) => read(inner),
            Value::Array(list) => join(list),
            _ => String::new(),
        }
    }
    fn join(list: &Array<'_>) -> String {
        let parts: Vec<_> = list.iter().map(read).filter(|s| !s.is_empty()).collect();
        parts.join(", ")
    }
    fields.get(key).map(|v| read(v)).unwrap_or_default()
}

/// Mỗi app gửi một kiểu số.
fn number(fields: &Fields, key: &str) -> Option<f64> {
    match &**fields.get(key)? {
        Value::I64(n) => Some(*n as f64),
        Value::U64(n) => Some(*n as f64),
        Value::I32(n) => Some((*n).into()),
        Value::U32(n) => Some((*n).into()),
        Value::F64(n) => Some(*n),
        _ => None,
    }
}

/// Đường dẫn của URL `file://`.
fn local(url: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let path = url.strip_prefix("file://")?;
    let path = &path[path.find('/')?..];
    let hex = |b: Option<&u8>| (*b? as char).to_digit(16);
    let bytes = path.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < bytes.len() {
        let pair = (hex(bytes.get(i + 1)), hex(bytes.get(i + 2)));
        if let (b'%', (Some(a), Some(b))) = (bytes[i], pair) {
            out.push((a * 16 + b) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(std::ffi::OsString::from_vec(out).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(list: Vec<(&str, Value<'_>)>) -> Fields {
        list.into_iter().map(|(k, v)| (k.to_owned(), v.try_to_owned().unwrap())).collect()
    }

    #[test]
    fn reads_what_players_send() {
        let about = map(vec![
            ("xesam:title", " Bài ".into()),
            ("xesam:artist", vec!["Một", "Hai"].into()),
            ("mpris:length", 200_000_000_u64.into()),
            ("mpris:trackid", ObjectPath::try_from("/bai/1").unwrap().into()),
        ]);
        let mut fields = map(vec![
            ("PlaybackStatus", "Playing".into()),
            ("CanControl", true.into()),
            ("CanPause", true.into()),
            ("CanSeek", true.into()),
            ("Position", 5_000_000_i64.into()),
            ("Rate", 0_f64.into()),
        ]);
        fields.insert("Metadata".into(), Value::from(about).try_into().unwrap());
        let info = Info::new(&fields);
        assert_eq!((info.track.title.as_str(), info.track.artist.as_str()), ("Bài", "Một, Hai"));
        assert_eq!((info.length, info.at, info.rate), (Some(200.), 5., 1.));
        assert!(info.playing && info.can_toggle && info.can_seek && !info.can_next);
        assert_eq!(info.id.as_deref(), Some("/bai/1"));

        let empty = Info::new(&Fields::new());
        assert!(empty.track == Track::default() && !empty.can_toggle && !empty.can_seek);
    }

    #[test]
    fn cover_paths_are_decoded() {
        assert_eq!(local("file:///tmp/b%C3%ACa%20a.png"), Some("/tmp/bìa a.png".into()));
        assert_eq!(local("file://localhost/a%zz"), Some("/a%zz".into()));
        assert_eq!(local("https://x/a.png"), None);
    }
}
