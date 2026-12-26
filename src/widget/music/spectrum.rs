//! Âm thanh máy đang phát ra loa, chia thành các dải tần. Mẫu âm chỉ nằm trong bộ nhớ.

use rodio::cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rodio::cpal::{self, FromSample, SampleFormat, SizedSample};
use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, Once, PoisonError};
use std::time::{Duration, Instant};

/// Số mẫu của một lần phân tích, phải là lũy thừa của 2.
const SIZE: usize = 2048;
const IDLE: Duration = Duration::from_secs(3);
const RETRY: Duration = Duration::from_secs(3);
/// Không có âm nào thì Windows ngừng gửi mẫu, nên mẫu cũ hơn mức này coi như im lặng.
const STALE: Duration = Duration::from_millis(150);
const LOW: f32 = 50.;
const HIGH: f32 = 12_000.;

struct Ring {
    samples: [f32; SIZE],
    next: usize,
    rate: f32,
    heard: Option<Instant>,
    wanted: Option<Instant>,
}

static RING: Mutex<Ring> =
    Mutex::new(Ring { samples: [0.; SIZE], next: 0, rate: 48_000., heard: None, wanted: None });

fn ring() -> MutexGuard<'static, Ring> {
    RING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Độ lớn từ 0 đến 1 của `count` dải tần, thấp trước. Gọi hàm này cũng giữ cho việc thu tiếp tục.
pub fn bands(count: usize) -> Vec<f32> {
    static START: Once = Once::new();
    if !cfg!(test) {
        START.call_once(|| {
            std::thread::spawn(work);
        });
    }
    let (samples, rate) = {
        let mut ring = ring();
        ring.wanted = Some(Instant::now());
        if ring.heard.is_none_or(|at| at.elapsed() > STALE) {
            return vec![0.; count];
        }
        let mut samples = ring.samples;
        samples.rotate_left(ring.next);
        (samples, ring.rate)
    };
    analyse(&samples, rate, count)
}

fn work() {
    let mut tap: Option<Tap> = None;
    let broken = Arc::new(AtomicBool::new(false));
    let mut tried: Option<Instant> = None;
    loop {
        std::thread::sleep(Duration::from_millis(200));
        let wanted = ring().wanted.is_some_and(|at| at.elapsed() < IDLE);
        let due = tried.is_none_or(|at| at.elapsed() > RETRY);
        if !wanted || broken.swap(false, Relaxed) || (due && tap.as_ref().is_some_and(Tap::moved)) {
            tap = None;
        }
        if wanted && due {
            tried = Some(Instant::now());
        }
        if wanted && due && tap.is_none() {
            tap = open(&broken).inspect_err(|e| eprintln!("không thu được âm loa: {e}")).ok();
        }
    }
}

/// Luồng đang thu âm của loa.
struct Tap {
    _stream: cpal::Stream,
    /// Máy chủ âm thanh và loa đang thu, để biết khi người dùng đổi loa.
    #[cfg(target_os = "linux")]
    speaker: (cpal::Host, cpal::DeviceId),
}

impl Tap {
    #[cfg(windows)]
    fn moved(&self) -> bool {
        false
    }

    #[cfg(target_os = "linux")]
    fn moved(&self) -> bool {
        let (host, id) = &self.speaker;
        host.default_output_device().and_then(|d| d.id().ok()).is_some_and(|now| now != *id)
    }
}

/// Mở loa mặc định như một nguồn thu; cpal tự bật chế độ loopback của WASAPI.
#[cfg(windows)]
fn open(broken: &Arc<AtomicBool>) -> Result<Tap, cpal::Error> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or_else(|| cpal::Error::new(cpal::ErrorKind::DeviceNotAvailable))?;
    let config = device.default_output_config()?;
    let format = config.sample_format();
    Ok(Tap { _stream: start(&device, config.config(), format, broken)? })
}

/// Thu từ nguồn ".monitor" mà PulseAudio và PipeWire tạo cho mỗi loa. Không có thì báo lỗi chứ
/// không lấy nguồn khác, vì đó có thể là micro.
#[cfg(target_os = "linux")]
fn open(broken: &Arc<AtomicBool>) -> Result<Tap, cpal::Error> {
    let missing = || cpal::Error::new(cpal::ErrorKind::DeviceNotAvailable);
    let host = cpal::default_host();
    let id = host.default_output_device().ok_or_else(missing)?.id()?;
    let name = format!("{}.monitor", id.id());
    let device =
        host.devices()?.find(|d| d.id().is_ok_and(|id| id.id() == name)).ok_or_else(missing)?;
    let config = device.default_input_config()?.config();
    // Máy chủ tự đổi định dạng.
    let stream = start(&device, config, SampleFormat::F32, broken)?;
    Ok(Tap { _stream: stream, speaker: (host, id) })
}

