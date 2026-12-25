//! Lời bài hát từ LRCLIB (<https://lrclib.net>). Chỉ gửi tên bài, ca sĩ, album và thời lượng.
//! Lời giữ trong bộ nhớ, không ghi ra đĩa.

use super::session::{Track, wait};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, Once, PoisonError};
use std::time::{Duration, Instant};
use windows::Foundation::Uri;
use windows::Web::Http::Filters::{
    HttpBaseProtocolFilter, HttpCacheReadBehavior, HttpCacheWriteBehavior,
};
use windows::Web::Http::HttpClient;
use windows::core::{Error, HSTRING};

const HOST: &str = "https://lrclib.net";
const LIMIT: Duration = Duration::from_secs(15);
/// Lướt nhanh qua nhiều bài thì chỉ tra bài dừng lại.
const SETTLE: Duration = Duration::from_secs(1);
const IDLE: Duration = Duration::from_secs(5);
/// Khoảng cách giữa hai yêu cầu, theo hướng dẫn của LRCLIB.
const GAP: Duration = Duration::from_millis(400);
const RETRY: Duration = Duration::from_secs(60);
/// LRCLIB cũng coi hai bản lệch không quá chừng này là một.
const TOLERANCE: f64 = 2.;
const KEPT: usize = 60;

#[derive(Debug, Default, PartialEq)]
pub struct Lyrics {
    /// (giây, câu), theo thứ tự thời gian. Rỗng nếu chỉ có lời không kèm mốc.
    pub synced: Vec<(f64, String)>,
    pub plain: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Lookup {
    Searching,
    Missing,
    Instrumental,
    /// Không hỏi được, sẽ thử lại.
    Offline,
    Found(Arc<Lyrics>),
}

type Key = (Track, Option<u32>);

#[derive(Default)]
struct Slot {
    /// Bài đang cần, lúc bắt đầu cần và lần hỏi gần nhất.
    wanted: Option<(Key, Instant, Instant)>,
    done: HashMap<Key, (Lookup, Instant)>,
    version: u64,
}

static SLOT: LazyLock<Mutex<Slot>> = LazyLock::new(Mutex::default);

fn slot() -> MutexGuard<'static, Slot> {
    SLOT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Lời của `track`, tự tra ở luồng nền nếu chưa có. Kèm số phiên bản, đổi khi có kết quả mới.
pub fn watch(track: &Track, length: Option<f64>) -> (Lookup, u64) {
    static START: Once = Once::new();
    if !cfg!(test) {
        START.call_once(|| {
            std::thread::spawn(work);
        });
    }
    let key = (track.clone(), length.map(|l| l.round() as u32));
    let now = Instant::now();
    let mut slot = slot();
    let since = match &slot.wanted {
        Some((old, since, _)) if *old == key => *since,
        _ => now,
    };
    let found = slot.done.get(&key).map_or(Lookup::Searching, |(found, _)| found.clone());
    slot.wanted = Some((key, since, now));
    (found, slot.version)
}

/// Bài đã ổn định mà chưa có kết quả.
fn next(slot: &Slot) -> Option<Key> {
    let (key, since, asked) = slot.wanted.as_ref()?;
    let due = match slot.done.get(key) {
        Some((Lookup::Offline, at)) => at.elapsed() > RETRY,
        Some(_) => false,
        None => true,
    };
    (due && since.elapsed() > SETTLE && asked.elapsed() < IDLE).then(|| key.clone())
}

fn work() {
    let mut client = None;
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let Some(key) = next(&slot()) else { continue };
        if client.is_none() {
            client = connect().inspect_err(|e| eprintln!("không tạo được kết nối: {e}")).ok();
        }
        let mut pause = Duration::ZERO;
        let found = match &client {
            Some(client) => {
                let mut get = |path: &str| {
                    std::thread::sleep(GAP);
                    fetch(client, path)
                };
                find(&key.0, key.1.map(f64::from), &mut get).unwrap_or_else(|e| {
                    pause = e;
                    Lookup::Offline
                })
            }
            None => Lookup::Offline,
        };
        {
            let mut slot = slot();
            if slot.done.len() >= KEPT {
                slot.done.clear();
            }
            slot.done.insert(key, (found, Instant::now()));
            slot.version += 1;
        }
        // Máy chủ bảo đợi thì bài nào cũng phải đợi.
        std::thread::sleep(pause);
    }
}

