//! Звук проекта: чтение WAV, проигрывание и волна для показа над шкалой.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// Громкость ползунка MMD, от 0 до 1, как множитель отсчётов: 33,2·lg дБ.
pub fn loudness(volume: f32) -> f32 {
    volume.clamp(0.0, 1.0).powf(33.2 / 20.0)
}

/// Разобранный WAV: два канала подряд, числа от −1 до 1.
pub struct Wave {
    pub rate: u32,
    pub samples: Vec<[f32; 2]>,
}

/// Есть ли устройство, на котором можно играть.
pub fn is_available() -> bool {
    cpal::default_host().default_output_device().is_some_and(|d| d.default_output_config().is_ok())
}

/// Кадров шкалы в секунде.
pub const FPS: f32 = 30.0;

impl Wave {
    pub fn load(path: &Path) -> Result<Self, String> {
        let data = std::fs::read(path).map_err(|e| t!("не удалось прочитать файл: {}", e))?;
        // Не WAV — может быть, MP3 или другое, что умеет проигрывать сама Windows.
        Self::parse(&data).or_else(|e| {
            let (rate, samples) = crate::media::sound(path).ok_or(e)?;
            Ok(Self { rate, samples })
        })
    }

    pub fn parse(data: &[u8]) -> Result<Self, String> {
        let Sheet { kind, channels, rate, bits, body, .. } = Sheet::of(data)?;
        let read: fn(&[u8]) -> f32 = match (kind, bits) {
            (1, 8) => |b| (f32::from(b[0]) - 128.0) / 128.0,
            (1, 16) => |b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0,
            (1, 24) => |b| (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0,
            (1, 32) => |b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0,
            (3, 32) => |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            _ => return Err(t!("звук сжат способом {}: нужен обычный WAV (PCM)", kind)),
        };
        let step = usize::from(bits / 8);
        let samples = body
            .chunks_exact(step * channels)
            .map(|frame| {
                let left = read(&frame[..step]);
                [left, if channels > 1 { read(&frame[step..step * 2]) } else { left }]
            })
            .collect();
        Ok(Self { rate, samples })
    }

    pub fn seconds(&self) -> f32 {
        self.samples.len() as f32 / self.rate as f32
    }

    /// Самая громкая точка каждого канала между двумя кадрами шкалы.
    pub fn peak(&self, from: f32, to: f32) -> [f32; 2] {
        let index = |frame: f32| ((frame.max(0.0) / FPS * self.rate as f32) as usize).min(self.samples.len());
        let part = &self.samples[index(from)..index(to).max(index(from))];
        // Длинный отрезок читается через шаг: для картинки этого хватает.
        let step = (part.len() / 256).max(1);
        part.iter().step_by(step).fold([0.0; 2], |p, s| [p[0].max(s[0].abs()), p[1].max(s[1].abs())])
    }
}

/// Из чего состоит файл WAV.
struct Sheet<'a> {
    kind: u16,
    channels: usize,
    rate: u32,
    bits: u16,
    /// Описание звука целиком, как оно записано.
    format: &'a [u8],
    body: &'a [u8],
}

impl<'a> Sheet<'a> {
    fn of(data: &'a [u8]) -> Result<Self, String> {
        let bad = || t!("это не звук WAV").to_owned();
        let word = |at: usize| data.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let long = |at: usize| data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if data.get(..4) != Some(b"RIFF") || data.get(8..12) != Some(b"WAVE") {
            return Err(bad());
        }
        let (mut at, mut found, mut body) = (12, None, None);
        while let (Some(name), Some(size)) = (data.get(at..at + 4), long(at + 4)) {
            let start = at + 8;
            match name {
                b"fmt " => {
                    let mut kind = word(start).ok_or_else(bad)?;
                    if kind == 0xFFFE {
                        // Расширенное описание: настоящий вид записан в начале GUID.
                        kind = word(start + 24).ok_or_else(bad)?;
                    }
                    let (channels, rate, bits) =
                        (word(start + 2).ok_or_else(bad)?, long(start + 4).ok_or_else(bad)?, word(start + 14).ok_or_else(bad)?);
                    let format = &data[start..start.saturating_add(size as usize).min(data.len())];
                    found = Some((kind, usize::from(channels), rate, bits, format));
                }
                b"data" => {
                    // Длина в заголовке бывает больше файла: запись оборвали.
                    let end = start.saturating_add(size as usize).min(data.len());
                    body = data.get(start..end);
                }
                _ => {}
            }
            at = start.saturating_add(size as usize).saturating_add(size as usize & 1);
        }
        let ((kind, channels, rate, bits, format), body) = found.zip(body).ok_or_else(bad)?;
        if channels == 0 || rate == 0 {
            return Err(bad());
        }
        Ok(Self { kind, channels, rate, bits, format, body })
    }
}

