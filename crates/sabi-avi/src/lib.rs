//! Запись AVI: без сжатия или кадрами JPEG, со звуком PCM. Файлы больше гигабайта
//! делятся на части по правилам OpenDML, поэтому длинное видео не обрывается на 2 ГБ.

#[cfg(windows)]
pub mod codec;
#[cfg(windows)]
pub mod vfw;

use std::io::{Result, Seek, SeekFrom, Write};

/// Сколько данных кладётся в одну часть RIFF.
const PART: u64 = 1 << 30;
/// Записей в одном указателе ix и указателей на поток.
const PIECES: usize = 512;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Coding {
    Raw,
    /// Без сжатия, четвёртый байт точки — прозрачность.
    Alpha,
    Jpeg,
}

impl Coding {
    /// Байт в одной точке кадра.
    fn depth(self) -> u32 {
        if self == Coding::Alpha { 4 } else { 3 }
    }
}

/// Частота кадров дробью, как её хранят файлы видео: `rate / scale` кадров в секунду.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rate {
    pub scale: u32,
    pub rate: u32,
}

impl Rate {
    /// Сколько единиц времени длится кадр, если их в секунде `units`.
    fn step(self, units: u64) -> u64 {
        units * u64::from(self.scale) / u64::from(self.rate)
    }
}

impl From<u32> for Rate {
    fn from(fps: u32) -> Self {
        Self { scale: 1, rate: fps.max(1) }
    }
}

impl From<f32> for Rate {
    /// Дробная частота хранится до тысячных: 29,97 — это 29970/1000.
    fn from(fps: f32) -> Self {
        if fps.fract() == 0.0 {
            return Self::from(fps as u32);
        }
        Self { scale: 1000, rate: ((f64::from(fps) * 1000.0).round() as u32).max(1) }
    }
}

/// Вид несжатого звука: описание из файла WAV, начиная с WAVEFORMAT.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Pcm(Vec<u8>);

impl Pcm {
    /// Описание, каким оно записано в файле. `None` — оно оборвано или в нём нули.
    pub fn new(format: &[u8]) -> Option<Self> {
        let pcm = (format.len() >= 16).then(|| Self(format.to_vec()))?;
        (pcm.rate() > 0 && pcm.block() > 0).then_some(pcm)
    }

    pub fn rate(&self) -> u32 {
        u32::from_le_bytes([self.0[4], self.0[5], self.0[6], self.0[7]])
    }

    /// Байт в одном отсчёте всех каналов.
    pub fn block(&self) -> u32 {
        u16::from_le_bytes([self.0[12], self.0[13]]).into()
    }

    /// Разрядность отсчёта.
    pub fn bits(&self) -> u16 {
        u16::from_le_bytes([self.0[14], self.0[15]])
    }
}

impl From<(u32, u16)> for Pcm {
    /// Частота и число каналов по 16 бит.
    fn from((rate, channels): (u32, u16)) -> Self {
        let block = u32::from(channels) * 2;
        let words = [1 | u32::from(channels) << 16, rate, rate * block, block | 16 << 16];
        Self(words.iter().flat_map(|w| w.to_le_bytes()).collect())
    }
}

struct Entry {
    at: u64,
    size: u32,
    key: bool,
}

#[derive(Default)]
struct Track {
    /// Куски нынешней части: место данных и их размер.
    fresh: Vec<Entry>,
    /// Готовые указатели: место, размер и сколько в них единиц времени.
    done: Vec<(u64, u32, u32)>,
    /// Место таблицы указателей в заголовке.
    table: u64,
    length_at: u64,
    length: u32,
    biggest: u32,
}

pub struct Avi<W: Write + Seek> {
    out: W,
    coding: Coding,
    /// Описание картинки от кодека: кадры приходят уже сжатыми.
    packed: Option<Vec<u8>>,
    sound: Option<Pcm>,
    tracks: Vec<Track>,
    riff: u64,
    movi: u64,
    frames_at: [u64; 2],
    first_frames: u32,
    /// Имя, место, размер и ключевой ли кадр.
    old_index: Vec<([u8; 4], u32, u32, bool)>,
    parts: u32,
}

