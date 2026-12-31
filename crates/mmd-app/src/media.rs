//! Видео и звук средствами самой Windows (Media Foundation): читает то, что умеет
//! проигрывать система, и пишет MP4. На других системах этих возможностей нет.

#[cfg(windows)]
pub use windows_part::{Movie, Mp4, sound};

#[cfg(not(windows))]
pub use nothing::{Movie, Mp4, sound};

#[cfg(windows)]
mod windows_part {
    use std::path::Path;

    use sabi_avi::Rate;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows::core::{GUID, HSTRING, Result};

    const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
    const ENDED: u32 = MF_SOURCE_READERF_ENDOFSTREAM.0 as u32;
    /// Единиц времени Media Foundation в секунде.
    const SECOND: f64 = 10_000_000.0;

    fn begin() -> Result<()> {
        // SAFETY: обе функции можно вызывать сколько угодно раз и в любом потоке.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL)
        }
    }

    fn pair(high: u32, low: u32) -> u64 {
        u64::from(high) << 32 | u64::from(low)
    }

    fn media(major: &GUID, sub: &GUID) -> Result<IMFMediaType> {
        // SAFETY: обычные вызовы COM; ссылки живут до конца вызова.
        unsafe {
            let kind = MFCreateMediaType()?;
            kind.SetGUID(&MF_MT_MAJOR_TYPE, major)?;
            kind.SetGUID(&MF_MT_SUBTYPE, sub)?;
            Ok(kind)
        }
    }

    /// Скопировать содержимое кадра или куска звука.
    fn bytes(sample: &IMFSample) -> Result<Vec<u8>> {
        // SAFETY: между Lock и Unlock по указателю лежит ровно `length` байт.
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut data, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut data, None, Some(&mut length))?;
            let copy = std::slice::from_raw_parts(data, length as usize).to_vec();
            buffer.Unlock()?;
            Ok(copy)
        }
    }

    /// Открытое видео. Объекты Windows не переходят между потоками, поэтому им владеет один поток.
    pub struct Movie {
        reader: IMFSourceReader,
        size: (u32, u32),
        stride: i32,
        /// Последний прочитанный кадр и его время.
        now: Option<(i64, Vec<u8>)>,
        next: Option<(i64, Vec<u8>)>,
        ended: bool,
    }

    impl Movie {
        pub fn open(path: &Path) -> std::result::Result<Self, String> {
            Self::start(path).map_err(|e| e.message())
        }

        fn start(path: &Path) -> Result<Self> {
            begin()?;
            // SAFETY: обычные вызовы COM; ссылки живут до конца вызова.
            unsafe {
                let mut attributes = None;
                MFCreateAttributes(&mut attributes, 1)?;
                if let Some(a) = &attributes {
                    a.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
                }
                let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), attributes.as_ref())?;
                reader.SetStreamSelection(ALL, false)?;
                reader.SetStreamSelection(VIDEO, true)?;
                reader.SetCurrentMediaType(VIDEO, None, &media(&MFMediaType_Video, &MFVideoFormat_RGB32)?)?;
                let mut movie = Self { reader, size: (0, 0), stride: 0, now: None, next: None, ended: false };
                movie.shape()?;
                movie.next = movie.read()?;
                Ok(movie)
            }
        }

        fn shape(&mut self) -> Result<()> {
            // SAFETY: обычные вызовы COM.
            unsafe {
                let kind = self.reader.GetCurrentMediaType(VIDEO)?;
                let size = kind.GetUINT64(&MF_MT_FRAME_SIZE)?;
                self.size = ((size >> 32) as u32, size as u32);
                // Отрицательный шаг — строки идут снизу вверх.
                self.stride = kind.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(self.size.0 as i32 * 4, |s| s as i32);
                Ok(())
            }
        }

        fn read(&mut self) -> Result<Option<(i64, Vec<u8>)>> {
            while !self.ended {
                let (mut flags, mut time, mut sample) = (0, 0, None);
                // SAFETY: указатели ведут на переменные этой функции.
                unsafe { self.reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample))? };
                self.ended = flags & ENDED != 0;
                if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                    self.shape()?;
                }
                if let Some(sample) = sample {
                    return Ok(Some((time, bytes(&sample)?)));
                }
            }
            Ok(None)
        }

        pub fn size(&self) -> (u32, u32) {
            self.size
        }

        /// Кадр этой секунды. `None` — он уже отдан или видео не читается.
        pub fn frame(&mut self, seconds: f64) -> Option<image::RgbaImage> {
            let wanted = (seconds.max(0.0) * SECOND) as i64;
            let behind = self.now.as_ref().is_some_and(|n| n.0 > wanted);
            let far = self.next.as_ref().is_some_and(|n| wanted - n.0 > 3 * SECOND as i64);
            if behind || far {
                // SAFETY: позиция — обычное 64-битное число, как того ждёт GUID_NULL.
                unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(wanted)) }.ok()?;
                (self.now, self.next, self.ended) = (None, None, false);
                self.next = self.read().ok()?;
            }
            let mut moved = false;
            while self.next.as_ref().is_some_and(|n| n.0 <= wanted || self.now.is_none()) {
                self.now = self.next.take();
                self.next = self.read().ok().flatten();
                moved = true;
            }
            moved.then(|| self.now.as_ref().and_then(|n| self.picture(&n.1))).flatten()
        }

        fn picture(&self, data: &[u8]) -> Option<image::RgbaImage> {
            let (w, h) = self.size;
            let step = self.stride.unsigned_abs() as usize;
            let mut pixels = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h as usize {
                let line = if self.stride < 0 { h as usize - 1 - y } else { y };
                let row = data.get(line * step..line * step + w as usize * 4)?;
                pixels.extend(row.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], 255]));
            }
            image::RgbaImage::from_raw(w, h, pixels)
        }
    }

    /// Прочитать звук любого файла, который умеет проигрывать система: частота и отсчёты двух каналов.
    pub fn sound(path: &Path) -> Option<(u32, Vec<[f32; 2]>)> {
        begin().ok()?;
        // SAFETY: обычные вызовы COM; указатели ведут на переменные этой функции.
        unsafe {
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), None).ok()?;
            reader.SetStreamSelection(ALL, false).ok()?;
            reader.SetStreamSelection(AUDIO, true).ok()?;
            let kind = media(&MFMediaType_Audio, &MFAudioFormat_Float).ok()?;
            kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).ok()?;
            reader.SetCurrentMediaType(AUDIO, None, &kind).ok()?;
            let rate = reader.GetCurrentMediaType(AUDIO).ok()?.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).ok()?;
            let mut samples = Vec::new();
            loop {
                let (mut flags, mut sample) = (0, None);
                reader.ReadSample(AUDIO, 0, None, Some(&mut flags), None, Some(&mut sample)).ok()?;
                if let Some(sample) = sample {
                    let data = bytes(&sample).ok()?;
                    let value = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                    samples.extend(data.as_chunks::<8>().0.iter().map(|b| [value(&b[..4]), value(&b[4..])]));
                }
                if flags & ENDED != 0 {
                    return (!samples.is_empty()).then_some((rate, samples));
                }
            }
        }
    }

    /// Запись MP4: видео H.264 и звук AAC.
    pub struct Mp4 {
        writer: IMFSinkWriter,
        video: u32,
        sound: Option<(u32, u32, u16)>,
        size: [u32; 2],
        fps: Rate,
        frame: u64,
        /// Записано отсчётов звука.
        heard: u64,
    }

    impl Mp4 {
        pub fn create(
            path: &Path,
            size: [u32; 2],
            fps: impl Into<Rate>,
            bits: u32,
            sound: Option<(u32, u16)>,
        ) -> std::result::Result<Self, String> {
            Self::start(path, size, fps.into(), bits, sound).map_err(|e| e.message())
        }

        fn start(path: &Path, [w, h]: [u32; 2], fps: Rate, bits: u32, sound: Option<(u32, u16)>) -> Result<Self> {
            begin()?;
            // SAFETY: обычные вызовы COM; ссылки живут до конца вызова.
            unsafe {
                let mut attributes = None;
                MFCreateAttributes(&mut attributes, 2)?;
                if let Some(a) = &attributes {
                    a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
                    a.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
                }
                let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, attributes.as_ref())?;
                let frame = |kind: &IMFMediaType| -> Result<()> {
                    kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
                    kind.SetUINT64(&MF_MT_FRAME_RATE, pair(fps.rate, fps.scale))?;
                    kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                    kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                };
                let out = media(&MFMediaType_Video, &MFVideoFormat_H264)?;
                frame(&out)?;
                out.SetUINT32(&MF_MT_AVG_BITRATE, bits)?;
                let video = writer.AddStream(&out)?;
                let own = media(&MFMediaType_Video, &MFVideoFormat_RGB32)?;
                frame(&own)?;
                own.SetUINT32(&MF_MT_DEFAULT_STRIDE, w * 4)?;
                writer.SetInputMediaType(video, &own, None)?;
                let mut heard = None;
                if let Some((rate, channels)) = sound {
                    let block = u32::from(channels) * 2;
                    let shape = |kind: &IMFMediaType| -> Result<()> {
                        kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
                        kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels.into())?;
                        kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)
                    };
                    let out = media(&MFMediaType_Audio, &MFAudioFormat_AAC)?;
                    shape(&out)?;
                    out.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24_000)?;
                    let stream = writer.AddStream(&out)?;
                    let own = media(&MFMediaType_Audio, &MFAudioFormat_PCM)?;
                    shape(&own)?;
                    own.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, block)?;
                    own.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, rate * block)?;
                    writer.SetInputMediaType(stream, &own, None)?;
                    heard = Some((stream, rate, channels));
                }
                writer.BeginWriting()?;
                Ok(Self { writer, video, sound: heard, size: [w, h], fps, frame: 0, heard: 0 })
            }
        }

        fn write(&self, stream: u32, data: &[u8], time: f64, long: f64) -> Result<()> {
            // SAFETY: буфер создан ровно на `data.len()` байт.
            unsafe {
                let buffer = MFCreateMemoryBuffer(data.len() as u32)?;
                let mut to = std::ptr::null_mut();
                buffer.Lock(&mut to, None, None)?;
                std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
                buffer.Unlock()?;
                buffer.SetCurrentLength(data.len() as u32)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buffer)?;
                sample.SetSampleTime((time * SECOND) as i64)?;
                sample.SetSampleDuration((long * SECOND) as i64)?;
                self.writer.WriteSample(stream, &sample)
            }
        }

        pub fn frame(&mut self, image: &image::RgbaImage) -> std::result::Result<(), String> {
            debug_assert_eq!([image.width(), image.height()], self.size);
            let data: Vec<u8> = image.as_raw().as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
            let fps = f64::from(self.fps.rate) / f64::from(self.fps.scale);
            self.write(self.video, &data, self.frame as f64 / fps, 1.0 / fps).map_err(|e| e.message())?;
            self.frame += 1;
            Ok(())
        }

        pub fn sound(&mut self, samples: &[i16]) -> std::result::Result<(), String> {
            let Some((stream, rate, channels)) = self.sound.filter(|_| !samples.is_empty()) else { return Ok(()) };
            let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
            let count = samples.len() as u64 / u64::from(channels);
            let rate = f64::from(rate);
            self.write(stream, &data, self.heard as f64 / rate, count as f64 / rate).map_err(|e| e.message())?;
            self.heard += count;
            Ok(())
        }

        pub fn finish(self) -> std::result::Result<(), String> {
            // SAFETY: обычный вызов COM.
            unsafe { self.writer.Finalize() }.map_err(|e| e.message())
        }
    }
}

