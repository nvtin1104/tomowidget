//! Tư thế của từng con vật theo trạng thái đồng hồ, vị trí chuột và lần chạm gần nhất.

use super::{Eyes, Mood, Pose};
use eframe::egui::Vec2;
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Part {
    Face,
    Ear(usize),
    Tail,
}

#[derive(Default, Clone, Copy)]
pub(super) struct Hover {
    pub amount: f32,
    ear: [f32; 2],
    tail: f32,
}

impl Hover {
    pub fn follow(&mut self, over: Option<Part>, ease: f32) {
        let approach = |x: &mut f32, on| {
            let target = if on { 1. } else { 0. };
            *x += (target - *x) * ease;
        };
        approach(&mut self.amount, over.is_some());
        for (i, ear) in self.ear.iter_mut().enumerate() {
            approach(ear, over == Some(Part::Ear(i)));
        }
        approach(&mut self.tail, over == Some(Part::Tail));
    }
}

#[derive(Clone, Copy)]
pub(super) struct Tap {
    pub part: Part,
    pub t: f32,
}

impl Tap {
    pub fn at(kind: &str, part: Part, seconds: f32) -> Option<Self> {
        let duration = match (kind, part) {
            (_, Part::Face) => 0.85,
            ("dog", Part::Tail) => 1.15,
            ("rabbit", _) => 1.,
            ("bear", _) => 1.32,
            _ => 0.82,
        };
        (seconds < duration).then_some(Self { part, t: seconds / duration })
    }
}

/// Một nhịp đi rồi về. Tốc độ ở hai đầu bằng 0.
fn pulse(t: f32, start: f32, length: f32) -> f32 {
    let u = (t - start) / length;
    if (0.0..1.0).contains(&u) { (PI * u).sin().powi(2) } else { 0. }
}

pub(super) struct Animation {
    pub pose: Pose,
    pub eyes: [Eyes; 2],
    pub look: Vec2,
    pub expression: f32,
    pub yawn: f32,
    pub moving: bool,
}

const SLEEP_AFTER: f64 = 30.;

/// Chuyển dần từ 0 sang 1, vận tốc bằng 0 ở hai đầu.
fn rise(t: f32, from: f32, to: f32) -> f32 {
    let u = ((t - from) / (to - from)).clamp(0., 1.);
    u * u * (3. - 2. * u)
}

#[derive(Clone, Copy)]
struct Wake {
    start: f64,
    strength: f32,
    first: usize,
}

