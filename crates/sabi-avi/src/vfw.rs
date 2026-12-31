//! Сжатие старыми кодеками Windows (VfW) через её же окно выбора: им пользуется PMX Editor.

use std::ffi::c_void;
use std::io::{Error, Result};
use std::ptr::{from_mut, from_ref};

use windows::Win32::Foundation::{HWND, LRESULT};
use windows::Win32::Graphics::Gdi::{BITMAPINFO, BITMAPINFOHEADER};
use windows::Win32::Media::Multimedia::*;
use windows::core::{BOOL, PCSTR};

const VIDEO: u32 = u32::from_le_bytes(*b"vidc");
const WHOLE: u32 = u32::from_le_bytes(*b"DIB ");

/// Кадр такого размера, как его получает кодек: четыре байта на точку, строки снизу вверх.
fn picture([w, h]: [u32; 2]) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: h as i32,
            biPlanes: 1,
            biBitCount: 32,
            biSizeImage: w * h * 4,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Кодек с настройками, выбранными в окне Windows.
pub struct Choice(Box<COMPVARS>);

impl Choice {
    /// Показать окно «Сжатие видео» со всеми установленными кодеками. `None` — выбор отменили.
    pub fn ask(owner: isize, size: [u32; 2]) -> Option<Self> {
        let mut choice = Self::blank();
        choice.0.fccHandler = WHOLE;
        let input = picture(size);
        let flags = ICMF_CHOOSE_KEYFRAME | ICMF_CHOOSE_DATARATE;
        let owner = HWND(owner as *mut c_void);
        // SAFETY: описание картинки и настройки живут дольше вызова.
        unsafe { ICCompressorChoose(Some(owner), flags, Some(from_ref(&input).cast()), None, from_mut(&mut *choice.0), PCSTR::null()) }
            .as_bool()
            .then_some(choice)
    }

    /// Кодек по его четырём буквам, без окна.
    pub fn named(codec: [u8; 4]) -> Option<Self> {
        let mut choice = Self::blank();
        choice.0.fccHandler = u32::from_le_bytes(codec);
        // SAFETY: у вызова нет условий; без кодека он возвращает ноль.
        choice.0.hic = unsafe { ICOpen(VIDEO, choice.0.fccHandler, ICMODE_COMPRESS) };
        (!choice.0.hic.is_invalid()).then_some(choice)
    }

    fn blank() -> Self {
        Self(Box::new(COMPVARS {
            cbSize: size_of::<COMPVARS>() as i32,
            dwFlags: ICMF_COMPVARS_VALID,
            fccType: VIDEO,
            lQ: ICQUALITY_DEFAULT,
            ..Default::default()
        }))
    }

    /// Выбраны ли «Полные кадры (без сжатия)».
    pub fn is_whole(&self) -> bool {
        self.0.hic.is_invalid() || self.0.fccHandler == WHOLE
    }

    fn tell(&self, message: u32, one: usize, two: usize) -> LRESULT {
        // SAFETY: зовущий передаёт то, чего ждёт сообщение.
        unsafe { ICSendMessage(self.0.hic, message, one, two) }
    }
}

impl Drop for Choice {
    fn drop(&mut self) {
        // SAFETY: настройки заполнены окном Windows или нами по его правилам.
        unsafe { ICCompressorFree(&*self.0) }
    }
}

/// Кодек за работой. Каждая часть файла начинается заново — с ключевого кадра.
pub struct Packer {
    choice: Choice,
    size: [u32; 2],
    fps: u32,
    /// Описание кадра: пока сжатие идёт, Windows помнит его место, а не содержание.
    input: Box<BITMAPINFO>,
    /// Что стояло на его месте до сжатия.
    kept: *mut BITMAPINFO,
    begun: bool,
}

fn refused() -> Error {
    Error::other("кодек не принял кадр")
}

impl Packer {
    pub fn new(choice: Choice, size: [u32; 2], fps: u32) -> Self {
        Self { kept: choice.0.lpbiIn, input: Box::new(picture(size)), choice, size, fps: fps.max(1), begun: false }
    }