#[cfg(not(windows))]
mod nothing {
    use std::path::Path;

    const NO: &str = "Media Foundation";

    pub struct Movie;
    impl Movie {
        pub fn open(_: &Path) -> Result<Self, String> {
            Err(NO.into())
        }
        pub fn size(&self) -> (u32, u32) {
            (0, 0)
        }
        pub fn frame(&mut self, _: f64) -> Option<image::RgbaImage> {
            None
        }
    }
    pub fn sound(_: &Path) -> Option<(u32, Vec<[f32; 2]>)> {
        None
    }
    pub struct Mp4;
    impl Mp4 {
        pub fn create(_: &Path, _: [u32; 2], _: impl Into<sabi_avi::Rate>, _: u32, _: Option<(u32, u16)>) -> Result<Self, String> {
            Err(NO.into())
        }
        pub fn frame(&mut self, _: &image::RgbaImage) -> Result<(), String> {
            Err(NO.into())
        }
        pub fn sound(&mut self, _: &[i16]) -> Result<(), String> {
            Err(NO.into())
        }
        pub fn finish(self) -> Result<(), String> {
            Err(NO.into())
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// Записанное видео читается обратно: цвета, порядок кадров и звук на месте.
    #[test]
    fn video_comes_back() {
        let path = std::env::temp_dir().join(format!("sabi-{}.mp4", std::process::id()));
        let paint =
            |i: u32| image::RgbaImage::from_fn(320, 240, |_, y| image::Rgba([(i * 20) as u8, if y < 120 { 200 } else { 20 }, 90, 255]));
        let mut out = match Mp4::create(&path, [320, 240], 30, 4_000_000, Some((48_000, 2))) {
            Ok(out) => out,
            // На серверах без Media Foundation проверять нечего.
            Err(e) => return eprintln!("тест пропущен: {e}"),
        };
        for i in 0..12 {
            out.frame(&paint(i)).unwrap();
            let wave: Vec<i16> = (0..1600).flat_map(|s| [((s as f32 * 0.06).sin() * 9000.0) as i16; 2]).collect();
            out.sound(&wave).unwrap();
        }
        out.finish().unwrap();
        let mut movie = Movie::open(&path).unwrap();
        assert_eq!(movie.size(), (320, 240));
        for i in [0, 5, 11, 2] {
            let image = movie.frame((f64::from(i) + 0.5) / 30.0).unwrap();
            for (y, green) in [(40, 200), (200, 20)] {
                let [r, g, b, _] = image.get_pixel(160, y).0.map(i32::from);
                assert!((r - i * 20).abs() < 14 && (g - green).abs() < 14 && (b - 90).abs() < 14, "кадр {i}: {r} {g} {b}");
            }
        }
        drop(movie);
        let (rate, heard) = sound(&path).unwrap();
        assert_eq!(rate, 48_000);
        assert!(heard.iter().any(|s| s[0] > 0.2));
        let _ = std::fs::remove_file(path);
    }
}