// ---------------------------------------------------------------- mạng

fn connect() -> Result<HttpClient, Error> {
    let filter = HttpBaseProtocolFilter::new()?;
    filter.SetAllowUI(false)?;
    filter.CacheControl()?.SetReadBehavior(HttpCacheReadBehavior::NoCache)?;
    filter.CacheControl()?.SetWriteBehavior(HttpCacheWriteBehavior::NoCache)?;
    let client = HttpClient::Create(&filter)?;
    // LRCLIB yêu cầu ứng dụng tự xưng tên.
    let agent = concat!("TomoWidget/", env!("CARGO_PKG_VERSION"));
    client
        .DefaultRequestHeaders()?
        .TryAppendWithoutValidation(&HSTRING::from("User-Agent"), &HSTRING::from(agent))?;
    Ok(client)
}

/// `Ok(None)` nếu không có. Lỗi là thời gian máy chủ bảo phải đợi, 0 nếu không nói.
fn fetch(client: &HttpClient, path: &str) -> Result<Option<Value>, Duration> {
    let ask = || -> Result<_, Error> {
        let uri = Uri::CreateUri(&HSTRING::from(format!("{HOST}{path}")))?;
        let response = wait!(client.GetAsync(&uri), LIMIT)?;
        let code = response.StatusCode()?.0;
        let after = response
            .Headers()?
            .Lookup(&HSTRING::from("Retry-After"))
            .ok()
            .and_then(|s| s.to_string_lossy().trim().parse().ok());
        let body = wait!(response.Content()?.ReadAsStringAsync(), LIMIT)?;
        Ok((code, after, body.to_string_lossy()))
    };
    let (code, after, body) = ask().map_err(|e| {
        eprintln!("không hỏi được LRCLIB: {e}");
        Duration::ZERO
    })?;
    match code {
        200 => serde_json::from_str(&body).map(Some).map_err(|_| Duration::ZERO),
        404 => Ok(None),
        429 => Err(Duration::from_secs(after.unwrap_or(30_u64).min(600))),
        _ => {
            eprintln!("LRCLIB trả về {code}");
            Err(Duration::ZERO)
        }
    }
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}

type Get<'a> = &'a mut dyn FnMut(&str) -> Result<Option<Value>, Duration>;

fn find(track: &Track, length: Option<f64>, get: Get<'_>) -> Result<Lookup, Duration> {
    let names = names(track);
    for (artist, title) in names.iter().take(2).filter(|(artist, _)| !artist.is_empty()) {
        let mut path =
            format!("/api/get?track_name={}&artist_name={}", encode(title), encode(artist));
        if !track.album.is_empty() {
            path += &format!("&album_name={}", encode(&track.album));
        }
        if let Some(length) = length.filter(|l| (1. ..=3600.).contains(l)) {
            path += &format!("&duration={length}");
        }
        if let Some(found) = get(&path)?.filter(|r| close(r, length)).and_then(|r| read(&r)) {
            return Ok(found);
        }
    }
    let Some((artist, title)) = names.last() else { return Ok(Lookup::Missing) };
    let all = get(&format!("/api/search?q={}", encode(format!("{artist} {title}").trim())))?;
    let all = all.and_then(|v| v.as_array().cloned()).unwrap_or_default();
    Ok(choose(&all, &names, length).unwrap_or(Lookup::Missing))
}

fn close(record: &Value, length: Option<f64>) -> bool {
    match (record["duration"].as_f64(), length) {
        (Some(a), Some(b)) => (a - b).abs() <= TOLERANCE + 0.5,
        _ => true,
    }
}