impl Wake {
    fn duration(kind: &str) -> f32 {
        match kind {
            "cat" => 1.9,
            "dog" => 1.5,
            "rabbit" => 1.2,
            _ => 2.5,
        }
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Rest {
    last_active: f64,
    waking: Option<Wake>,
}

impl Rest {
    pub fn new(now: f64) -> Self {
        Self { last_active: now, waking: None }
    }

    pub fn attentive(self, now: f64) -> bool {
        now - self.last_active < 4.
    }

    fn depth(self, now: f64) -> f32 {
        rise((now - self.last_active - SLEEP_AFTER) as f32, 0., 1.5)
    }

    pub fn touch(&mut self, now: f64, from_right: bool) {
        let strength = self.depth(now);
        if strength > 0. {
            // Chốt bên được chạm đầu tiên. Rê qua lại không đổi bên hay bắt đầu lại.
            self.waking = Some(Wake { start: now, strength, first: usize::from(from_right) });
        }
        self.last_active = now;
    }

    /// Chữ Z tan ngay khi bắt đầu cựa mình. Chỉ ở cuối động tác con vật mới
    /// trở lại hoàn toàn với nhịp đồng hồ và cử động theo chuột.
    pub fn apply(self, kind: &str, now: f64, anim: &mut Animation) -> f32 {
        let duration = Wake::duration(kind);
        let waking = self.waking.filter(|w| now - w.start < f64::from(duration));
        let depth = self.depth(now);
        if waking.is_none() && depth == 0. {
            return 0.;
        }
        let mut rest = Animation::sleeping(kind, now);
        let (amount, z) = if let Some(wake) = waking {
            let age = (now - wake.start) as f32;
            let t = age / duration;
            rest.stir(kind, t, wake.first, anim.look);
            let z = wake.strength * (1. - rise(age, 0., 0.32));
            (wake.strength * (1. - rise(t, 0.76, 1.)), z)
        } else {
            (depth, depth)
        };

        let blend = |a: f32, b: f32| a + (b - a) * amount;
        for (i, eye) in anim.eyes.iter_mut().enumerate() {
            anim.pose.ears[i] = blend(anim.pose.ears[i], rest.pose.ears[i]);
            if let Eyes::Open(size) = *eye {
                let lid = match rest.eyes[i] {
                    Eyes::Open(height) => height,
                    _ => 0.,
                };
                let height = blend(size, lid);
                *eye = if height < 0.1 { Eyes::Closed } else { Eyes::Open(height) };
            }
        }
        anim.pose.wag = blend(anim.pose.wag, rest.pose.wag);
        anim.pose.tip = blend(anim.pose.tip, rest.pose.tip);
        anim.pose.flex = blend(anim.pose.flex, rest.pose.flex);
        anim.look += (rest.look - anim.look) * amount;
        anim.expression = blend(anim.expression, rest.expression);
        anim.yawn = blend(anim.yawn, rest.yawn);
        anim.moving = z < 1.;
        anim.limit();
        z
    }
}

impl Animation {
    fn sleeping(kind: &str, now: f64) -> Self {
        let (period, ears, wag, tip, flex) = match kind {
            "cat" => (3.6, [0.8, 0.68], 0.25, -0.8, 0.),
            "dog" => (2.9, [-0.18, -0.18], 0.83, 0.94, 0.),
            "rabbit" => (2.4, [0.9, 0.74], 0.65, 0., 0.),
            _ => (4.4, [0.85, 0.85], 0.48, 0., 0.86),
        };
        let breath = (now as f32 * TAU / period).sin();
        let pose = Pose {
            ears: ears.map(|e| e + 0.1 * breath),
            wag: wag + 0.08 * breath,
            tip: tip + 0.05 * breath,
            flex,
        };
        Self {
            pose,
            eyes: [Eyes::Closed; 2],
            look: Vec2::ZERO,
            expression: 0.,
            yawn: 0.,
            moving: false,
        }
    }

    /// Từ tư thế đang ngủ, mở mắt và hướng về con trỏ theo nhịp riêng của từng loài.
    fn stir(&mut self, kind: &str, t: f32, first: usize, target: Vec2) {
        let pose = &mut self.pose;
        let mut lids = [0.; 2];
        let other = 1 - first;
        let up = |a, b| rise(t, a, b);
        let beat = |a, length| pulse(t, a, length);
        match kind {
            "cat" => {
                // Hé một mắt nhìn người đánh thức, chớp chậm rồi duỗi đuôi.
                let blink = 1. - beat(0.35, 0.22);
                let stretch = up(0.47, 0.76);
                lids[first] = 0.52 * up(0.04, 0.25) * blink + 0.48 * stretch;
                lids[other] = 0.33 * up(0.21, 0.38) * blink + 0.67 * stretch;
                pose.ears[first] -= 0.68 * up(0.06, 0.31) - 0.4 * beat(0.31, 0.13);
                pose.ears[other] -= 0.64 * stretch;
                pose.tip += 1.35 * beat(0.27, 0.63);
                pose.flex = beat(0.38, 0.58);
                self.expression = up(0.28, 0.7);
                self.look = target * (0.4 * up(0.11, 0.36) + 0.6 * stretch);
            }
            "dog" => {
                // Mắt còn díp, lắc đầu hai nhịp, tai vỗ lệch pha rồi mới vẫy đuôi.
                let shake = beat(0.18, 0.53);
                let phase = (t - 0.18) * TAU * 3.8;
                let alert = up(0.51, 0.74);
                lids = [0.44 * up(0.04, 0.22) * (1. - shake) + 0.62 * alert; 2];
                for (ear, s) in pose.ears.iter_mut().zip([phase.sin(), -phase.sin()]) {
                    *ear += (0.45 + 0.57 * s - *ear) * shake + 0.38 * alert;
                }
                let wag = up(0.28, 0.72);
                pose.wag += (phase.sin() - pose.wag) * wag;
                pose.tip += ((phase - 0.75).sin() - pose.tip) * wag;
                self.expression = up(0.48, 0.76);
                self.look =
                    target * alert + Vec2::new(0.95 * shake * phase.sin(), 0.42 * beat(0.02, 0.37));
            }
            "rabbit" => {
                // Tai gần chuột dựng trước, mũi khịt khịt, chớp mắt rồi nhún đuôi.
                pose.ears[first] -= 0.86 * up(0.02, 0.28) - 0.28 * beat(0.27, 0.17);
                pose.ears[other] -= 0.82 * up(0.25, 0.51);
                let hop = beat(0.48, 0.35);
                let alert = up(0.39, 0.63);
                lids =
                    [0.43 * up(0.1, 0.28) * (1. - beat(0.27, 0.19)) + 0.57 * alert + 0.22 * hop; 2];
                pose.wag -= 1.5 * hop;
                pose.flex = hop;
                self.expression = up(0.06, 0.28);
                self.look = target * alert - Vec2::Y * (0.62 * hop);
            }
            _ => {
                // Gấu ngáp dài, gật gù thêm một lần rồi từ từ thả đuôi.
                self.yawn = beat(0.13, 0.51);
                let nod = beat(0.52, 0.24);
                let alert = up(0.57, 0.86);
                lids = [0.36 * up(0.04, 0.22) * (1. - self.yawn) * (1. - nod) + 0.65 * alert; 2];
                pose.ears = pose.ears.map(|e| e - 0.52 * self.yawn + 0.19 * nod - 0.64 * alert);
                pose.flex *= 1. - alert;
                pose.wag -= 0.9 * beat(0.61, 0.36);
                self.expression = up(0.06, 0.25);
                self.look = target * alert + Vec2::Y * (0.85 * nod - 0.42 * self.yawn);
            }
        }
        self.eyes = lids.map(Eyes::Open);
    }

    /// Mỗi loài có nhịp nghỉ riêng. Các cử động ngắn có khoảng lặng giữa hai lượt.
    fn idle(kind: &str, time: f32, look: Vec2) -> Self {
        let mut pose = Pose::default();
        let (blink, expression) = match kind {
            "cat" => {
                // Liếc tai từng bên, ve vẩy chóp đuôi rồi chớp mắt thật chậm.
                let t = time % 6.4;
                pose.ears = [
                    0.68 * pulse(t, 0.6, 0.38) + 0.42 * pulse(t, 1., 0.29),
                    0.58 * pulse(t, 4.1, 0.52),
                ];
                pose.wag = 0.35 * (time * 1.35).sin();
                pose.tip = 0.62 * (time * 1.35 - 0.85).sin() + 0.35 * pulse(t, 1.1, 0.55);
                pose.flex = 0.48 * pulse(t, 0.8, 2.5);
                (pulse(t, 2.8, 1.04), 0.8 * pulse(t, 0.45, 1.12))
            }
            "dog" => {
                // Vẫy đuôi thành từng đợt, tai vỗ nối nhau, thỉnh thoảng thè lưỡi.
                let t = time % 4.8;
                let burst = pulse(t, 0.35, 2.35);
                pose.ears = [0.68 * pulse(t, 0.65, 0.68), 0.7 * pulse(t, 0.93, 0.68)];
                let wag = |delay: f32| {
                    0.22 * (time * 2.8 - delay).sin() + 0.7 * burst * (t * 12. - delay).sin()
                };
                pose.wag = wag(0.);
                pose.tip = wag(0.65);
                (pulse(t, 3.4, 0.24), burst)
            }
            "rabbit" => {
                // Dỏng từng tai nghe ngóng, chun mũi và nhún đuôi hai nhịp.
                let t = time % 5.2;
                let hop = pulse(t, 2., 0.35) + 0.75 * pulse(t, 2.43, 0.35);
                pose.ears = [
                    0.5 * pulse(t, 0.35, 1.3) + 0.25 * hop,
                    0.52 * pulse(t, 3.2, 1.15) + 0.16 * hop,
                ];
                pose.wag = -0.68 * hop;
                pose.flex = 0.6 * hop;
                (pulse(t, 4.5, 0.28), pulse(t, 1.45, 1.86))
            }
            _ => {
                // Gấu thở chậm, gật gù rồi ngáp.
                let t = time % 7.;
                let breath = 0.5 - 0.5 * (t * TAU / 3.5).cos();
                let yawn = pulse(t, 2.2, 2.8);
                pose.ears = [0.33 * breath + 0.55 * yawn, 0.26 * breath + 0.65 * yawn];
                pose.wag = 0.8 * breath - 0.4;
                pose.flex = 0.38 * yawn;
                (yawn, yawn)
            }
        };
        Self {
            pose,
            eyes: [Eyes::Open(1. - blink); 2],
            look,
            expression,
            yawn: if kind == "bear" { expression } else { 0. },
            moving: blink > 0. || expression > 0. || pose.ears.iter().any(|&e| e > 0.),
        }
    }

    pub fn at(kind: &str, time: f32, mood: Mood, hover: Hover, look: Vec2) -> Self {
        let mut anim = Self::idle(kind, time, look);
        let h = hover.amount;
        let side = (look.x * 1.8).clamp(-1., 1.);
        let beat = match mood {
            Mood::Ringing => 1.,
            Mood::Running => 0.38,
            _ => 0.,
        };
        let pose = &mut anim.pose;
        anim.expression *= 1. - beat;
        anim.yawn *= (1. - h) * (1. - beat);
        if let Eyes::Open(size) = anim.eyes[0] {
            anim.eyes = [Eyes::Open(size + (1. - size) * h); 2];
        }
        if mood == Mood::Ringing {
            anim.eyes = [Eyes::Happy; 2];
        } else if mood == Mood::Paused {
            // Đồng hồ tạm dừng vẫn có thể thức và đáp lại con trỏ.
            anim.eyes = [Eyes::Open(0.55 + 0.45 * h); 2];
            pose.ears = pose.ears.map(|e| 0.36 + 0.25 * e);
            pose.wag *= 0.25;
            pose.tip *= 0.25;
        }

        // Chuyển dần từ cử động lúc nghỉ sang phản ứng ở chỗ được vuốt.
        for (i, ear) in pose.ears.iter_mut().enumerate() {
            let sign = if i == 0 { -1. } else { 1. };
            *ear *= (1. - h) * (1. - beat);
            *ear += beat * (0.22 + 0.32 * (time * 9. + sign).sin());
            let near = hover.ear[i];
            *ear += match kind {
                "cat" => h * (0.16 + 0.4 * side * sign) + near * (0.2 + 0.18 * (time * 15.).sin()),
                "dog" => h * (0.36 + 0.34 * sign * (time * 9.).sin()) + 0.28 * near,
                "rabbit" => h * (0.2 + 0.19 * (time * 5. + sign).sin()) + 0.36 * near,
                _ => h * (0.3 + 0.22 * (time * 3.).sin()) + 0.38 * near,
            };
        }
        let (speed, amplitude, flex) = match kind {
            "cat" => (4.6, 0.7, 0.22 * h + 0.48 * hover.tail),
            "dog" => (14., 0.74 + 0.24 * hover.tail, 0.),
            "rabbit" => (11., 0.5, (0.24 * h + 0.46 * hover.tail) * pulse(time % 0.65, 0., 0.4)),
            _ => {
                if let Eyes::Open(open) = anim.eyes[0] {
                    anim.eyes =
                        [Eyes::Open(open * (1. - h * (0.36 + 0.18 * (time * 3.).sin()))); 2];
                }
                (3., 0.85, 0.58 * hover.tail)
            }
        };
        let sway = |base: f32, delay: f32| {
            let fast = (time * if kind == "dog" { 15. } else { 9. } - delay).sin();
            let rest = base * (1. - beat) + beat * fast;
            rest * (1. - h) + h * amplitude * (time * speed - delay).sin()
        };
        pose.wag = sway(pose.wag, 0.);
        pose.tip = sway(pose.tip, 0.72);
        pose.flex = pose.flex * (1. - h) + flex;
        anim.expression = anim.expression.max(h);
        anim.moving |= h > 0.01 || beat > 0.;
        anim.limit();
        anim
    }

    fn limit(&mut self) {
        // Giữ các chóp tai và đuôi trong khoảng chừa sẵn, kể cả lúc vừa rê vừa bấm.
        let pose = &mut self.pose;
        pose.ears = pose.ears.map(|e| e.clamp(-0.3, 1.));
        pose.wag = pose.wag.clamp(-1., 1.);
        pose.tip = pose.tip.clamp(-1., 1.);
        pose.flex = pose.flex.clamp(0., 1.);
    }

    /// Phản ứng bấm được vẽ sau tư thế thức dậy, kể cả khi mắt còn lim dim.
    pub fn react(&mut self, kind: &str, Tap { part, t }: Tap) {
        self.moving = true;
        self.yawn = 0.;
        let ease = (t * 9.).min(1.) * ((1. - t) * 4.).min(1.);
        self.expression = self.expression.max(ease);
        let swing = |cycles: f32| (TAU * cycles * t).sin() * ease;
        let smile = if t < 0.78 { [Eyes::Happy; 2] } else { self.eyes };
        match (kind, part) {
            // Mèo giật riêng tai bị chạm hai lần, hoặc duỗi chóp đuôi và ngoái nhìn.
            ("cat", Part::Ear(i)) => {
                self.pose.ears[i] += 0.96 * pulse(t, 0., 0.31) + 0.65 * pulse(t, 0.32, 0.29);
                self.pose.ears[1 - i] -= 0.3 * pulse(t, 0., 0.6);
                if t < 0.62 {
                    self.eyes[i] = Eyes::Happy;
                }
                self.pose.tip += 0.5 * swing(1.5);
            }
            ("cat", Part::Tail) => {
                self.pose.flex += pulse(t, 0., 0.72);
                self.pose.wag -= 0.72 * swing(1.5);
                self.pose.tip += swing(2.);
                self.pose.ears[1] += pulse(t, 0., 0.36);
                self.look.x += (1. - self.look.x) * ease;
                if t < 0.48 {
                    self.eyes = [Eyes::Open(1.32); 2];
                }
            }
            // Tai chó vỗ nối tiếp nhau. Chạm đuôi thì vẫy nhanh, gốc dẫn trước ngọn.
            ("dog", Part::Ear(i)) => {
                self.pose.ears[i] += pulse(t, 0., 0.4) + 0.62 * pulse(t, 0.43, 0.4);
                self.pose.ears[1 - i] += 0.66 * pulse(t, 0.22, 0.45);
                self.pose.tip += 0.55 * swing(2.);
                self.eyes = smile;
            }
            ("dog", Part::Tail) => {
                self.pose.wag = self.pose.wag * (1. - ease) + swing(4.5);
                self.pose.tip = self.pose.tip * (1. - ease) + ease * (TAU * 4.5 * t - 0.65).sin();
                self.pose.ears = self.pose.ears.map(|e| e + 0.55 * swing(3.));
                self.eyes = smile;
            }
            // Thỏ cụp tai rồi bật lại, chạm đuôi thì nảy hai nhịp.
            ("rabbit", Part::Ear(i)) => {
                self.pose.ears[i] += pulse(t, 0., 0.55) - 0.38 * pulse(t, 0.55, 0.24);
                self.pose.ears[1 - i] += 0.58 * pulse(t, 0.29, 0.46);
                if t < 0.36 {
                    self.eyes = [Eyes::Closed; 2];
                }
            }
            ("rabbit", Part::Tail) => {
                let hop = pulse(t, 0., 0.39) + 0.82 * pulse(t, 0.43, 0.39);
                self.pose.flex += hop;
                self.pose.wag -= hop;
                self.pose.ears = self
                    .pose
                    .ears
                    .map(|e| e + 0.75 * (pulse(t, 0.18, 0.25) + pulse(t, 0.61, 0.25)));
                self.look.y -= hop;
                self.eyes = smile;
            }
            // Gấu ngủ gật khi vuốt tai, rụt đuôi rồi mở to mắt khi bị chạm phía sau.
            ("bear", Part::Ear(i)) => {
                self.pose.ears[i] += 0.8 * pulse(t, 0., 0.83);
                self.pose.ears[1 - i] += 0.38 * pulse(t, 0.2, 0.79);
                if t < 0.8 {
                    self.eyes = [Eyes::Closed; 2];
                }
            }
            ("bear", Part::Tail) => {
                self.pose.flex += pulse(t, 0., 0.55);
                self.pose.wag += 0.84 * swing(1.5);
                self.pose.ears =
                    self.pose.ears.map(|e| e + pulse(t, 0., 0.24) - 0.6 * pulse(t, 0.23, 0.47));
                if t < 0.65 {
                    self.eyes = [Eyes::Open(1.37); 2];
                }
            }
            _ => {
                let pet = (1. - t) * (PI * t * 4.).sin();
                self.pose.ears = self.pose.ears.map(|e| e + 0.96 * pet);
                self.pose.wag += 0.55 * pet;
                self.pose.tip += 0.55 * pet;
                self.eyes = smile;
            }
        }
        self.limit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interactive(kind: &str, hover: Hover, tap: Option<Tap>) -> Animation {
        let mut anim = Animation::at(kind, 1., Mood::Idle, hover, Vec2::ZERO);
        if let Some(tap) = tap {
            anim.react(kind, tap);
        }
        anim
    }

    #[test]
    fn idle_gestures_have_distinct_rhythms() {
        let idle = |kind, time| Animation::at(kind, time, Mood::Idle, Hover::default(), Vec2::ZERO);
        let cat = idle("cat", 0.79);
        assert!(cat.pose.ears[0] > 0.6 && cat.pose.ears[1] == 0.);
        assert!(matches!(idle("cat", 3.32).eyes[0], Eyes::Open(x) if x < 0.01));
        assert!(idle("dog", 1.5).expression > 0.95);
        assert!(idle("dog", 1.5).pose.wag * idle("dog", 1.75).pose.wag < 0.);
        let hop = |t| idle("rabbit", t).pose.flex;
        assert!(hop(2.17) > 0.55 && hop(2.4) == 0. && hop(2.6) > 0.4);
        assert!(idle("bear", 3.6).yawn > 0.95);
        assert_eq!(idle("bear", 5.2).yawn, 0.);
    }

    #[test]
    fn sleep_and_wake_blend_smoothly_even_when_interrupted() {
        let mut rest = Rest::new(100.);
        assert_eq!(rest.depth(130.), 0.);
        assert_eq!(rest.depth(130.75), 0.5);
        let at = |kind, state: Rest, now: f64| {
            let mut anim =
                Animation::at(kind, now as f32, Mood::Running, Hover::default(), Vec2::X);
            let z = state.apply(kind, now, &mut anim);
            (anim, z)
        };
        let (before, _) = at("cat", rest, 130.75);
        rest.touch(130.75, false);
        let (after, z) = at("cat", rest, 130.75);
        assert_eq!(z, 0.5);
        assert_eq!(after.pose, before.pose);
        assert_eq!(after.eyes, before.eyes);
        rest.touch(130.9, true);
        assert_eq!(at("cat", rest, 131.1).1, 0.);
        assert_eq!(rest.depth(160.85), 0.);
        let mut sleeping = Vec::new();
        for kind in ["cat", "dog", "rabbit", "bear"] {
            let mut state = rest;
            let asleep = at(kind, state, 163.).0;
            assert_eq!(asleep.eyes, [Eyes::Closed; 2]);
            assert_eq!(asleep.look, Vec2::ZERO);
            assert!(!asleep.moving);
            assert!(!sleeping.contains(&asleep.pose));
            sleeping.push(asleep.pose);
            assert_ne!(at(kind, state, 163.5).0.pose.ears, asleep.pose.ears);
            state.touch(163., false);
            assert_eq!(at(kind, state, 163.).0.pose, asleep.pose);
            let d = f64::from(Wake::duration(kind));
            let sleepy = at(kind, state, 163. + 0.22 * d).0;
            assert!(matches!(sleepy.eyes[0], Eyes::Open(size) if size < 0.55), "{kind}");
            assert!(sleepy.moving);
            let awake = at(kind, state, 163. + d).0;
            let normal = at(kind, Rest::new(163.), 163. + d).0;
            assert_eq!(awake.look, Vec2::X);
            assert_eq!(awake.pose, normal.pose);
            assert_eq!(awake.eyes, normal.eyes);
        }
    }

    #[test]
    fn waking_follows_the_first_touch_and_keeps_clicks_responsive() {
        let waking = |kind, t, right| {
            let mut rest = Rest::new(0.);
            rest.touch(35., right);
            // Đi qua bên kia không được làm mắt hoặc tai đổi bên giữa chừng.
            rest.touch(35.1, !right);
            let mut hover = Hover::default();
            hover.follow(Some(Part::Face), 1.);
            let mut anim = Animation::at(kind, 1., Mood::Idle, hover, Vec2::ZERO);
            rest.apply(kind, 35. + t * f64::from(Wake::duration(kind)), &mut anim);
            anim
        };
        for side in 0..2 {
            let mut cat = waking("cat", 0.23, side == 1);
            assert!(matches!(cat.eyes[side], Eyes::Open(h) if h < 0.55));
            assert_eq!(cat.eyes[1 - side], Eyes::Closed);
            cat.react("cat", Tap { part: Part::Ear(side), t: 0.15 });
            assert_eq!(cat.eyes[side], Eyes::Happy);
            let rabbit = waking("rabbit", 0.25, side == 1);
            assert!(rabbit.pose.ears[side] + 0.5 < rabbit.pose.ears[1 - side]);
        }
        assert_eq!(waking("cat", 0.46, false).eyes, [Eyes::Closed; 2]);
        assert!(waking("cat", 0.67, false).pose.flex > 0.95);
        let dog = waking("dog", 0.37, true);
        assert!((dog.pose.ears[1] - dog.pose.ears[0]).abs() > 0.6);
        assert!(dog.look.x * waking("dog", 0.5, true).look.x < 0.);
        assert!(waking("rabbit", 0.65, false).pose.flex > 0.95);
        let bear = waking("bear", 0.38, false);
        assert!(bear.yawn > 0.95);
        assert_eq!(bear.eyes, [Eyes::Closed; 2]);
        assert!(waking("bear", 0.64, false).look.y > 0.8);
    }

    #[test]
    fn each_animal_tracks_the_touched_side_and_has_a_distinct_tail_response() {
        let mut hovered = Vec::new();
        let mut tails = Vec::new();
        for kind in ["cat", "dog", "rabbit", "bear"] {
            let pose = |hover, tap| interactive(kind, hover, tap).pose;
            let rest = pose(Hover::default(), None);
            let mut h = Hover::default();
            h.follow(Some(Part::Face), 1.);
            let attentive = pose(h, None);
            assert_ne!(attentive, rest);
            assert!(!hovered.contains(&attentive));
            hovered.push(attentive);
            for i in 0..2 {
                let side = Part::Ear(i);
                let mut h = Hover::default();
                h.follow(Some(side), 1.);
                assert!(pose(h, None).ears[i] > attentive.ears[i], "{kind}");
                let bent = pose(Hover::default(), Some(Tap { part: side, t: 0.2 }));
                assert!(bent.ears[i] > bent.ears[1 - i], "{kind}");
            }
            let tap = Some(Tap { part: Part::Tail, t: 0.2 });
            let tail = pose(Hover::default(), tap);
            assert_ne!(tail, rest);
            assert!(!tails.contains(&tail));
            tails.push(tail);
            assert_eq!(pose(Hover::default(), Tap::at(kind, Part::Tail, 1.4)), rest);
        }
    }

    #[test]
    fn a_cat_winks_and_a_bear_dozes_then_startles() {
        let react = |kind, part| {
            let tap = Some(Tap { part, t: 0.3 });
            interactive(kind, Hover::default(), tap)
        };
        assert_eq!(react("cat", Part::Ear(1)).eyes, [Eyes::Open(1.), Eyes::Happy]);
        assert_eq!(react("bear", Part::Ear(0)).eyes, [Eyes::Closed; 2]);
        assert!(matches!(react("bear", Part::Tail).eyes[0], Eyes::Open(n) if n > 1.));
        let hop = |t| {
            let tap = Some(Tap { part: Part::Tail, t });
            interactive("rabbit", Hover::default(), tap).pose.flex
        };
        assert!(hop(0.2) > 0.9 && hop(0.41) == 0. && hop(0.62) > 0.75);
    }
}
