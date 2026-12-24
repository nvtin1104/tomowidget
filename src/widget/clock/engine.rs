//! Bấm giờ, báo thức và đếm ngược. Không đụng tới UI hay đồng hồ hệ thống:
//! thời điểm hiện tại luôn được truyền vào, nên test được.
//!
//! Bấm giờ và báo lại dùng mốc tuyệt đối (ms Unix). Báo thức và đếm ngược dùng giờ địa phương,
//! nên "7:00" vẫn là 7:00 khi đổi múi giờ.

use jiff::civil::DateTime;
use jiff::{SignedDuration, ToSpan, ZonedDateTime};
use serde::{Deserialize, Serialize};

const MINUTE: i64 = 60_000;
/// Trễ hơn mức này (máy ngủ, app tắt) thì chỉ ghi là đã lỡ.
const MAX_LATE: i64 = 10 * MINUTE;
/// Không ai bấm tắt thì tự ngừng kêu.
const RING_LIMIT: i64 = 5 * MINUTE;
pub const SNOOZE_MINUTES: i64 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Now {
    pub ms: i64,
    pub local: DateTime,
}

impl Now {
    pub fn read() -> Self {
        let z = ZonedDateTime::now();
        Self { ms: z.timestamp().as_millisecond(), local: z.datetime() }
    }
}

/// Hẹn giờ của các bản cấu hình cũ. Chỉ còn để đọc và chuyển thành đếm ngược.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Timer {
    #[default]
    Idle,
    Running {
        end: i64,
        total: i64,
    },
    Paused {
        left: i64,
        total: i64,
    },
}

impl Timer {
    fn is_idle(&self) -> bool {
        *self == Self::Idle
    }