impl<W: Write + Seek> Avi<W> {
    pub fn new(out: W, size: [u32; 2], fps: impl Into<Rate>, coding: Coding, sound: Option<Pcm>) -> Result<Self> {
        Self::start(out, size, fps.into(), coding, None, sound)
    }

    /// Файл для кадров, сжатых кодеком. `picture` — его описание картинки, начиная с BITMAPINFOHEADER.
    pub fn packed(out: W, size: [u32; 2], fps: impl Into<Rate>, picture: Vec<u8>, sound: Option<Pcm>) -> Result<Self> {
        if picture.len() < 40 {
            return Err(std::io::Error::other("BITMAPINFOHEADER"));
        }
        Self::start(out, size, fps.into(), Coding::Raw, Some(picture), sound)
    }

    fn start(out: W, [w, h]: [u32; 2], fps: Rate, coding: Coding, packed: Option<Vec<u8>>, sound: Option<Pcm>) -> Result<Self> {
        let count = 1 + usize::from(sound.is_some());
        let mut avi = Self {
            out,
            coding,
            packed,
            sound: sound.clone(),
            tracks: (0..count).map(|_| Track::default()).collect(),
            riff: 0,
            movi: 0,
            frames_at: [0; 2],
            first_frames: 0,
            old_index: Vec::new(),
            parts: 0,
        };
        avi.riff = avi.open(b"RIFF", Some(b"AVI "))?;
        let head = avi.open(b"LIST", Some(b"hdrl"))?;
        let whole = avi.stride(w) * h;
        let main = avi.open(b"avih", None)?;
        avi.words(&[fps.step(1_000_000).try_into().unwrap_or(u32::MAX), 0, 0, 0x910])?;
        avi.frames_at[0] = avi.out.stream_position()?;
        avi.words(&[0, 0, count as u32, whole, w, h, 0, 0, 0, 0])?;
        avi.close(main)?;

        let list = avi.open(b"LIST", Some(b"strl"))?;
        let strh = avi.open(b"strh", None)?;
        let own = avi.packed.clone();
        let kind: [u8; 4] = match &own {
            Some(picture) => picture[16..20].try_into().unwrap_or_default(),
            None if coding == Coding::Jpeg => *b"MJPG",
            None => *b"DIB ",
        };
        avi.out.write_all(b"vids")?;
        avi.out.write_all(&kind)?;
        avi.words(&[0, 0, 0, fps.scale, fps.rate, 0])?;
        avi.length_field(0)?;
        avi.words(&[whole, u32::MAX, 0, 0, w | h << 16])?;
        avi.close(strh)?;
        let strf = avi.open(b"strf", None)?;
        let compression = if coding == Coding::Jpeg { u32::from_le_bytes(*b"MJPG") } else { 0 };
        match own {
            Some(picture) => avi.out.write_all(&picture)?,
            None => avi.words(&[40, w, h, 1 | ((coding.depth() * 8) << 16), compression, whole, 0, 0, 0, 0])?,
        }
        avi.close(strf)?;
        avi.table(0)?;
        avi.close(list)?;

        if let Some(pcm) = sound {
            let (rate, block) = (pcm.rate(), pcm.block());
            let list = avi.open(b"LIST", Some(b"strl"))?;
            let strh = avi.open(b"strh", None)?;
            avi.out.write_all(b"auds\0\0\0\0")?;
            let second = rate.saturating_mul(block);
            avi.words(&[0, 0, 0, block, second, 0])?;
            avi.length_field(1)?;
            avi.words(&[second, u32::MAX, block, 0, 0])?;
            avi.close(strh)?;
            let strf = avi.open(b"strf", None)?;
            avi.out.write_all(&pcm.0)?;
            avi.close(strf)?;
            avi.table(1)?;
            avi.close(list)?;
        }
        let odml = avi.open(b"LIST", Some(b"odml"))?;
        let dmlh = avi.open(b"dmlh", None)?;
        avi.frames_at[1] = avi.out.stream_position()?;
        avi.words(&[0; 62])?;
        avi.close(dmlh)?;
        avi.close(odml)?;
        avi.close(head)?;
        avi.movi = avi.open(b"LIST", Some(b"movi"))?;
        Ok(avi)
    }

