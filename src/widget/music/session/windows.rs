//! Bảng media của Windows.

use super::{Clock, Command, Current, LIMIT, MAX_COVER, Playing, Track};
use std::time::{Duration, Instant, SystemTime};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Storage::Streams::DataReader;
use windows::core::Error;

/// Đợi một thao tác bất đồng bộ của WinRT, quá hạn thì hủy.
macro_rules! wait {
    ($operation:expr, $limit:expr) => {{
        let operation = $operation?;
        let start = std::time::Instant::now();
        loop {
            // 0 là đang chạy; xong hay lỗi thì `GetResults` nói rõ.
            if operation.Status()?.0 != 0 {
                break operation.GetResults();
            }
            if start.elapsed() > $limit {
                let _ = operation.Cancel();
                // ERROR_TIMEOUT
                break Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                    0x8007_05B4_u32 as i32,
                )));
            }
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
    }};
}
pub(in crate::widget::music) use wait;

pub fn open() -> Result<Manager, Error> {
    wait!(Manager::RequestAsync(), LIMIT)
}

fn is_playing(session: &Session) -> bool {
    session
        .GetPlaybackInfo()
        .and_then(|i| i.PlaybackStatus())
        .is_ok_and(|s| s == PlaybackStatus::Playing)
}

/// Phiên hệ thống đang chọn, trừ khi nó im còn phiên khác đang phát.
fn pick(manager: &Manager) -> Option<Session> {
    let current = manager.GetCurrentSession().ok();
    if current.as_ref().is_some_and(is_playing) {
        return current;
    }
    let all = manager.GetSessions().ok()?;
    let count = all.Size().unwrap_or(0);
    (0..count).filter_map(|i| all.GetAt(i).ok()).find(is_playing).or(current)
}

/// Những gì cần nhớ giữa các lượt đọc.
#[derive(Default)]
pub struct Memory {
    session: Option<Session>,
    current: Current,
    clock: Clock,
}

impl Memory {
    pub fn run(&mut self, command: Command) -> Result<(), Error> {
        let Some(session) = &self.session else { return Ok(()) };
        let done = match command {
            Command::Play => wait!(session.TryPlayAsync(), LIMIT),
            Command::Pause => wait!(session.TryPauseAsync(), LIMIT),
            Command::Next => wait!(session.TrySkipNextAsync(), LIMIT),
            Command::Back => wait!(session.TrySkipPreviousAsync(), LIMIT),
            Command::Seek(to) => {
                let start = seconds(session.GetTimelineProperties()?.StartTime()?);
                let ticks = ((start + to) * 1e7) as i64;
                let done = wait!(session.TryChangePlaybackPositionAsync(ticks), LIMIT);
                if matches!(done, Ok(true)) {
                    self.clock.sought = Some((to, Instant::now()));
                }
                done
            }
        }?;
        if !done {
            eprintln!("trình phát từ chối {command:?}");
        }
        Ok(())
    }

    pub fn read(&mut self, manager: &Manager) -> Result<Option<Playing>, Error> {
        self.session = pick(manager);
        let Some(session) = self.session.clone() else {
            *self = Self::default();
            return Ok(None);
        };
        let properties = wait!(session.TryGetMediaPropertiesAsync(), LIMIT)?;
        let text = |s: Result<windows::core::HSTRING, Error>| {
            s.map(|s| s.to_string_lossy().trim().to_owned()).unwrap_or_default()
        };
        let mut artist = text(properties.Artist());
        if artist.is_empty() {
            artist = text(properties.AlbumArtist());
        }
        let track =
            Track { title: text(properties.Title()), artist, album: text(properties.AlbumTitle()) };
        if track.title.is_empty() && track.artist.is_empty() {
            return Ok(None);
        }
        self.current.set(&track);
        if self.current.wants_cover()
            && let Ok(bytes) = cover_bytes(&properties)
        {
            self.current.set_cover(bytes);
        }

        let info = session.GetPlaybackInfo()?;
        let playing = info.PlaybackStatus()? == PlaybackStatus::Playing;
        let rate = info.PlaybackRate().and_then(|r| r.Value()).unwrap_or(1.);
        let rate = if rate > 0. { rate } else { 1. };
        let controls = info.Controls()?;
        let timeline = session.GetTimelineProperties()?;
        let start = timeline.StartTime().map_or(0., seconds);
        let length = timeline.EndTime().map_or(0., seconds) - start;
        let length = (length > 0.5).then_some(length);
        let mark = (
            timeline.Position().map_or(0., seconds) - start,
            timeline.LastUpdatedTime().ok().and_then(|t| SystemTime::try_from(t).ok()),
        );
        let read = Instant::now();
        let at = self.clock.position(mark, playing, rate, read, SystemTime::now());
        let on = |flag: Result<bool, Error>| flag.unwrap_or(false);
        Ok(Some(Playing {
            track,
            cover: self.current.cover.clone(),
            playing,
            can_toggle: on(controls.IsPlayPauseToggleEnabled())
                || on(if playing { controls.IsPauseEnabled() } else { controls.IsPlayEnabled() }),
            can_next: on(controls.IsNextEnabled()),
            can_back: on(controls.IsPreviousEnabled()),
            can_seek: length.is_some() && on(controls.IsPlaybackPositionEnabled()),
            length,
            rate,
            at: at.clamp(0., length.unwrap_or(f64::MAX)),
            read,
        }))
    }
}

fn cover_bytes(properties: &Properties) -> Result<Vec<u8>, Error> {
    let stream = wait!(properties.Thumbnail()?.OpenReadAsync(), LIMIT)?;
    let size = stream.Size()?;
    if size > MAX_COVER {
        return Ok(Vec::new());
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    let got = wait!(reader.LoadAsync(size as u32), LIMIT)?;
    let mut bytes = vec![0; got as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

fn seconds(span: impl TryInto<Duration>) -> f64 {
    span.try_into().map_or(0., |d| d.as_secs_f64())
}