/// Kết quả khớp cả tên, ca sĩ lẫn thời lượng; ưu tiên bản có mốc thời gian.
fn choose(all: &[Value], names: &[(String, String)], length: Option<f64>) -> Option<Lookup> {
    let matches = |r: &&Value| {
        let text = |key: &str| plain(r[key].as_str().unwrap_or_default());
        let (artist, title) = (text("artistName"), text("trackName"));
        let either =
            |a: &str, b: &str| !a.is_empty() && !b.is_empty() && (a.contains(b) || b.contains(a));
        names.iter().any(|(a, t)| title == plain(t) && either(&artist, &plain(a)))
    };
    let mut fit: Vec<_> = all.iter().filter(matches).filter(|r| close(r, length)).collect();
    fit.sort_by_key(|r| r["syncedLyrics"].as_str().is_none_or(str::is_empty));
    fit.into_iter().find_map(read)
}

fn read(record: &Value) -> Option<Lookup> {
    if record["instrumental"].as_bool() == Some(true) {
        return Some(Lookup::Instrumental);
    }
    let text = |key: &str| record[key].as_str().unwrap_or_default();
    let lyrics = Lyrics {
        synced: parse(text("syncedLyrics")),
        plain: text("plainLyrics").trim().lines().map(|l| l.trim().to_owned()).collect(),
    };
    let empty = lyrics.synced.is_empty() && lyrics.plain.is_empty();
    (!empty).then(|| Lookup::Found(Arc::new(lyrics)))
}

// ---------------------------------------------------------------- tên bài

/// Chỉ giữ chữ và số, để so tên mà không vướng dấu câu hay hoa thường.
fn plain(text: &str) -> String {
    text.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Các cặp (ca sĩ, tên bài) đáng thử, khả năng cao trước.
fn names(track: &Track) -> Vec<(String, String)> {
    let artist = clean_artist(&track.artist);
    let title = clean_title(&track.title);
    let mut out = vec![(artist.clone(), title.clone())];
    // Video thường đặt tên "Ca sĩ - Tên bài", còn ca sĩ lại là tên kênh.
    if let Some((a, b)) = [" - ", " – ", " — "].iter().find_map(|s| title.split_once(s)) {
        let (a, b) = (a.trim().to_owned(), b.trim().to_owned());
        let channel = plain(&artist);
        if !channel.is_empty() && plain(&b).contains(&channel) {
            out.push((b, a));
        } else {
            out.push((a, b));
        }
    }
    out.retain(|(_, title)| !title.is_empty());
    out
}

/// Tên ca sĩ không kèm phần đuôi mà YouTube gắn vào tên kênh.
pub fn clean_artist(artist: &str) -> String {
    let artist = artist.trim().trim_end_matches(" - Topic");
    let artist = artist.strip_suffix("VEVO").unwrap_or(artist);
    let artist = artist.strip_suffix(" Official").unwrap_or(artist);
    artist.trim().to_owned()
}

/// Những từ chỉ nói về bản video, không thuộc tên bài.
const NOISE: [&str; 13] = [
    "official",
    "mv",
    "m/v",
    "lyric",
    "lyrics",
    "video",
    "audio",
    "visualizer",
    "visualiser",
    "hd",
    "4k",
    "teaser",
    "vietsub",
];

fn noisy(text: &str) -> bool {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '/')
        .any(|word| NOISE.contains(&word))
}

