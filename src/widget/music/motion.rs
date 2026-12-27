//! Chuyển động theo nhạc: nhịp, nền trôi và lúc đổi bài. Nhạc dừng thì tất cả trở về hình tĩnh.

use eframe::egui::{Vec2, vec2};
use std::f32::consts::TAU;

/// Số giây chuyển sang bài mới.
pub const CHANGE: f32 = 0.6;
/// Âm trầm nhỏ hơn mức này coi như không có.
const QUIET: f32 = 0.004;
/// Số giây để nền bắt đầu trôi, và để về chỗ cũ khi nhạc dừng.
const SETTLE: f32 = 1.6;
/// Chu kỳ trôi ngang và dọc, theo giây. Lệch nhau để đường đi không lặp lại ngay.
const LAPS: [f32; 2] = [19., 27.];

/// Đi từ 0 đến 1, chậm ở hai đầu.
pub fn smooth(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

/// Nhịp: âm trầm vọt lên so với mức trung bình của vài giây vừa qua.
#[derive(Default)]
pub struct Beat {
    usual: f32,
    /// Từ 0 (yên) đến 1 (vừa có tiếng trống).
    pub level: f32,
}

impl Beat {
    pub fn feel(&mut self, bass: f32, dt: f32) {
        let hit = if bass > QUIET {
            ((bass / self.usual.max(QUIET) - 1.1) / 0.8).clamp(0., 1.)
        } else {
            0.
        };
        self.usual += (bass - self.usual) * (1. - (-dt / 1.2).exp());
        // Nảy lên nhanh, xẹp xuống từ từ.
        let slow = if hit > self.level { 0.03 } else { 0.16 };
        self.level += (hit - self.level) * (1. - (-dt / slow).exp());
        if hit == 0. && self.level < 0.004 {
            self.level = 0.;
        }
    }
}

/// Độ lệch của nền so với hình tĩnh.
#[derive(Clone, Copy, Default)]
pub struct Sway {
    /// Hướng lệch, mỗi chiều từ -1 đến 1.
    pub way: Vec2,
    /// Từ 0 (đứng yên) đến 1 (đang trôi hẳn).
    pub amount: f32,
    /// Nhịp đang đẩy ánh sáng, từ 0 đến 1.
    pub beat: f32,
}

/// Nền trôi chậm khi nhạc phát.
#[derive(Default)]
pub struct Drift {
    amount: f32,
    time: f32,
}

impl Drift {
    /// Trả về `true` khi nền còn đang lệch, tức là cần vẽ tiếp.
    pub fn step(&mut self, on: bool, dt: f32) -> bool {
        let by = dt / SETTLE;
        self.amount = (self.amount + if on { by } else { -by }).clamp(0., 1.);
        self.time = (self.time + dt) % (LAPS[0] * LAPS[1]);
        on || self.amount > 0.
    }

    pub fn sway(&self, beat: f32) -> Sway {
        let [x, y] = LAPS.map(|lap| (TAU * self.time / lap).sin());
        let amount = smooth(self.amount);
        Sway { way: vec2(x, y) * amount, amount, beat }
    }
}

/// Một thứ thay đổi theo bài, còn giữ giá trị cũ trong lúc chuyển.
pub struct Change<T> {
    pub now: Option<T>,
    old: Option<T>,
    /// Số giây từ lần đổi gần nhất.
    pub age: f32,
}

impl<T> Default for Change<T> {
    fn default() -> Self {
        Self { now: None, old: None, age: 0. }
    }
}

impl<T: Clone> Change<T> {
    /// Theo giá trị mới sau `dt` giây. Trả về `true` khi vừa bắt đầu một lần chuyển.
    pub fn follow(
        &mut self,
        new: Option<&T>,
        same: impl Fn(&T, &T) -> bool,
        on: bool,
        dt: f32,
    ) -> bool {
        let started = match (&self.now, new) {
            (Some(a), Some(b)) if same(a, b) => {
                self.age += dt;
                if self.age >= CHANGE || !on {
                    self.old = None;
                }
                return false;
            }
            (Some(_), Some(_)) if on => {
                // App hay báo tên rồi mới báo ca sĩ: đang mờ đi thì cứ mờ tiếp.
                let early = self.old.is_some() && self.age < CHANGE / 2.;
                if !early {
                    self.old = self.now.take();
                }
                !early
            }
            _ => {
                self.old = None;
                self.age = 0.;
                false
            }
        };
        if started {
            self.age = 0.;
        }
        self.now = new.cloned();
        started
    }

    /// Giá trị cũ và phần đã chuyển xong, khi đang chuyển.
    pub fn before(&self) -> Option<(&T, f32)> {
        self.old.as_ref().map(|old| (old, smooth(self.age / CHANGE)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 0.016;

    #[test]
    fn silence_and_steady_sound_have_no_beat() {
        let mut beat = Beat::default();
        for _ in 0..200 {
            beat.feel(0., DT);
            assert_eq!(beat.level, 0.);
        }
        // Tiếng trầm kéo dài chỉ nảy lúc bắt đầu.
        for _ in 0..600 {
            beat.feel(0.2, DT);
        }
        assert_eq!(beat.level, 0.);
    }

    #[test]
    fn a_drum_is_felt_and_then_fades() {
        let mut beat = Beat::default();
        let mut peaks = 0;
        for i in 0..1000 {
            let hit = i % 32 < 4;
            beat.feel(if hit { 0.3 } else { 0.05 }, DT);
            assert!((0. ..=1.).contains(&beat.level));
            // Vài giây đầu còn đang làm quen.
            if i > 300 {
                match i % 32 {
                    3 => peaks += i32::from(beat.level > 0.5),
                    31 => assert!(beat.level < 0.15, "{}", beat.level),
                    _ => {}
                }
            }
        }
        assert!(peaks > 18, "{peaks}");
        for _ in 0..100 {
            beat.feel(0., DT);
        }
        assert_eq!(beat.level, 0.);
    }

    #[test]
    fn the_background_returns_to_its_place() {
        let mut drift = Drift::default();
        let mut last = drift.sway(0.).way;
        for i in 0..4000 {
            assert_eq!(drift.step(i < 3000, DT), i < 3000 || drift.amount > 0.);
            let way = drift.sway(0.).way;
            assert!((way - last).length() < 0.03 && way.abs().max_elem() <= 1.);
            last = way;
        }
        assert_eq!((last, drift.sway(0.).amount), (Vec2::ZERO, 0.));
    }

    #[test]
    fn a_new_song_fades_in_once() {
        let mut change = Change::default();
        let mut step = |new: Option<u8>, on| {
            let started = change.follow(new.as_ref(), |a, b| a == b, on, 0.1);
            (started, change.before().map(|(old, _)| *old))
        };
        // Bài đầu tiên hiện ngay, không có gì để chuyển.
        assert_eq!(step(Some(1), true), (false, None));
        assert_eq!(step(Some(2), true), (true, Some(1)));
        assert_eq!(step(Some(2), true), (false, Some(1)));
        // Đổi tiếp khi chưa được nửa đường thì vẫn mờ đi từ bài 1.
        assert_eq!(step(Some(3), true), (false, Some(1)));
        for _ in 0..4 {
            step(Some(3), true);
        }
        assert_eq!(step(Some(3), true), (false, None));
        assert_eq!(step(Some(4), false), (false, None));
        assert_eq!(step(None, true), (false, None));
    }
}