/// Звук файла WAV нетронутым: таким MMD кладёт его в AVI.
pub struct Original {
    pub pcm: sabi_avi::Pcm,
    body: Vec<u8>,
}

/// Частота, выше которой заголовок WAV считается испорченным, и столько же байт в секунду на восемь байт отсчёта.
const MAX_RATE: u32 = 768_000;
const MAX_FLOW: u64 = MAX_RATE as u64 * 8;

impl Original {
    /// `None` — это не WAV, сжатый или с испорченным заголовком: такой звук приходится переводить.
    pub fn load(path: &Path) -> Option<Self> {
        Self::parse(&std::fs::read(path).ok()?)
    }

    fn parse(data: &[u8]) -> Option<Self> {
        let sheet = Sheet::of(data).ok()?;
        let pcm = sabi_avi::Pcm::new(sheet.format)?;
        // По частоте из заголовка на каждый кадр берётся память: испорченная заняла бы её всю.
        if pcm.rate() > MAX_RATE || u64::from(pcm.rate()) * u64::from(pcm.block()) > MAX_FLOW {
            return None;
        }
        let whole = pcm.block() as usize == sheet.channels * usize::from(sheet.bits / 8);
        (whole && matches!((sheet.kind, sheet.bits), (1, 8 | 16 | 24 | 32) | (3, 32))).then(|| Self { pcm, body: sheet.body.to_vec() })
    }

    /// Отсчёты с одного по другой; после конца файла — тишина.
    pub fn part(&self, from: u64, to: u64) -> Vec<u8> {
        let block = u64::from(self.pcm.block());
        let [start, end] = [from, to].map(|at| usize::try_from(at * block).unwrap_or(usize::MAX));
        let length = self.body.len();
        let mut part = self.body[start.min(length)..end.min(length)].to_vec();
        part.resize(end.saturating_sub(start), if self.pcm.bits() == 8 { 128 } else { 0 });
        part
    }
}

/// Какой отрывок звучит при переходе на кадр. У MMD — 33 мс, и начинаются они кадром раньше.
fn blip(frame: f32, classic: bool) -> [f32; 2] {
    if classic {
        let from = (frame - 1.0).max(0.0);
        [from, from + 0.033 * FPS]
    } else {
        [frame, frame + 3.0]
    }
}

/// Что проигрыватель и окно говорят друг другу.
#[derive(Default)]
struct Shared {
    playing: AtomicBool,
    /// Место в звуке, в отсчётах звука × 65536.
    place: AtomicU64,
    /// Остановиться здесь; ноль — играть дальше.
    stop: AtomicU64,
    volume: AtomicU32,
}

/// Проигрыватель. Устройство открывается при первом проигрывании.
pub struct Player {
    pub wave: Arc<Wave>,
    shared: Arc<Shared>,
    stream: Option<cpal::Stream>,
    failed: bool,
}

impl Player {
    pub fn new(wave: Wave, volume: f32) -> Self {
        let player = Self { wave: Arc::new(wave), shared: Arc::default(), stream: None, failed: false };
        player.set_volume(volume);
        player
    }

    pub fn set_volume(&self, volume: f32) {
        self.shared.volume.store(volume.to_bits(), Relaxed);
    }