    fn stride(&self, width: u32) -> u32 {
        (width * self.coding.depth()).next_multiple_of(4)
    }

    fn words(&mut self, values: &[u32]) -> Result<()> {
        values.iter().try_for_each(|v| self.out.write_all(&v.to_le_bytes()))
    }

    /// Начать блок. Возвращает место его размера.
    fn open(&mut self, name: &[u8; 4], kind: Option<&[u8; 4]>) -> Result<u64> {
        self.out.write_all(name)?;
        let at = self.out.stream_position()?;
        self.words(&[0])?;
        kind.map_or(Ok(()), |k| self.out.write_all(k))?;
        Ok(at)
    }

    fn close(&mut self, at: u64) -> Result<()> {
        let end = self.out.stream_position()?;
        self.patch(at, (end - at - 4) as u32)?;
        if (end - at) % 2 == 1 { self.out.write_all(&[0]) } else { Ok(()) }
    }

    fn patch(&mut self, at: u64, value: u32) -> Result<()> {
        let end = self.out.stream_position()?;
        self.out.seek(SeekFrom::Start(at))?;
        self.words(&[value])?;
        self.out.seek(SeekFrom::Start(end)).map(|_| ())
    }

    fn length_field(&mut self, track: usize) -> Result<()> {
        self.tracks[track].length_at = self.out.stream_position()?;
        self.words(&[0])
    }

    fn id(&self, track: usize) -> [u8; 4] {
        match (track, self.coding) {
            (0, _) if self.packed.is_some() => *b"00dc",
            (0, Coding::Raw | Coding::Alpha) => *b"00db",
            (0, Coding::Jpeg) => *b"00dc",
            _ => *b"01wb",
        }
    }

    /// Пустая таблица указателей: заполняется в конце.
    fn table(&mut self, track: usize) -> Result<()> {
        let indx = self.open(b"indx", None)?;
        self.tracks[track].table = self.out.stream_position()?;
        let id = u32::from_le_bytes(self.id(track));
        self.words(&[4, 0, id, 0, 0, 0])?;
        self.words(&[0; PIECES * 4])?;
        self.close(indx)
    }

    fn chunk(&mut self, track: usize, data: &[u8], length: u32, key: bool) -> Result<()> {
        if self.out.stream_position()? - self.riff + data.len() as u64 > PART && !self.tracks[0].fresh.is_empty() {
            self.finish_part()?;
            self.riff = self.open(b"RIFF", Some(b"AVIX"))?;
            self.movi = self.open(b"LIST", Some(b"movi"))?;
        }
        let id = self.id(track);
        let at = self.open(&id, None)?;
        self.out.write_all(data)?;
        self.close(at)?;
        if self.parts == 0 {
            // Место в старом указателе считается от слова «movi».
            self.old_index.push((id, (at - self.movi - 8) as u32, data.len() as u32, key));
        }
        let t = &mut self.tracks[track];
        t.fresh.push(Entry { at: at + 4, size: data.len() as u32, key });
        t.length += length;
        t.biggest = t.biggest.max(data.len() as u32);
        Ok(())
    }

    /// Кадр: строки сверху вниз по четыре байта RGBA.
    pub fn frame(&mut self, image: &image::RgbaImage) -> Result<()> {
        let data = match self.coding {
            Coding::Raw | Coding::Alpha => {
                let (w, h) = image.dimensions();
                let stride = self.stride(w) as usize;
                let mut data = vec![0; stride * h as usize];
                for (row, line) in image.as_raw().chunks_exact(w as usize * 4).rev().zip(data.chunks_exact_mut(stride)) {
                    if self.coding == Coding::Alpha {
                        for (from, to) in row.as_chunks::<4>().0.iter().zip(line.as_chunks_mut::<4>().0) {
                            *to = [from[2], from[1], from[0], from[3]];
                        }
                        continue;
                    }
                    for (from, to) in row.as_chunks::<4>().0.iter().zip(line.as_chunks_mut::<3>().0) {
                        *to = [from[2], from[1], from[0]];
                    }
                }
                data
            }
            Coding::Jpeg => jpeg(image)?,
        };
        self.chunk(0, &data, 1, true)
    }