    pub fn into_countdown(self, name: &str, now: Now) -> Option<Countdown> {
        let (left, total, phase) = match self {
            Self::Idle => return None,
            Self::Running { end, total } => (end - now.ms, total, Phase::Running),
            Self::Paused { left, total } => (left, total, Phase::Paused(now.local)),
        };
        let target = now.local.checked_add(SignedDuration::from_millis(left)).ok()?;
        let start = target.checked_sub(SignedDuration::from_millis(total)).ok()?;
        Some(Countdown { phase, name: name.into(), start, target })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlarmSound {
    pub tone: String,
    /// Phần trăm.
    pub volume: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alarm {
    pub hour: i8,
    pub minute: i8,
    /// Từ thứ Hai tới Chủ nhật; không chọn ngày nào nghĩa là chỉ báo một lần.
    pub days: [bool; 7],
    pub label: String,
    /// Lần báo kế tiếp; `None` là đang tắt.
    pub next: Option<DateTime>,
    /// `None` là theo âm mặc định.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<AlarmSound>,
}

impl Alarm {
    pub fn new(hour: i8, minute: i8, days: [bool; 7], label: &str, now: Now) -> Self {
        let label = label.trim();
        let label = if label.is_empty() { "Báo thức" } else { label };
        let mut a = Self { hour, minute, days, label: label.into(), next: None, sound: None };
        a.next = a.next_after(now.local);
        a
    }

    pub fn repeats(&self) -> bool {
        self.days.contains(&true)
    }

    pub fn set_enabled(&mut self, on: bool, now: Now) {
        self.next = if on { self.next_after(now.local) } else { None };
    }

    fn next_after(&self, now: DateTime) -> Option<DateTime> {
        (0..=7).find_map(|d| {
            let day = now.date().checked_add(d.days()).ok()?;
            let at = day.at(self.hour, self.minute, 0, 0);
            let weekday = day.weekday().to_monday_zero_offset() as usize;
            (at > now && (!self.repeats() || self.days[weekday])).then_some(at)
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Countdown {
    #[serde(default)]
    pub phase: Phase,
    pub name: String,
    pub start: DateTime,
    pub target: DateTime,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Ready,
    #[default]
    Running,
    /// Tạm dừng từ thời điểm này.
    Paused(DateTime),
    Done,
}
impl Countdown {
    /// Khi chạy tiếp, dời cả hai mốc theo thời gian đã dừng để thanh tiến trình không nhảy.
    pub fn toggle_pause(&mut self, now: Now) {
        match self.phase {
            Phase::Running => self.phase = Phase::Paused(now.local),
            Phase::Paused(since) => {
                let gap = since.duration_until(now.local);
                if let (Ok(start), Ok(target)) =
                    (self.start.checked_add(gap), self.target.checked_add(gap))
                {
                    (self.start, self.target, self.phase) = (start, target, Phase::Running);
                }
            }
            Phase::Ready | Phase::Done => {}
        }
    }
    pub fn start_again(&mut self, now: Now) {
        let duration = self.start.duration_until(self.target);
        if let Ok(end) = now.local.checked_add(duration) {
            self.start = now.local;
            self.target = end;
            self.phase = Phase::Running;
        }
    }
    pub fn left(&self, now: Now) -> i64 {
        match self.phase {
            Phase::Done => 0,
            Phase::Ready => millis_between(self.start, self.target),
            Phase::Running => millis_between(now.local, self.target).max(0),
            Phase::Paused(since) => millis_between(since, self.target).max(0),
        }
    }
    pub fn fraction(&self, now: Now) -> f32 {
        (self.left(now) as f32 / millis_between(self.start, self.target).max(1) as f32)
            .clamp(0., 1.)
    }
}
fn read_countdowns<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Countdown>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Saved {
        Many(Vec<Countdown>),
        Old(Option<Countdown>),
    }
    Ok(match Saved::deserialize(d)? {
        Saved::Many(list) => list,
        Saved::Old(one) => one.into_iter().collect(),
    })
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snooze {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<AlarmSound>,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ring {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<AlarmSound>,
    since: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Engine {
    pub stopwatch: Stopwatch,
    #[serde(skip_serializing_if = "Timer::is_idle")]
    pub timer: Timer,
    pub alarms: Vec<Alarm>,
    #[serde(alias = "countdown", deserialize_with = "read_countdowns")]
    pub countdowns: Vec<Countdown>,
    pub snoozed: Vec<Snooze>,
    pub ringing: Vec<Ring>,
    pub missed: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stopwatch {
    pub started: Option<i64>,
    accumulated: i64,
}
impl Stopwatch {
    pub fn elapsed(&self, ms: i64) -> i64 {
        self.accumulated + self.started.map_or(0, |start| (ms - start).max(0))
    }
    pub fn toggle(&mut self, ms: i64) {
        if self.started.is_some() {
            self.accumulated = self.elapsed(ms);
            self.started = None;
        } else {
            self.started = Some(ms);
        }
    }
}

#[test]
fn stopwatch_excludes_paused_time() {
    let mut timer = Stopwatch::default();
    timer.toggle(100);
    timer.toggle(1100);
    assert_eq!(timer.elapsed(5500), 1000);
    timer.toggle(6000);
    assert_eq!(timer.elapsed(6500), 1500);
}

impl Engine {
    /// Báo mọi thứ đã tới giờ. Trả về `true` nếu có gì thay đổi.
    pub fn tick(&mut self, now: Now) -> bool {
        let mut due: Vec<(String, Option<AlarmSound>, i64)> = Vec::new();

        for a in &mut self.alarms {
            if let Some(at) = a.next
                && at <= now.local
            {
                due.push((a.label.clone(), a.sound.clone(), millis_between(at, now.local)));
                a.next = if a.repeats() { a.next_after(now.local) } else { None };
            }
        }
        let mut finished = false;
        for c in &mut self.countdowns {
            if c.phase == Phase::Running && c.target <= now.local {
                c.phase = Phase::Done;
                finished = true;
            }
        }
        self.snoozed.retain(|s| {
            let waiting = s.at > now.ms;
            if !waiting {
                due.push((s.label.clone(), s.sound.clone(), now.ms - s.at));
            }
            waiting
        });

        let mut changed = finished || !due.is_empty();
        for (label, sound, late) in due {
            if late > MAX_LATE {
                self.missed.push(label);
            } else {
                self.ringing.push(Ring { label, sound, since: now.ms });
            }
        }
        let missed = &mut self.missed;
        self.ringing.retain(|r| {
            let keep = now.ms - r.since < RING_LIMIT;
            if !keep {
                missed.push(r.label.clone());
                changed = true;
            }
            keep
        });
        changed
    }

    /// Khi tắt báo thức chung: ngừng kêu và bỏ qua các lần đã tới giờ, để lúc bật lại
    /// không báo bù. Lịch vẫn được giữ.
    pub fn skip_alarms(&mut self, now: Now) -> bool {
        let mut changed =
            !(self.ringing.is_empty() && self.snoozed.is_empty() && self.missed.is_empty());
        self.dismiss();
        self.snoozed.clear();
        for a in &mut self.alarms {
            if a.next.is_some_and(|at| at <= now.local) {
                a.next = if a.repeats() { a.next_after(now.local) } else { None };
                changed = true;
            }
        }
        changed
    }

    /// Âm cần phát lúc này. Báo thức im lặng không chặn âm của báo thức khác đang reo.
    pub fn sound(&self, now: Now, fallback: &AlarmSound) -> Option<AlarmSound> {
        let countdown = self.countdowns.iter().any(|c| {
            c.phase == Phase::Done && (0..RING_LIMIT).contains(&millis_between(c.target, now.local))
        });
        self.ringing
            .iter()
            .map(|r| r.sound.as_ref().unwrap_or(fallback))
            .chain(countdown.then_some(fallback))
            .find(|s| s.tone != crate::sound::OFF)
            .cloned()
    }
    pub fn dismiss(&mut self) {
        self.ringing.clear();
        self.missed.clear();
    }

    pub fn snooze(&mut self, now: Now) {
        let at = now.ms + SNOOZE_MINUTES * MINUTE;
        self.snoozed.extend(self.ringing.drain(..).map(|r| Snooze {
            label: r.label,
            sound: r.sound,
            at,
        }));
    }
}

fn millis_between(from: DateTime, to: DateTime) -> i64 {
    i64::try_from(from.duration_until(to).as_millis()).unwrap_or(i64::MAX)
}

/// "Reo sau 1 ngày 2 giờ 5 phút", làm tròn lên phút.
pub fn until_text(now: DateTime, at: DateTime) -> String {
    let minutes = (millis_between(now, at).max(0) + MINUTE - 1) / MINUTE;
    let mut out = "Reo sau".to_owned();
    for (n, unit) in [(minutes / 1440, "ngày"), (minutes / 60 % 24, "giờ"), (minutes % 60, "phút")]
    {
        if n > 0 || (minutes == 0 && unit == "phút") {
            out.push_str(&format!(" {n} {unit}"));
        }
    }
    out
}

pub fn duration_text(ms: i64) -> String {
    let sec = (ms.max(0) + 999) / 1000;
    format!("{:02}:{:02}:{:02}", sec / 3600, sec / 60 % 60, sec % 60)
}
#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    // 2026-12-23 là thứ Tư.
    fn at(day: i8, h: i8, m: i8, s: i8) -> Now {
        let local = date(2026, 12, day).at(h, m, s, 0);
        let ms = millis_between(date(2026, 1, 1).at(0, 0, 0, 0), local);
        Now { ms, local }
    }

    fn labels(e: &Engine) -> Vec<&str> {
        e.ringing.iter().map(|r| r.label.as_str()).collect()
    }

    fn tone(name: &str) -> AlarmSound {
        AlarmSound { tone: name.into(), volume: 50 }
    }

    fn sounding(e: &Engine, now: Now) -> bool {
        e.sound(now, &tone("chime")).is_some()
    }

    #[test]
    fn each_alarm_keeps_its_own_sound_through_snooze() {
        let mut e = Engine::default();
        let now = at(23, 8, 0, 0);
        for (label, sound) in [("Im", Some(tone("off"))), ("Gà", Some(tone("file:gà.mp3")))] {
            let alarm = Alarm::new(8, 0, ONCE, label, at(23, 7, 0, 0));
            e.alarms.push(Alarm { sound, ..alarm });
        }
        e.tick(now);
        assert_eq!(e.sound(now, &tone("chime")), Some(tone("file:gà.mp3")));
        e.snooze(now);
        assert_eq!(e.sound(now, &tone("chime")), None);
        let later = at(23, 8, 5, 0);
        e = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        e.tick(later);
        assert_eq!(e.sound(later, &tone("chime")), Some(tone("file:gà.mp3")));
        e.ringing.truncate(1);
        assert_eq!(e.sound(later, &tone("chime")), None);
        e.ringing[0].sound = None;
        assert_eq!(e.sound(later, &tone("pulse")), Some(tone("pulse")));
    }

    #[test]
    fn until_text_rounds_up_and_skips_zero_units() {
        let text = |a: Now, b: Now| until_text(a.local, b.local);
        assert_eq!(text(at(23, 7, 0, 30), at(23, 7, 1, 0)), "Reo sau 1 phút");
        assert_eq!(text(at(23, 7, 0, 0), at(24, 9, 0, 0)), "Reo sau 1 ngày 2 giờ");
    }

    const ONCE: [bool; 7] = [false; 7];

    #[test]
    fn one_shot_alarm_past_today_goes_to_tomorrow_then_turns_off() {
        let mut e = Engine::default();
        e.alarms.push(Alarm::new(0, 5, ONCE, "", at(23, 23, 50, 0)));
        assert!(!e.tick(at(23, 23, 59, 59)));
        assert!(e.tick(at(24, 0, 5, 0)));
        assert_eq!(labels(&e), ["Báo thức"]);
        assert_eq!(e.alarms[0].next, None);
    }

    #[test]
    fn skipped_alarms_stay_silent_and_keep_their_schedule() {
        let mut e = Engine::default();
        e.alarms.push(Alarm::new(7, 0, [true; 7], "Dậy", at(23, 6, 0, 0)));
        e.alarms.push(Alarm::new(7, 0, ONCE, "Họp", at(23, 6, 0, 0)));
        assert!(!e.skip_alarms(at(23, 6, 30, 0)));
        assert!(e.skip_alarms(at(23, 7, 0, 0)));
        assert!(!e.tick(at(23, 7, 0, 1)));
        assert_eq!(e.alarms[0].next, Some(at(24, 7, 0, 0).local));
        assert_eq!(e.alarms[1].next, None);
        assert!(e.tick(at(24, 7, 0, 0)));
        assert!(e.skip_alarms(at(24, 7, 0, 1)));
        assert!(e.ringing.is_empty() && e.missed.is_empty());
    }

    #[test]
    fn weekly_alarm_picks_next_selected_day() {
        let mut days = ONCE;
        days[0] = true; // thứ Hai
        days[2] = true; // thứ Tư
        let mut e = Engine::default();
        e.alarms.push(Alarm::new(7, 0, days, "Dậy", at(23, 6, 0, 0)));
        assert_eq!(e.alarms[0].next, Some(at(23, 7, 0, 0).local));
        assert!(e.tick(at(23, 7, 0, 0)));
        assert_eq!(e.alarms[0].next, Some(at(28, 7, 0, 0).local));
        assert!(!e.tick(at(23, 7, 0, 1)));
    }

    #[test]
    fn alarm_for_same_weekday_waits_a_full_week() {
        let mut days = ONCE;
        days[2] = true;
        let a = Alarm::new(7, 0, days, "", at(23, 7, 0, 0));
        assert_eq!(a.next, Some(at(30, 7, 0, 0).local));
    }

    #[test]
    fn countdown_pauses_and_resumes_without_drift() {
        let old = Timer::Running { end: at(23, 8, 0, 10).ms, total: 10_000 };
        let c = old.into_countdown("Trà", at(23, 8, 0, 0)).unwrap();
        let mut e = Engine { countdowns: vec![c], ..Default::default() };
        e.countdowns[0].toggle_pause(at(23, 8, 0, 4));
        let later = at(23, 9, 0, 0);
        assert!(!e.tick(later));
        assert_eq!(e.countdowns[0].left(later), 6_000);
        assert!((e.countdowns[0].fraction(later) - 0.6).abs() < 1e-6);
        e = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        e.countdowns[0].toggle_pause(later);
        assert!((e.countdowns[0].fraction(later) - 0.6).abs() < 1e-6);
        assert!(!e.tick(at(23, 9, 0, 5)));
        assert!(e.tick(at(23, 9, 0, 6)));
        assert_eq!(e.countdowns[0].phase, Phase::Done);

        let paused = Timer::Paused { left: 42_000, total: 60_000 };
        assert_eq!(paused.into_countdown("", later).unwrap().left(at(23, 10, 0, 0)), 42_000);
    }

    #[test]
    fn snooze_rings_again() {
        let mut e = Engine::default();
        e.alarms.push(Alarm::new(8, 0, ONCE, "Họp", at(23, 7, 0, 0)));
        e.tick(at(23, 8, 0, 1));
        e.snooze(at(23, 8, 0, 1));
        assert!(e.ringing.is_empty());
        assert!(!e.tick(at(23, 8, 5, 0)));
        assert!(e.tick(at(23, 8, 5, 1)));
        assert_eq!(e.ringing.len(), 1);
    }

    #[test]
    fn late_events_ring_within_ten_minutes_else_are_missed() {
        for (minute, rings) in [(9, true), (11, false)] {
            let mut e = Engine::default();
            e.alarms.push(Alarm::new(8, 0, ONCE, "Họp", at(23, 7, 0, 0)));
            assert!(e.tick(at(23, 8, minute, 0)));
            assert_eq!(e.ringing.len(), usize::from(rings));
            assert_eq!(e.missed.len(), usize::from(!rings));
        }
    }

    #[test]
    fn unattended_ring_stops_and_is_recorded() {
        let mut e = Engine::default();
        e.alarms.push(Alarm::new(8, 0, ONCE, "Họp", at(23, 7, 0, 0)));
        e.tick(at(23, 8, 0, 1));
        assert!(!e.tick(at(23, 8, 5, 0)));
        assert!(e.tick(at(23, 8, 5, 1)));
        assert!(e.ringing.is_empty());
        assert_eq!(e.missed, ["Họp"]);
    }

    #[test]
    fn running_state_survives_restart() {
        let mut e = Engine::default();
        e.stopwatch.toggle(at(23, 8, 0, 0).ms);
        e.alarms.push(Alarm::new(9, 0, ONCE, "A", at(23, 8, 0, 0)));
        let json = serde_json::to_string(&e).unwrap();
        let mut back: Engine = serde_json::from_str(&json).unwrap();
        assert_eq!(back, e);
        assert_eq!(back.stopwatch.elapsed(at(23, 8, 0, 30).ms), 30_000);
        assert!(back.tick(at(23, 9, 0, 0)));
    }

    #[test]
    fn countdown_fires_once_at_target() {
        let countdown = Countdown {
            phase: Phase::Running,
            name: "Giáng sinh".into(),
            start: at(23, 0, 0, 0).local,
            target: at(25, 0, 0, 0).local,
        };
        let mut e = Engine { countdowns: vec![countdown], ..Default::default() };
        let half = at(24, 0, 0, 0);
        assert!((e.countdowns[0].fraction(half) - 0.5).abs() < 1e-6);
        assert_eq!(duration_text(e.countdowns[0].left(half)), "24:00:00");
        assert!(e.tick(at(25, 0, 0, 0)));
        assert!(sounding(&e, at(25, 0, 0, 0)));
        assert!(!e.tick(at(25, 0, 0, 1)));
        assert_eq!(e.countdowns[0].phase, Phase::Done);
        e.countdowns[0].start_again(at(25, 1, 0, 0));
        assert_eq!(e.countdowns[0].target, at(27, 1, 0, 0).local);
        assert!(!sounding(&e, at(25, 1, 0, 1)));
    }

    #[test]
    fn multiple_events_keep_names_and_restart_independently() {
        let start = at(23, 10, 0, 0);
        let c = Countdown {
            name: "Trà".into(),
            start: start.local,
            target: at(23, 10, 0, 5).local,
            phase: Phase::Running,
        };
        let mut saved = serde_json::to_value(&c).unwrap();
        saved.as_object_mut().unwrap().remove("phase");
        let mut e: Engine = serde_json::from_value(serde_json::json!({"countdown":saved})).unwrap();
        e.countdowns.push(Countdown {
            name: "Nghỉ".into(),
            target: at(23, 10, 0, 10).local,
            ..c.clone()
        });
        e.countdowns.push(Countdown { phase: Phase::Ready, ..c });
        let now = at(23, 10, 0, 6);
        assert!(e.tick(now));
        assert_eq!(e.countdowns[0].name, "Trà");
        assert_eq!(e.countdowns[0].phase, Phase::Done);
        assert_eq!(e.countdowns[1].left(now), 4000);
        assert_eq!(e.countdowns[2].left(now), 5000);
        assert!(sounding(&e, now));
        e.countdowns[0].start_again(now);
        assert_eq!(e.countdowns[0].left(now), 5000);
        assert!(!sounding(&e, now));
        assert_eq!(e, serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap());
    }
    #[test]
    fn formats_round_up() {
        assert_eq!(duration_text(1), "00:00:01");
        assert_eq!(duration_text(299_001), "00:05:00");
        assert_eq!(duration_text(3_661_000), "01:01:01");
    }
}
