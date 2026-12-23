//! Âm báo được tổng hợp tại chỗ, phát lặp cho tới khi bị tắt.

use crate::widget::Sound;
use rodio::buffer::SamplesBuffer;
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use std::f32::consts::TAU;
use std::num::NonZero;

const RATE: u32 = 44_100;

#[derive(Default)]
pub struct Speaker {
    playing: Option<(Sound, Option<(Player, MixerDeviceSink)>)>,
}

impl Speaker {
    /// Chỉ mở thiết bị âm thanh khi thực sự cần kêu.
    pub fn set(&mut self, want: Option<Sound>) {
        if self.playing.as_ref().map(|(s, _)| s) == want.as_ref() {
            return;
        }
        self.playing = want.map(|sound| {
            let output = open(&sound);
            (sound, output)
        });
    }
}

fn open(sound: &Sound) -> Option<(Player, MixerDeviceSink)> {
    let mut device = DeviceSinkBuilder::open_default_sink()
        .inspect_err(|e| eprintln!("không mở được loa: {e}"))
        .ok()?;
    device.log_on_drop(false);
    let player = Player::connect_new(device.mixer());
    player.set_volume(sound.volume);
    let mono = NonZero::new(1)?;
    let rate = NonZero::new(RATE)?;
    player.append(SamplesBuffer::new(mono, rate, samples(&sound.tone)).repeat_infinite());
    Some((player, device))
}

fn samples(tone: &str) -> Vec<f32> {
    // (bắt đầu, tần số, độ tắt dần)
    let (length, notes): (f32, &[(f32, f32, f32)]) = match tone {
        "pulse" => (1.3, &[(0.0, 988.0, 22.0), (0.16, 988.0, 22.0), (0.32, 1319.0, 14.0)]),
        _ => (2.2, &[(0.0, 659.0, 3.2), (0.22, 988.0, 3.0), (0.44, 1319.0, 2.8)]),
    };
    (0..(length * RATE as f32) as u32)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let sum: f32 = notes
                .iter()
                .filter(|(at, ..)| t >= *at)
                .map(|(at, hz, decay)| {
                    let t = t - at;
                    let body = (TAU * hz * t).sin() + 0.25 * (TAU * hz * 2.0 * t).sin();
                    body * (-decay * t).exp() * (t * 200.0).min(1.0)
                })
                .sum();
            // Nhỏ dần ở cuối để vòng lặp không có tiếng "tách".
            sum * 0.3 * ((length - t) * 50.0).min(1.0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn tones_do_not_clip_and_loop_cleanly() {
        for tone in ["chime", "pulse"] {
            let s = super::samples(tone);
            assert!(s.iter().all(|x| x.abs() <= 1.0));
            assert!(s[0].abs() < 0.01 && s[s.len() - 1].abs() < 0.01);
        }
    }
}