    /// Начать новый файл. Возвращает описание картинки, с которого он начинается.
    pub fn begin(&mut self) -> Result<Vec<u8>> {
        self.end();
        let from = from_ref(&*self.input) as usize;
        let length = usize::try_from(self.choice.tell(ICM_COMPRESS_GET_FORMAT, from, 0).0).map_err(|_| refused())?;
        if !(40..1 << 16).contains(&length) {
            return Err(refused());
        }
        // Кодек пишет структуру целиком, поэтому место выровнено, как она.
        let mut output = vec![0u32; length.div_ceil(4)];
        let to = output.as_mut_ptr() as usize;
        if self.choice.tell(ICM_COMPRESS_GET_FORMAT, from, to).0 != 0 || self.choice.tell(ICM_COMPRESS_QUERY, from, to).0 != 0 {
            return Err(refused());
        }
        let vars = &mut self.choice.0;
        let rate = vars.lDataRate.max(0).saturating_mul(1024);
        let mut plan = ICCOMPRESSFRAMES {
            lpbiOutput: output.as_mut_ptr().cast(),
            lpbiInput: from_mut(&mut self.input.bmiHeader),
            lFrameCount: i32::MAX,
            lQuality: vars.lQ,
            lDataRate: rate,
            lKeyRate: vars.lKey,
            dwRate: self.fps,
            dwScale: 1,
            ..Default::default()
        };
        // Не все кодеки знают это сообщение, и его отказ ничему не мешает.
        self.choice.tell(ICM_COMPRESS_FRAMES_INFO, from_mut(&mut plan) as usize, size_of::<ICCOMPRESSFRAMES>());
        // SAFETY: настройки и описание кадра живут в своих коробках, пока сжатие не закончено.
        if !unsafe { ICSeqCompressFrameStart(from_mut(&mut *self.choice.0), &*self.input) }.as_bool() {
            self.choice.0.lpbiIn = self.kept;
            return Err(refused());
        }
        self.begun = true;
        Ok(output.iter().flat_map(|word| word.to_le_bytes()).take(length).collect())
    }

    /// Сжать кадр. Второе — распаковывается ли он без соседних.
    pub fn frame(&mut self, image: &image::RgbaImage) -> Result<(Vec<u8>, bool)> {
        let [w, h] = self.size;
        if !self.begun || image.dimensions() != (w, h) {
            return Err(refused());
        }
        let rows = image.as_raw().chunks_exact(w as usize * 4).rev();
        let bits: Vec<u8> = rows.flat_map(|row| row.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]])).collect();
        let vars = &mut self.choice.0;
        // Ноль — кодек сам решает, сколько отдать кадру.
        let mut length = (i64::from(vars.lDataRate.max(0)) * 1024 / i64::from(self.fps)).min(i64::from(i32::MAX)) as i32;
        let mut key = BOOL(0);
        // SAFETY: сжатие начато, в `bits` ровно столько байт, сколько обещано при начале.
        let data = unsafe { ICSeqCompressFrame(from_mut(&mut **vars), Some(0), bits.as_ptr().cast(), &mut key, Some(&mut length)) };
        let length = usize::try_from(length).map_err(|_| refused())?;
        if data.is_null() {
            return Err(refused());
        }
        // SAFETY: кодек отдал столько байт, и до следующего кадра они на месте.
        Ok((unsafe { std::slice::from_raw_parts(data.cast::<u8>(), length) }.to_vec(), key.as_bool()))
    }

    fn end(&mut self) {
        if std::mem::take(&mut self.begun) {
            // SAFETY: сжатие было начато и ещё не закончено.
            unsafe { ICSeqCompressFrameEnd(from_mut(&mut *self.choice.0)) }
            // Наше описание Windows освобождать не должна.
            self.choice.0.lpbiIn = self.kept;
        }
    }
}

impl Drop for Packer {
    fn drop(&mut self) {
        self.end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Старые кодеки не рассчитаны на работу из двух потоков сразу.
    static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Кодеки, которые есть в каждой Windows, сжимают кадры, и каждая часть начинается с ключевого.
    #[test]
    fn codecs_of_windows_pack_frames() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let size = [64, 48];
        let mut worked = Vec::new();
        for codec in [*b"msvc", *b"iyuv", *b"cvid"] {
            let Some(choice) = Choice::named(codec) else { continue };
            assert!(!choice.is_whole());
            let mut packer = Packer::new(choice, size, 30);
            for _ in 0..2 {
                let Ok(picture) = packer.begin() else { continue };
                let long = |at: usize| u32::from_le_bytes(picture[at..at + 4].try_into().unwrap());
                assert_eq!((long(4), long(8)), (64, 48));
                assert_ne!(long(16), 0, "у сжатого есть своё имя");
                let mut avi = crate::Avi::packed(std::io::Cursor::new(Vec::new()), size, 30, picture, None).unwrap();
                for n in 0..5u8 {
                    let image = image::RgbaImage::from_fn(64, 48, |x, y| image::Rgba([x as u8 * 4, y as u8 * 5, n * 40, 255]));
                    let (data, key) = packer.frame(&image).unwrap();
                    assert!(!data.is_empty() && data.len() <= 64 * 48 * 4 && (key || n > 0), "{n}: {}", data.len());
                    avi.ready(&data, key).unwrap();
                }
                avi.finish().unwrap();
                worked.push(codec);
            }
        }
        eprintln!("{:?}", worked.iter().map(|c| String::from_utf8_lossy(c)).collect::<Vec<_>>());
        assert!(!worked.is_empty() || Choice::named(*b"msvc").is_none());
    }

    #[test]
    fn a_wrong_frame_is_refused() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(choice) = Choice::named(*b"msvc") else { return };
        let mut packer = Packer::new(choice, [64, 48], 30);
        assert!(packer.frame(&image::RgbaImage::new(64, 48)).is_err(), "ещё не начато");
        packer.begin().unwrap();
        assert!(packer.frame(&image::RgbaImage::new(32, 48)).is_err());
    }
}