fn clean_title(title: &str) -> String {
    let mut out = String::new();
    let mut rest = title;
    // Bỏ các ngoặc chỉ chứa lời chú về video, giữ ngoặc thuộc tên bài.
    while let Some(open) = rest.find(['(', '[', '【']) {
        let end = rest[open..].char_indices().find(|(_, c)| matches!(c, ')' | ']' | '】'));
        let Some((at, close)) = end else { break };
        let stop = open + at + close.len_utf8();
        out += &rest[..open];
        if !noisy(&rest[open..stop]) {
            out += &rest[open..stop];
        }
        rest = &rest[stop..];
    }
    out += rest;
    // "Tên bài | Ca sĩ | Official MV"
    let parts = out.split(['|', '｜']).map(str::trim).filter(|p| !p.is_empty());
    let mut out = parts.into_iter().find(|p| !noisy(p)).map_or_else(|| out.clone(), str::to_owned);
    // Lời chú không có ngoặc ở cuối: "Tên bài Official Music Video". Từ cuối đứng riêng như
    // "Video" có thể là tên bài nên chỉ cắt từ "official" hoặc "MV".
    let lower: Vec<_> = out.split_whitespace().map(str::to_lowercase).collect();
    let cut = lower.iter().skip(1).position(|w| ["official", "mv", "m/v"].contains(&w.as_str()));
    if let Some(cut) = cut {
        out = out.split_whitespace().take(cut + 1).collect::<Vec<_>>().join(" ");
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    out.trim_end_matches(['-', '–', '—', ' ']).to_owned()
}

// ---------------------------------------------------------------- LRC

/// Đọc `[phút:giây]câu`. Một câu có thể có nhiều mốc; dòng không có mốc bị bỏ qua.
fn parse(text: &str) -> Vec<(f64, String)> {
    let mut out = Vec::new();
    let mut shift = 0.;
    for line in text.lines() {
        let mut rest = line.trim();
        let mut times = Vec::new();
        while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            if let Some(time) = stamp(tag) {
                times.push(time);
            } else if let Some(ms) = tag.strip_prefix("offset:") {
                shift = ms.trim().parse::<f64>().map_or(0., |ms| ms / 1000.);
            } else {
                break;
            }
            rest = after.trim_start();
        }
        let words = without_word_times(rest);
        out.extend(times.into_iter().map(|time| (time, words.clone())));
    }
    for (time, _) in &mut out {
        *time = (*time - shift).max(0.);
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

fn stamp(tag: &str) -> Option<f64> {
    let (minutes, seconds) = tag.trim().split_once(':')?;
    let minutes: u32 = minutes.parse().ok()?;
    let seconds: f64 = seconds.replace(':', ".").parse().ok()?;
    (0. ..60.).contains(&seconds).then(|| f64::from(minutes) * 60. + seconds)
}

/// Bỏ mốc của từng từ, dạng `<00:12.30>`.
fn without_word_times(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some((before, after)) = rest.split_once('<') {
        out += before;
        match after.split_once('>') {
            Some((tag, after)) if stamp(tag).is_some() => rest = after,
            _ => {
                out.push('<');
                rest = after;
            }
        }
    }
    (out + rest).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Câu đang hát tại `time`.
pub fn current(synced: &[(f64, String)], time: f64) -> Option<usize> {
    synced.partition_point(|(at, _)| *at <= time).checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn track(title: &str, artist: &str) -> Track {
        Track { title: title.into(), artist: artist.into(), album: String::new() }
    }

    #[test]
    fn reads_lrc_with_repeats_and_broken_lines() {
        let text = "[ar:Ai đó]\n[00:10.50]một\nkhông mốc\n[00:05.00][01:02.25] hai\n[xx:1]ba\n[00:75.0]bốn\n[00:20.00]\n[00:30.00]<00:30.00>năm <00:31.00>sáu <3";
        let lines = parse(text);
        let expected = [(5., "hai"), (10.5, "một"), (20., ""), (30., "năm sáu <3"), (62.25, "hai")];
        assert_eq!(lines, expected.map(|(t, l)| (t, l.to_owned())));
        assert_eq!(parse("[offset:500]\n[00:01.00]a"), [(0.5, "a".to_owned())]);
        assert_eq!(current(&lines, 4.9), None);
        assert_eq!(current(&lines, 10.5), Some(1));
        assert_eq!(current(&lines, 999.), Some(4));
    }

    #[test]
    fn video_titles_become_song_names() {
        for (title, clean) in [
            ("Tên Bài (Official Music Video)", "Tên Bài"),
            ("Ca Sĩ - Tên Bài | Official MV", "Ca Sĩ - Tên Bài"),
            ("Tên Bài [MV] (feat. Ai Đó)", "Tên Bài (feat. Ai Đó)"),
            ("CA SĨ - TÊN BÀI OFFICIAL MV 4K", "CA SĨ - TÊN BÀI"),
            ("Video", "Video"),
            ("Movie (Live)", "Movie (Live)"),
            ("Dở (dang", "Dở (dang"),
        ] {
            assert_eq!(clean_title(title), clean);
        }
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(names(&track("Ca Sĩ - Bài (MV)", "Kênh Nhạc"))[1], pair("Ca Sĩ", "Bài"));
        assert_eq!(names(&track("Bài - Ca Sĩ", "Ca Sĩ Official"))[1], pair("Ca Sĩ", "Bài"));
        assert_eq!(names(&track("Bài", "Ca Sĩ - Topic")), [pair("Ca Sĩ", "Bài")]);
        assert_eq!(names(&track("Bài", "CaSiVEVO"))[0].0, "CaSi");
    }

    #[test]
    fn picks_the_matching_recording() {
        let record = |artist: &str, duration, synced: Value| {
            json!({"trackName": "Bài", "artistName": artist, "duration": duration,
                "plainLyrics": "a\nb", "syncedLyrics": synced, "instrumental": false})
        };
        let all = [
            record("Người khác", 200., json!("[00:01.00]sai")),
            record("Ca Sĩ", 230., json!("[00:01.00]sai")),
            record("Ca Sĩ", 201., Value::Null),
            record("Ca Sĩ feat. Ai", 199., json!("[00:01.00]đúng")),
        ];
        let names = names(&track("Bài", "ca sĩ"));
        let Some(Lookup::Found(found)) = choose(&all, &names, Some(200.)) else { panic!() };
        assert_eq!(found.synced[0].1, "đúng");
        assert_eq!(choose(&all[..2], &names, Some(200.)), None);
        assert_eq!(read(&json!({"instrumental": true})), Some(Lookup::Instrumental));
        assert_eq!(read(&json!({"plainLyrics": null, "syncedLyrics": null})), None);
    }

    #[test]
    fn asks_exactly_first_then_searches() {
        let mut asked = Vec::new();
        let found = find(&track("Ca Sĩ - Bài", "Kênh"), Some(200.), &mut |path| {
            asked.push(path.to_owned());
            Ok(None)
        });
        assert_eq!(found, Ok(Lookup::Missing));
        assert_eq!(asked.len(), 3);
        assert!(asked[0].starts_with("/api/get?track_name=Ca%20S%C4%A9%20-%20B%C3%A0i&"));
        assert!(asked[1].ends_with("&artist_name=Ca%20S%C4%A9&duration=200"));
        assert_eq!(asked[2], "/api/search?q=Ca%20S%C4%A9%20B%C3%A0i");
        // Lỗi mạng không bị hiểu thành "không có lời".
        let wait = Duration::from_secs(9);
        assert_eq!(find(&track("a", "b"), None, &mut |_| Err(wait)), Err(wait));
    }

    /// Chỉ in số dòng, không in lời: `cargo test real_lookup -- --ignored --nocapture`
    #[test]
    #[ignore = "gọi LRCLIB thật"]
    fn real_lookup() {
        let client = connect().unwrap();
        for (title, artist, length) in [
            ("Never Gonna Give You Up", "Rick Astley", Some(213.)),
            ("Rick Astley - Never Gonna Give You Up (Official Video)", "Rick Astley", None),
            ("zzqx khong co bai nay", "zzqx", None),
        ] {
            let mut get = |path: &str| fetch(&client, path);
            match find(&track(title, artist), length, &mut get) {
                Ok(Lookup::Found(l)) => {
                    println!(
                        "{title}: {} dòng có mốc, {} dòng thường",
                        l.synced.len(),
                        l.plain.len()
                    )
                }
                other => println!("{title}: {other:?}"),
            }
        }
    }
}