    /// Кадр, уже сжатый кодеком. `key` — распаковывается без соседних.
    pub fn ready(&mut self, data: &[u8], key: bool) -> Result<()> {
        self.chunk(0, data, 1, key)
    }

    /// Звук этого кадра: каналы вперемежку, в том виде, с каким файл начат.
    pub fn sound(&mut self, data: &[u8]) -> Result<()> {
        let Some(pcm) = self.sound.as_ref().filter(|_| !data.is_empty()) else { return Ok(()) };
        let length = data.len() as u32 / pcm.block();
        self.chunk(1, data, length, true)
    }

    fn finish_part(&mut self) -> Result<()> {
        for track in 0..self.tracks.len() {
            let fresh = std::mem::take(&mut self.tracks[track].fresh);
            let Some(first) = fresh.first() else { continue };
            let (base, id) = (first.at, u32::from_le_bytes(self.id(track)));
            let place = self.out.stream_position()?;
            let at = self.open(if track == 0 { b"ix00" } else { b"ix01" }, None)?;
            self.words(&[2 | 1 << 24, fresh.len() as u32, id, base as u32, (base >> 32) as u32, 0])?;
            for e in &fresh {
                self.words(&[(e.at - base) as u32, if e.key { e.size } else { e.size | 1 << 31 }])?;
            }
            self.close(at)?;
            let size = (self.out.stream_position()? - place) as u32;
            let block = self.sound.as_ref().map_or(2, Pcm::block);
            let length = if track == 0 { fresh.len() as u32 } else { fresh.iter().map(|e| e.size / block).sum() };
            self.tracks[track].done.push((place, size, length));
        }
        self.close(self.movi)?;
        if self.parts == 0 {
            self.first_frames = self.tracks[0].length;
            let index = self.open(b"idx1", None)?;
            for (id, at, size, key) in std::mem::take(&mut self.old_index) {
                self.out.write_all(&id)?;
                self.words(&[if key { 0x10 } else { 0 }, at, size])?;
            }
            self.close(index)?;
        }
        self.parts += 1;
        self.close(self.riff)
    }

    pub fn finish(mut self) -> Result<W> {
        self.finish_part()?;
        self.patch(self.frames_at[0], self.first_frames)?;
        self.patch(self.frames_at[1], self.tracks[0].length)?;
        for t in std::mem::take(&mut self.tracks) {
            self.patch(t.length_at, t.length)?;
            self.patch(t.length_at + 4, t.biggest)?;
            self.patch(t.table + 4, t.done.len().min(PIECES) as u32)?;
            for (i, (at, size, length)) in t.done.iter().take(PIECES).enumerate() {
                for (k, value) in [*at as u32, (*at >> 32) as u32, *size, *length].into_iter().enumerate() {
                    self.patch(t.table + 24 + (i * 16 + k * 4) as u64, value)?;
                }
            }
        }
        self.out.flush()?;
        Ok(self.out)
    }
}