fn start(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    format: SampleFormat,
    broken: &Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::Error> {
    ring().rate = config.sample_rate as f32;
    let broken = broken.clone();
    let stream = match format {
        SampleFormat::F32 => listen::<f32>(device, config, broken),
        SampleFormat::I16 => listen::<i16>(device, config, broken),
        SampleFormat::I32 => listen::<i32>(device, config, broken),
        _ => Err(cpal::Error::new(cpal::ErrorKind::UnsupportedConfig)),
    }?;
    stream.play()?;
    Ok(stream)
}

fn listen<T: SizedSample>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    broken: Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let channels = config.channels.max(1) as usize;
    device.build_input_stream(
        config,
        move |data: &[T], _: &_| {
            let mut ring = ring();
            for frame in data.chunks_exact(channels) {
                let sum: f32 = frame.iter().map(|s| f32::from_sample_(*s)).sum();
                let next = ring.next;
                ring.samples[next] = sum / channels as f32;
                ring.next = (next + 1) % SIZE;
            }
            ring.heard = Some(Instant::now());
        },
        move |e: cpal::Error| {
            use cpal::ErrorKind::{DeviceChanged, RealtimeDenied, Xrun};
            if !matches!(e.kind(), DeviceChanged | RealtimeDenied | Xrun) {
                broken.store(true, Relaxed);
            }
        },
        None,
    )
}

fn analyse(samples: &[f32; SIZE], rate: f32, count: usize) -> Vec<f32> {
    let mut data: Vec<_> = samples
        .iter()
        .enumerate()
        .map(|(i, s)| (s * (0.5 - 0.5 * (TAU * i as f32 / SIZE as f32).cos()), 0.))
        .collect();
    fft(&mut data);
    // Cửa sổ Hann giảm biên độ một nửa, nên sóng sin hết cỡ cho ra 1.
    let power: Vec<_> =
        data[..SIZE / 2].iter().map(|(re, im)| re.hypot(*im) * 4. / SIZE as f32).collect();
    let edge = |i: usize| {
        let high = HIGH.min(rate * 0.45);
        LOW * (high / LOW).powf(i as f32 / count as f32) * SIZE as f32 / rate
    };
    (0..count)
        .map(|i| {
            let (from, to) = (edge(i), edge(i + 1));
            // Dải thấp hẹp hơn một ô của FFT thì nội suy, để các cột cạnh nhau không giống hệt.
            let between = |x: f32| {
                let (at, part) = (x as usize, x.fract());
                power[at] * (1. - part) + power[(at + 1).min(SIZE / 2 - 1)] * part
            };
            let inside = (from.ceil() as usize..to.ceil() as usize).map(|k| power[k]);
            let top = inside.fold(between((from + to) / 2.), f32::max);
            // Nhạc yếu dần về phía âm cao, bù lại để các cột cao đều nhau hơn.
            let lift = 18. * i as f32 / count as f32;
            ((20. * top.max(1e-6).log10() + lift + 58.) / 52.).clamp(0., 1.)
        })
        .collect()
}

/// FFT cơ số 2 tại chỗ.
fn fft(data: &mut [(f32, f32)]) {
    let n = data.len();
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            data.swap(i, j);
        }
    }
    let mut half = 1;
    while half < n {
        for k in 0..half {
            let (sin, cos) = (-PI * k as f32 / half as f32).sin_cos();
            for a in (k..n).step_by(half * 2) {
                let ((ar, ai), (br, bi)) = (data[a], data[a + half]);
                let (tr, ti) = (br * cos - bi * sin, br * sin + bi * cos);
                data[a] = (ar + tr, ai + ti);
                data[a + half] = (ar - tr, ai - ti);
            }
        }
        half *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_lands_in_its_band() {
        let count = 24;
        for hz in [100., 440., 3000., 9000.] {
            let tone = std::array::from_fn(|i| 0.5 * (TAU * hz * i as f32 / 48_000.).sin());
            let bands = analyse(&tone, 48_000., count);
            let expected = ((hz / LOW).ln() / (HIGH / LOW).ln() * count as f32) as usize;
            let top = (0..count).max_by(|a, b| bands[*a].total_cmp(&bands[*b])).unwrap();
            assert!(top.abs_diff(expected) <= 1, "{hz} Hz: {top} so với {expected}");
            assert!(bands[top] > 0.8);
        }
    }

    #[test]
    fn silence_and_low_sample_rates_are_safe() {
        assert!(analyse(&[0.; SIZE], 48_000., 96).iter().all(|b| *b == 0.));
        assert_eq!(analyse(&[1.; SIZE], 8_000., 96).len(), 96);
        assert_eq!(bands(12), vec![0.; 12]);
    }

    /// `cargo test real_sound -- --ignored --nocapture`
    #[test]
    #[ignore = "thu âm thật của loa"]
    fn real_sound() {
        let broken = Arc::new(AtomicBool::new(false));
        let _tap = open(&broken).unwrap();
        for _ in 0..5 {
            std::thread::sleep(Duration::from_millis(400));
            println!("{:.2?} broken={}", bands(12), broken.load(Relaxed));
        }
    }
}
