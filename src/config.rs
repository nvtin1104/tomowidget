//! Cấu hình lưu dạng JSON trong thư mục cấu hình của người dùng.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Config {
    version: u32,
    /// Mã ngôn ngữ giao diện, xem `i18n::Lang`.
    #[serde(default = "default_language")]
    pub language: String,
    /// Mã theme màu, xem `theme::Theme`.
    #[serde(default = "default_theme")]
    pub theme: String,
    /// Đã qua màn hình chào. File từ các bản trước không có mục này, và người dùng cũ thì khỏi chào.
    #[serde(default = "welcomed")]
    pub welcomed: bool,
    pub widgets: BTreeMap<String, WidgetConfig>,
}

fn default_language() -> String {
    crate::i18n::Lang::default().code().to_owned()
}

fn default_theme() -> String {
    crate::theme::Theme::default().code().to_owned()
}

fn welcomed() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: 7,
            language: default_language(),
            theme: default_theme(),
            welcomed: welcomed(),
            widgets: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WidgetConfig {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub enabled: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub multiple: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub monitors: Vec<String>,
    pub shared: CopyConfig,
    pub serial: u64,
    pub copies: BTreeMap<String, CopyConfig>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CopyConfig {
    pub name: String,
    pub screen: String,
    pub visible: bool,
    pub position: Option<(i32, i32)>,
    pub values: BTreeMap<String, Value>,
    pub state: Value,
}

/// `TOMOWIDGET_CONFIG_DIR` cho phép chạy với một bộ cấu hình riêng.
pub fn path() -> PathBuf {
    if let Some(dir) = std::env::var_os("TOMOWIDGET_CONFIG_DIR") {
        return PathBuf::from(dir).join("config.json");
    }
    directories::ProjectDirs::from("", "", "TomoWidget")
        .map_or_else(|| PathBuf::from("."), |d| d.config_dir().to_path_buf())
        .join("config.json")
}

// Bản 2 lưu theo mặt. Ưu tiên mặt đang bật đầu tiên trên từng màn hình.
fn upgrade(old: Config) -> io::Result<Config> {
    use crate::widget::clock::engine::{Engine, Stopwatch, Timer};
    let mut out = Config::default();
    for active in [true, false] {
        for face in ["date", "minimal", "analog"] {
            let Some(widget) = old.widgets.get(face) else { continue };
            let mut copies = widget.copies.clone();
            for key in &widget.monitors {
                copies.entry(key.clone()).or_default();
            }
            for (key, copy) in copies {
                if active != (widget.enabled && widget.monitors.contains(&key)) {
                    continue;
                }
                let engine: Engine = if copy.state.is_null() {
                    Engine::default()
                } else {
                    serde_json::from_value(copy.state.clone())?
                };
                let clock = out.widgets.entry("clock".to_owned()).or_default();
                clock.copies.entry(key.clone()).or_insert_with(|| {
                    let mut style = copy.clone();
                    style.values.insert("face".into(), face.into());
                    style.state = Value::Null;
                    style
                });
                if active && !clock.monitors.contains(&key) {
                    clock.enabled = true;
                    clock.monitors.push(key.clone());
                }
                for id in ["timer", "alarm", "countdown"] {
                    let target = out.widgets.entry(id.into()).or_default();
                    let dest = target.copies.entry(key.clone()).or_insert_with(|| CopyConfig {
                        values: copy.values.clone(),
                        ..Default::default()
                    });
                    let mut state: Engine = if dest.state.is_null() {
                        Engine::default()
                    } else {
                        serde_json::from_value(dest.state.clone())?
                    };
                    let has_data = match id {
                        "timer" => {
                            if state.timer == Timer::Idle {
                                state.timer = engine.timer;
                            }
                            if state.stopwatch == Stopwatch::default() {
                                state.stopwatch = engine.stopwatch.clone();
                            }
                            engine.timer != Timer::Idle || engine.stopwatch != Stopwatch::default()
                        }
                        "alarm" => {
                            state.alarms.extend_from_slice(&engine.alarms);
                            state.ringing.extend_from_slice(&engine.ringing);
                            state.snoozed.extend_from_slice(&engine.snoozed);
                            state.missed.extend_from_slice(&engine.missed);
                            !state.alarms.is_empty()
                                || !state.ringing.is_empty()
                                || !state.snoozed.is_empty()
                                || !state.missed.is_empty()
                        }
                        _ => {
                            state.countdowns.extend_from_slice(&engine.countdowns);
                            !engine.countdowns.is_empty()
                        }
                    };
                    dest.state = serde_json::to_value(state)?;
                    if active && has_data && !target.monitors.contains(&key) {
                        target.enabled = true;
                        target.monitors.push(key.clone());
                        dest.values = copy.values.clone();
                    }
                }
            }
        }
    }
    for widget in out.widgets.values_mut() {
        widget.multiple = widget.monitors.len() > 1;
    }
    merge_alarms(out)
}

// Bản 3 lưu lịch trong widget báo thức, tách khỏi hình thức đồng hồ.
fn merge_alarms(mut config: Config) -> io::Result<Config> {
    use crate::widget::clock::engine::Engine;
    config.version = 4;
    if let Some(alarms) = config.widgets.remove("alarm") {
        let clock = config.widgets.entry("clock".into()).or_default();
        // Chỉ chuyển dữ liệu báo thức. Không đổi trạng thái bật hoặc màn hình của đồng hồ.
        for (source, copy) in alarms.copies {
            let target = if clock.enabled
                && clock.monitors.len() == 1
                && alarms.enabled
                && alarms.monitors.contains(&source)
            {
                clock.monitors[0].clone()
            } else {
                source
            };
            let dest = clock.copies.entry(target).or_default();
            for key in ["volume", "tone"] {
                if let Some(value) = copy.values.get(key) {
                    dest.values.insert(key.into(), value.clone());
                }
            }
            if copy.state.is_null() {
                continue;
            }
            let alarm: Engine = serde_json::from_value(copy.state)?;
            let mut state: Engine = if dest.state.is_null() {
                Engine::default()
            } else {
                serde_json::from_value(dest.state.clone())?
            };
            state.alarms.extend(alarm.alarms);
            state.snoozed.extend(alarm.snoozed);
            state.ringing.extend(alarm.ringing);
            state.missed.extend(alarm.missed);
            dest.state = serde_json::to_value(state)?;
        }
    }
    if let Some(clock) = config.widgets.get_mut("clock") {
        for copy in clock.copies.values_mut() {
            copy.values.remove("clock.alarm");
        }
    }
    Ok(config)
}

impl WidgetConfig {
    pub fn add(&mut self, mut item: CopyConfig, label: &str) -> String {
        self.serial += 1;
        let key = format!("item-{:08}", self.serial);
        if item.name.is_empty() {
            item.name = format!("{label} {}", self.serial);
        }
        self.copies.insert(key.clone(), item);
        key
    }
}

fn item_lists(mut old: Config) -> io::Result<Config> {
    use crate::widget::clock::engine::Engine;
    let mut out = Config { version: 5, ..Default::default() };
    let mut alarms = Engine::default();
    for (kind, label) in [("clock", "Đồng hồ"), ("timer", "Đếm giờ"), ("countdown", "Đếm ngược")]
    {
        let Some(mut group) = old.widgets.remove(kind) else { continue };
        let clock = kind == "clock";
        let list = out.widgets.entry(if clock { "clock" } else { "timer" }.into()).or_default();
        for screen in &group.monitors {
            group.copies.entry(screen.clone()).or_default();
        }
        for (screen, mut item) in group.copies {
            let selected = group.monitors.contains(&screen);
            item.visible = group.enabled && selected;
            item.screen = screen;
            let mut engine: Engine = if item.state.is_null() {
                Engine::default()
            } else {
                serde_json::from_value(item.state.clone())?
            };
            if clock {
                alarms.alarms.append(&mut engine.alarms);
                alarms.snoozed.append(&mut engine.snoozed);
                alarms.ringing.append(&mut engine.ringing);
                alarms.missed.append(&mut engine.missed);
                for k in ["tone", "volume"] {
                    if let Some(v) = item.values.remove(k)
                        && (group.monitors.first() == Some(&item.screen)
                            || (group.monitors.is_empty() && !list.shared.values.contains_key(k)))
                    {
                        list.shared.values.insert(k.into(), v);
                    }
                }
                item.state = Value::Null;
                if !selected && item.position.is_none() && item.values.is_empty() {
                    continue;
                }
            } else {
                item.values.insert("mode".into(), kind.into());
                if kind == "countdown" && !engine.countdowns.is_empty() {
                    for countdown in engine.countdowns {
                        let mut copy = item.clone();
                        copy.name = countdown.name.clone();
                        copy.visible &=
                            countdown.phase != crate::widget::clock::engine::Phase::Ready;
                        copy.state = serde_json::to_value(Engine {
                            countdowns: vec![countdown],
                            ..Default::default()
                        })?;
                        list.add(copy, label);
                        item.position = None;
                    }
                    continue;
                }
            }
            list.add(item, label);
        }
        if clock {
            list.shared.state = serde_json::to_value(&alarms)?;
        }
    }
    Ok(out)
}

// Bản 5 để đếm giờ và đếm ngược chung một widget, phân biệt bằng `mode`.
// Mục có dữ liệu ở cả hai chế độ được tách đôi; phần không hiển thị thành mục ẩn.
fn split_timers(mut config: Config) -> io::Result<Config> {
    use crate::widget::clock::engine::{Engine, Stopwatch, Timer};
    config.version = 6;
    let Some(old) = config.widgets.remove("timer") else { return Ok(config) };
    let empty =
        || WidgetConfig { shared: old.shared.clone(), serial: old.serial, ..Default::default() };
    let (mut timers, mut countdowns) = (empty(), empty());
    for (key, mut item) in old.copies {
        let is_countdown = item.values.remove("mode").is_some_and(|m| m == "countdown");
        let mut main: Engine = if item.state.is_null() {
            Engine::default()
        } else {
            serde_json::from_value(item.state.clone())?
        };
        let mut other = Engine::default();
        let (group, other_group, name) = if is_countdown {
            std::mem::swap(&mut main.timer, &mut other.timer);
            std::mem::swap(&mut main.stopwatch, &mut other.stopwatch);
            (&mut countdowns, &mut timers, "Đếm giờ".to_owned())
        } else {
            std::mem::swap(&mut main.countdowns, &mut other.countdowns);
            let name = other.countdowns.first().map(|c| c.name.clone()).unwrap_or_default();
            (&mut timers, &mut countdowns, name)
        };
        if other.timer != Timer::Idle
            || other.stopwatch != Stopwatch::default()
            || !other.countdowns.is_empty()
        {
            let state = serde_json::to_value(other)?;
            let copy = CopyConfig { name, visible: false, position: None, state, ..item.clone() };
            other_group.copies.insert(key.clone(), copy);
        }
        if !item.state.is_null() {
            item.state = serde_json::to_value(main)?;
        }
        group.copies.insert(key, item);
    }
    for (id, group) in [("timer", timers), ("countdown", countdowns)] {
        if !group.copies.is_empty() {
            config.widgets.insert(id.into(), group);
        }
    }
    Ok(config)
}

// Bản 6 còn hẹn giờ trong widget đếm giờ, trùng với đếm ngược. Lượt đang chạy hoặc tạm dừng
// thành một mục đếm ngược. Mục chỉ dùng để hẹn giờ thì chuyển hẳn sang.
fn move_timers(mut config: Config) -> io::Result<Config> {
    use crate::widget::clock::engine::{Engine, Now, Stopwatch};
    config.version = 7;
    let now = Now::read();
    let mut moved = Vec::new();
    if let Some(group) = config.widgets.get_mut("timer") {
        for (key, mut item) in std::mem::take(&mut group.copies) {
            if item.state.is_null() {
                group.copies.insert(key, item);
                continue;
            }
            let old: Engine = serde_json::from_value(item.state)?;
            let countdown = old.timer.into_countdown("Hẹn giờ", now);
            let only_timer = countdown.is_some() && old.stopwatch == Stopwatch::default();
            item.state =
                serde_json::to_value(Engine { stopwatch: old.stopwatch, ..Default::default() })?;
            if let Some(c) = countdown {
                let state =
                    serde_json::to_value(Engine { countdowns: vec![c], ..Default::default() })?;
                moved.push(if only_timer {
                    CopyConfig { state, ..item.clone() }
                } else {
                    let name = "Hẹn giờ".to_owned();
                    CopyConfig { name, position: None, state, ..item.clone() }
                });
            }
            if !only_timer {
                group.copies.insert(key, item);
            }
        }
    }
    if !moved.is_empty() {
        let group = config.widgets.entry("countdown".into()).or_default();
        for item in moved {
            group.add(item, "Đếm ngược");
        }
    }
    Ok(config)
}

pub fn load(path: &Path) -> io::Result<Config> {
    use io::Write;
    let bytes = match fs::read(path) {
        Ok(data) => data,
        // Chưa có file nào thì đây là lần mở đầu tiên trên máy.
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(Config { welcomed: false, ..Config::default() });
        }
        Err(e) => return Err(e),
    };
    let mut config = Config::default();
    let kind = match serde_json::from_slice::<Value>(&bytes) {
        Ok(v) if v["version"] == 2 => {
            config = upgrade(serde_json::from_value(v)?)?;
            "v2"
        }
        Ok(v) if v["version"] == 3 => {
            config = merge_alarms(serde_json::from_value(v)?)?;
            "v3"
        }
        Ok(v) if v.get("version").is_some() => {
            if v["version"] == 4 {
                config = serde_json::from_value(v)?;
                "v4"
            } else if v["version"] == 5 {
                config = serde_json::from_value(v)?;
                "v5"
            } else if v["version"] == 6 {
                config = serde_json::from_value(v)?;
                "v6"
            } else if v["version"] != 7 {
                return Err(io::Error::other("Phiên bản cấu hình không được hỗ trợ"));
            } else {
                return Ok(serde_json::from_value(v)?);
            }
        }
        Ok(_) => "v1",
        Err(_) => "broken",
    };
    if config.version == 4 {
        config = item_lists(config)?;
    }
    if config.version == 5 {
        config = split_timers(config)?;
    }
    if config.version == 6 {
        config = move_timers(config)?;
    }
    // Không ghi đè bản sao trước đó, kể cả sau lần nâng cấp bị gián đoạn.
    for i in 0.. {
        let ext = if i == 0 { format!("{kind}.json") } else { format!("{kind}-{i}.json") };
        match fs::File::create_new(path.with_extension(ext)) {
            Ok(mut file) => {
                file.write_all(&bytes)?;
                file.sync_all()?;
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    save(path, &config)?;
    Ok(config)
}

pub fn save(path: &Path, config: &Config) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(config)?)?;
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tomowidget-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("config.json")
    }

    #[test]
    fn round_trips() {
        let path = temp("round");
        let mut c = Config::default();
        let w = c.widgets.entry("clock".into()).or_default();
        let w = w.copies.entry("B".into()).or_default();
        w.position = Some((12, 34));
        w.values.insert("scale".into(), 1.5.into());
        save(&path, &c).unwrap();
        assert_eq!(load(&path).unwrap(), c);
    }

    #[test]
    fn only_a_new_computer_gets_the_welcome_page() {
        let path = temp("welcome");
        let fresh = load(&path).unwrap();
        assert!(!fresh.welcomed);
        assert_eq!(fresh.theme, "graphite");
        // Đóng giữa chừng: file đã có nhưng lần sau vẫn chào.
        save(&path, &fresh).unwrap();
        assert!(!load(&path).unwrap().welcomed);
        let done = Config { welcomed: true, theme: "forest".into(), ..fresh };
        save(&path, &done).unwrap();
        assert_eq!(load(&path).unwrap(), done);
        // File của 0.3.0 không có hai mục này, và vẫn là phiên bản 7 nên không cần sao lưu.
        fs::write(&path, r#"{"version":7,"language":"en","widgets":{}}"#).unwrap();
        let old = load(&path).unwrap();
        assert!(old.welcomed);
        assert_eq!((old.language.as_str(), old.theme.as_str()), ("en", "graphite"));
        assert!(!path.with_extension("v7.json").exists());
    }

    #[test]
    fn splits_v2_without_duplicate_timers() {
        let path = temp("v2");
        let mut old = Config { version: 2, ..Default::default() };
        for face in ["minimal", "date"] {
            let w = old.widgets.entry(face.into()).or_default();
            w.enabled = true;
            w.monitors.push("X".into());
            let c = w.copies.entry("X".into()).or_default();
            if face == "minimal" {
                c.state = serde_json::json!({"timer":{"Paused":{"left":42000,"total":60000}}});
            }
        }
        save(&path, &old).unwrap();
        let next = load(&path).unwrap();
        let has_data = |c: &&CopyConfig| !c.state["countdowns"][0].is_null();
        let timer = next.widgets["countdown"].copies.values().find(has_data).unwrap();
        assert_eq!(next.widgets["clock"].copies["item-00000001"].values["face"], "date");
        assert!(timer.visible);
        assert!(next.widgets["timer"].copies.is_empty());
        let state = timer.state.clone();
        let engine: crate::widget::clock::engine::Engine = serde_json::from_value(state).unwrap();
        let now = crate::widget::clock::engine::Now::read();
        assert_eq!(engine.countdowns[0].left(now), 42000);
        assert!(!next.widgets.contains_key("alarm"));
        assert_eq!(next, load(&path).unwrap());
        assert!(path.with_extension("v2.json").exists());
    }
    #[test]
    fn clock_inherits_old_alarm_once() {
        let path = temp("merge");
        let mut old = Config { version: 3, ..Default::default() };
        let original = old.widgets.entry("clock".into()).or_default();
        original.enabled = true;
        original.monitors.push("A".into());
        let alarm = old.widgets.entry("alarm".into()).or_default();
        alarm.enabled = true;
        alarm.monitors.push("B".into());
        let copy = alarm.copies.entry("B".into()).or_default();
        copy.values.insert("tone".into(), "pulse".into());
        copy.state = serde_json::json!({"alarms":[{"hour":7,"minute":10,"label":"Dậy","days":[false,false,false,false,false,false,false],"next":null}]});
        save(&path, &old).unwrap();
        let new = load(&path).unwrap();
        assert!(path.with_extension("v3.json").is_file());
        assert!(!new.widgets.contains_key("alarm"));
        let clock = &new.widgets["clock"];
        let item = &clock.copies["item-00000001"];
        assert!(item.visible);
        assert_eq!(item.screen, "A");
        assert_eq!(clock.shared.values["tone"], "pulse");
        assert_eq!(clock.shared.state["alarms"][0]["label"], "Dậy");
        assert_eq!(new, load(&path).unwrap());
    }
    #[test]
    fn merging_alarms_preserves_display_selection() {
        for (enabled, multiple, monitors) in [
            (false, false, vec!["A"]),
            (true, false, vec!["B"]),
            (true, true, vec!["B", "C"]),
            (false, false, vec![]),
        ] {
            let mut old = Config { version: 3, ..Default::default() };
            let clock = WidgetConfig {
                enabled,
                multiple,
                monitors: monitors.into_iter().map(str::to_owned).collect(),
                ..Default::default()
            };
            old.widgets.insert("clock".into(), clock.clone());
            old.widgets.insert(
                "alarm".into(),
                WidgetConfig {
                    enabled: true,
                    multiple: true,
                    monitors: vec!["A".into(), "D".into()],
                    ..Default::default()
                },
            );
            let new = merge_alarms(old).unwrap();
            assert_eq!(new.widgets["clock"], clock);
        }
    }
    #[test]
    fn migrates_v4_into_separate_items_once() {
        let path = temp("lists");
        let mut cfg = Config { version: 4, ..Default::default() };
        let group = cfg.widgets.entry("countdown".into()).or_default();
        group.enabled = true;
        group.monitors.push("B".into());
        let item = group.copies.entry("B".into()).or_default();
        item.position = Some((35, 65));
        item.state = serde_json::json!({"countdowns":[
            {"name":"A","start":"2026-12-25T00:00:00","target":"2026-12-25T00:05:00","phase":"Running"},
            {"name":"B","start":"2026-12-25T00:00:00","target":"2026-12-25T00:10:00","phase":"Ready"}
        ]});
        save(&path, &cfg).unwrap();
        let next = load(&path).unwrap();
        assert_eq!(next, load(&path).unwrap());
        assert!(path.with_extension("v4.json").exists());
        let items: Vec<_> = next.widgets["countdown"].copies.values().collect();
        assert_eq!(items.len(), 2);
        assert!(items[0].visible && !items[1].visible);
        assert_eq!(items[0].position, Some((35, 65)));
        assert_eq!(items[1].name, "B");
        assert_eq!(items[1].state["countdowns"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn splits_v5_timer_and_countdown_without_losing_data() {
        let path = temp("modes");
        let mut cfg = Config { version: 5, ..Default::default() };
        let group = cfg.widgets.entry("timer".into()).or_default();
        group.serial = 3;
        let countdown = serde_json::json!([
            {"name":"Tết","start":"2026-12-25T00:00:00","target":"2026-12-25T00:05:00","phase":"Ready"}
        ]);
        for (key, mode, state) in [
            (
                "a",
                "timer",
                serde_json::json!({"countdowns":countdown,"stopwatch":{"started":null,"accumulated":9}}),
            ),
            ("b", "countdown", serde_json::json!({"countdowns":countdown})),
            ("c", "timer", Value::Null),
        ] {
            let item = group.copies.entry(key.into()).or_default();
            item.visible = true;
            item.position = Some((1, 2));
            item.values.insert("mode".into(), mode.into());
            item.state = state;
        }
        save(&path, &cfg).unwrap();
        let next = load(&path).unwrap();
        assert_eq!(next, load(&path).unwrap());
        assert!(path.with_extension("v5.json").exists());
        let (timers, countdowns) = (&next.widgets["timer"], &next.widgets["countdown"]);
        assert_eq!(timers.copies.keys().collect::<Vec<_>>(), ["a", "c"]);
        assert_eq!(countdowns.copies.keys().collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!((timers.serial, countdowns.serial), (3, 3));
        assert_eq!(timers.copies["a"].state["stopwatch"]["accumulated"], 9);
        assert!(timers.copies["a"].state["countdowns"].as_array().unwrap().is_empty());
        let moved = &countdowns.copies["a"];
        assert_eq!((moved.name.as_str(), moved.visible, moved.position), ("Tết", false, None));
        assert_eq!(moved.state["countdowns"][0]["name"], "Tết");
        assert!(countdowns.copies["b"].visible);
        assert!(!countdowns.copies["b"].values.contains_key("mode"));
    }

    #[test]
    fn moves_v6_timer_to_countdown_and_keeps_stopwatch() {
        let path = temp("timers");
        let mut cfg = Config { version: 6, ..Default::default() };
        let item = cfg.widgets.entry("timer".into()).or_default().copies.entry("a".into());
        let item = item.or_default();
        item.visible = true;
        item.state = serde_json::json!({
            "stopwatch":{"started":null,"accumulated":9},
            "timer":{"Paused":{"left":5000,"total":9000}}
        });
        cfg.widgets.entry("countdown".into()).or_default().serial = 5;
        save(&path, &cfg).unwrap();
        let next = load(&path).unwrap();
        assert_eq!(next, load(&path).unwrap());
        assert!(path.with_extension("v6.json").exists());
        let watch = &next.widgets["timer"].copies["a"];
        assert_eq!(watch.state["stopwatch"]["accumulated"], 9);
        assert!(watch.state.get("timer").is_none());
        let moved = &next.widgets["countdown"].copies["item-00000006"];
        assert_eq!((moved.name.as_str(), moved.visible), ("Hẹn giờ", true));
        assert!(moved.state["countdowns"][0]["phase"]["Paused"].is_string());
    }

    #[test]
    fn reset_once() {
        let path = temp("old");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let old = r#"{"widgets":{"clock":{"enabled":true}}}"#;
        fs::write(&path, old).unwrap();
        let mut c = load(&path).unwrap();
        assert!(c.widgets.is_empty());
        assert_eq!(fs::read_to_string(path.with_extension("v1.json")).unwrap(), old);
        c.widgets.entry("date".into()).or_default().enabled = true;
        save(&path, &c).unwrap();
        assert_eq!(load(&path).unwrap(), c);
        assert!(!path.with_extension("v1-1.json").exists());
    }
    #[test]
    fn broken_file_is_backed_up() {
        let path = temp("broken");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{ hỏng").unwrap();
        assert_eq!(load(&path).unwrap(), Config::default());
        assert_eq!(fs::read_to_string(path.with_extension("broken.json")).unwrap(), "{ hỏng");
    }
}