    fn open(&mut self) -> Option<cpal::Stream> {
        let device = cpal::default_host().default_output_device()?;
        let supported = device.default_output_config().ok()?;
        let (channels, rate) = (usize::from(supported.channels()), supported.sample_rate());
        let (wave, shared) = (self.wave.clone(), self.shared.clone());
        let step = (u64::from(wave.rate) << 16) / u64::from(rate).max(1);
        let fill = move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
            let volume = f32::from_bits(shared.volume.load(Relaxed));
            let (mut place, stop) = (shared.place.load(Relaxed), shared.stop.load(Relaxed));
            let playing = shared.playing.load(Relaxed);
            for frame in out.chunks_mut(channels) {
                let index = (place >> 16) as usize;
                let live = playing && (stop == 0 || place < stop);
                let sample = match (live, wave.samples.get(index)) {
                    (true, Some(&a)) => {
                        let b = wave.samples.get(index + 1).copied().unwrap_or(a);
                        let t = (place & 0xFFFF) as f32 / 65536.0;
                        std::array::from_fn(|i| (a[i] + (b[i] - a[i]) * t) * volume)
                    }
                    _ => [0.0f32; 2],
                };
                for (channel, value) in frame.iter_mut().enumerate() {
                    *value = if channel < 2 { sample[channel] } else { 0.0 };
                }
                place += if live { step } else { 0 };
            }
            if playing {
                shared.place.store(place, Relaxed);
            }
        };
        let config = cpal::StreamConfig { channels: supported.channels(), sample_rate: rate, buffer_size: cpal::BufferSize::Default };
        let stream = device.build_output_stream(config, fill, |_| {}, None).ok()?;
        stream.play().ok()?;
        Some(stream)
    }

    fn start(&mut self, frame: f32, stop: Option<f32>) -> bool {
        let place = |frame: f32| ((f64::from(frame.max(0.0)) / f64::from(FPS) * f64::from(self.wave.rate)) * 65536.0) as u64;
        self.shared.place.store(place(frame), Relaxed);
        self.shared.stop.store(stop.map_or(0, place), Relaxed);
        if self.stream.is_none() && !self.failed {
            self.stream = self.open();
            self.failed = self.stream.is_none();
        }
        self.shared.playing.store(self.stream.is_some(), Relaxed);
        self.stream.is_some()
    }

    /// Играть с этого кадра. `false` — звукового устройства нет.
    pub fn play(&mut self, frame: f32) -> bool {
        self.start(frame, None)
    }

    /// Коротко озвучить один кадр: при переходах по шкале.
    pub fn blip(&mut self, frame: f32, classic: bool) {
        let [from, to] = blip(frame, classic);
        self.start(from, Some(to));
    }

    pub fn stop(&self) {
        self.shared.playing.store(false, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_of_the_slider_is_ten_decibels_down() {
        assert_eq!([0.0, 1.0].map(loudness), [0.0, 1.0]);
        assert!((20.0 * loudness(0.5).log10() + 9.994).abs() < 0.01);
    }

    #[test]
    fn the_old_look_sounds_one_frame_from_the_previous_one() {
        assert_eq!(blip(10.0, false), [10.0, 13.0]);
        for (frame, start) in [(10.0, 9.0), (1.0, 0.0), (0.0, 0.0)] {
            let [from, to] = blip(frame, true);
            assert!(from == start && ((to - from) / FPS - 0.033).abs() < 1e-6, "{frame}: {from}–{to}");
        }
    }

    #[test]
    fn a_wave_is_read_with_any_depth() {
        let file = |kind: u16, channels: u16, bits: u16, body: &[u8]| {
            let mut out = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
            out.extend(16u32.to_le_bytes());
            out.extend([kind, channels].iter().flat_map(|v| v.to_le_bytes()));
            out.extend(8000u32.to_le_bytes());
            out.extend(0u32.to_le_bytes());
            out.extend([channels * bits / 8, bits].iter().flat_map(|v| v.to_le_bytes()));
            out.extend(b"data");
            // Длина нарочно больше настоящей.
            out.extend(0xFFFF_FFF0u32.to_le_bytes());
            out.extend(body);
            Wave::parse(&out)
        };
        assert_eq!(file(1, 2, 16, &[0, 0x40, 0, 0xC0]).unwrap().samples, [[0.5, -0.5]]);
        assert_eq!(file(1, 1, 8, &[192, 64]).unwrap().samples, [[0.5, 0.5], [-0.5, -0.5]]);
        assert_eq!(file(1, 1, 24, &[0, 0, 0x40]).unwrap().samples, [[0.5, 0.5]]);
        assert_eq!(file(3, 1, 32, &0.25f32.to_le_bytes()).unwrap().samples, [[0.25, 0.25]]);
        assert!(file(85, 2, 16, &[]).is_err());
        assert!(Wave::parse(b"RIFF").is_err());
        let wave = file(1, 1, 16, &[0, 0x40].repeat(8000)).unwrap();
        assert_eq!((wave.seconds(), wave.peak(0.0, 1.0), wave.peak(40.0, 50.0)), (1.0, [0.5; 2], [0.0; 2]));
    }

    #[test]
    fn a_spoilt_header_does_not_go_into_the_film_untouched() {
        let parse = |channels: u16, rate: u32| {
            let block = channels * 2;
            let mut out = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
            out.extend(16u32.to_le_bytes());
            out.extend([1, channels].iter().flat_map(|v| v.to_le_bytes()));
            out.extend([rate, rate.wrapping_mul(block.into())].iter().flat_map(|v| v.to_le_bytes()));
            out.extend([block, 16].iter().flat_map(|v| v.to_le_bytes()));
            out.extend(b"data\x04\0\0\0\0\0\0\0");
            Original::parse(&out)
        };
        for (channels, rate) in [(1, 8000), (2, 44_100), (8, 192_000), (2, 768_000)] {
            assert!(parse(channels, rate).is_some(), "{channels} × {rate}");
        }
        for (channels, rate) in [(2, u32::MAX), (1, 768_001), (30_000, 48_000)] {
            assert!(parse(channels, rate).is_none(), "{channels} × {rate}");
        }
    }
}