fn jpeg(image: &image::RgbaImage) -> Result<Vec<u8>> {
    let rgb = image::DynamicImage::ImageRgba8(image.clone()).to_rgb8();
    let mut data = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 92).encode_image(&rgb).map_err(std::io::Error::other)?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fractional_rate_is_kept() {
        assert_eq!((Rate::from(30.0), Rate::from(29.97)), (Rate::from(30u32), Rate { scale: 1000, rate: 29_970 }));
        let avi = Avi::new(std::io::Cursor::new(Vec::new()), [4, 4], 23.976, Coding::Raw, None).unwrap();
        let data = avi.finish().unwrap().into_inner();
        let long = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
        let head = |name: &[u8]| data.windows(4).position(|w| w == name).unwrap() + 8;
        assert_eq!(long(head(b"avih")), 41_708, "микросекунд на кадр");
        assert_eq!((long(head(b"strh") + 20), long(head(b"strh") + 24)), (1000, 23_976));
    }

    #[test]
    fn chunks_add_up() {
        let sound = Some((48_000, 2).into());
        let mut avi = Avi::new(std::io::Cursor::new(Vec::new()), [5, 3], 30u32, Coding::Raw, sound).unwrap();
        for i in 0..4 {
            avi.frame(&image::RgbaImage::from_pixel(5, 3, image::Rgba([i, 2, 3, 255]))).unwrap();
            avi.sound(&[7; 6400]).unwrap();
        }
        let data = avi.finish().unwrap().into_inner();
        let long = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
        assert_eq!(long(4) as usize, data.len() - 8);
        // Старый указатель: у каждой записи по её месту стоит то же имя и тот же размер.
        let find = |name: &[u8]| data.windows(4).position(|w| w == name).unwrap();
        let (movi, index) = (find(b"movi"), find(b"idx1"));
        assert_eq!(long(index + 4), 8 * 16);
        for i in 0..8 {
            let entry = index + 8 + i * 16;
            let at = movi + long(entry + 8) as usize;
            assert_eq!(data[entry..entry + 4], data[at..at + 4]);
            assert_eq!(long(entry + 12), long(at + 4));
        }
        // Синий, зелёный, красный; строка дополнена до четырёх байт.
        let first = movi + long(index + 16) as usize;
        assert_eq!((long(first + 4), &data[first + 8..first + 11]), (48, [3, 2, 0].as_slice()));
    }

    /// Описание звука ложится в файл байт в байт, а длина считается его отсчётами.
    #[test]
    fn sound_keeps_its_own_format() {
        let mut format = [1, 0, 1, 0].to_vec();
        format.extend([22_050u32.to_le_bytes(), 22_050u32.to_le_bytes()].concat());
        format.extend([1, 0, 8, 0, 0, 0]);
        let pcm = Pcm::new(&format).unwrap();
        assert_eq!((pcm.rate(), pcm.block(), pcm.bits()), (22_050, 1, 8));
        assert!(Pcm::new(&format[..15]).is_none() && Pcm::new(&[0; 16]).is_none());
        let mut avi = Avi::new(std::io::Cursor::new(Vec::new()), [4, 4], 30u32, Coding::Raw, Some(pcm)).unwrap();
        avi.frame(&image::RgbaImage::new(4, 4)).unwrap();
        avi.sound(&[128; 735]).unwrap();
        let data = avi.finish().unwrap().into_inner();
        let long = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
        let head = data.windows(4).position(|w| w == b"auds").unwrap();
        assert_eq!([20, 24, 32, 44].map(|at| long(head + at)), [1, 22_050, 735, 1], "единица, частота, длина, отсчёт");
        let found = data.windows(4).rposition(|w| w == b"strf").unwrap();
        assert_eq!((long(found + 4), &data[found + 8..found + 26]), (18, &format[..]));
    }

    #[test]
    fn frames_of_a_codec_keep_their_description() {
        let mut picture = vec![0; 43];
        picture[16..20].copy_from_slice(b"XVID");
        let mut avi = Avi::packed(std::io::Cursor::new(Vec::new()), [16, 8], 30u32, picture.clone(), None).unwrap();
        avi.ready(&[1, 2, 3], true).unwrap();
        avi.ready(&[4], false).unwrap();
        let data = avi.finish().unwrap().into_inner();
        let find = |name: &[u8]| data.windows(name.len()).position(|w| w == name).unwrap();
        assert_eq!(&data[find(b"vidsXVID")..][..8], b"vidsXVID");
        assert_eq!(&data[find(b"strf") + 8..][..43], &picture[..]);
        let index = find(b"idx1") + 8;
        assert_eq!((&data[index..index + 4], data[index + 4], data[index + 20]), (b"00dc".as_slice(), 0x10, 0));
    }

    #[test]
    fn transparent_frames_keep_the_fourth_byte() {
        let mut avi = Avi::new(std::io::Cursor::new(Vec::new()), [3, 1], 30u32, Coding::Alpha, None).unwrap();
        avi.frame(&image::RgbaImage::from_pixel(3, 1, image::Rgba([1, 2, 3, 4]))).unwrap();
        let data = avi.finish().unwrap().into_inner();
        let movi = data.windows(4).position(|w| w == b"movi").unwrap();
        let at = movi + 4;
        assert_eq!(data[at + 4..at + 16], [12, 0, 0, 0, 3, 2, 1, 4, 3, 2, 1, 4]);
    }
}
