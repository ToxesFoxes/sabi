//! Шрифты самой Windows: окно их выбора и контуры букв, из которых прежний вид строит объёмный текст.

use std::sync::Arc;

use egui::{FontData, FontFamily, FontId};

/// Шрифт, каким его выбирают в окне Windows.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub name: String,
    /// Размер в пунктах.
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
}

impl Face {
    pub fn new(name: &str, size: f32) -> Self {
        Self { name: name.to_owned(), size, bold: false, italic: false }
    }

    /// Этот же шрифт для подписей программы. Пока он не загружен, а без Windows и всегда, — `usual`.
    pub fn id(&self, ctx: &egui::Context, size: f32, usual: FontId) -> FontId {
        let name = format!("{} {} {}", self.name, self.bold, self.italic);
        let family = FontFamily::Name(name.as_str().into());
        if ctx.fonts(|f| f.definitions().families.contains_key(&family)) {
            return FontId::new(size, family);
        }
        // Файл читается один раз: неудача тоже запоминается.
        let asked = egui::Id::unique(("шрифт", &name));
        if ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default(asked), true)) {
            return usual;
        }
        if let Some((data, index)) = system::file(self) {
            let mut fonts = ctx.fonts(|f| f.definitions().clone());
            let mut font = FontData::from_owned(data);
            font.index = index;
            fonts.font_data.insert(name.clone(), Arc::new(font));
            let rest = fonts.families.get(&usual.family).cloned().unwrap_or_default();
            fonts.families.insert(family, std::iter::once(name).chain(rest).collect());
            ctx.set_fonts(fonts);
            ctx.request_repaint();
        }
        usual
    }
}

/// Контур буквы: откуда начинается и отрезки; у кривой есть опорная точка.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loop {
    pub start: [f32; 2],
    pub steps: Vec<(Option<[f32; 2]>, [f32; 2])>,
}

/// Буква в долях высоты строки.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Letter {
    pub loops: Vec<Loop>,
    pub advance: f32,
}

/// Спросить шрифт в окне Windows. `None` — выбор отменён или у шрифта нет контуров.
pub fn ask(now: &Face) -> Option<Face> {
    system::ask(now)
}

/// Буквы строки. `None` — без Windows или у шрифта нет контуров.
pub fn letters(face: &Face, text: &str) -> Option<Vec<Letter>> {
    system::letters(face, text)
}

#[cfg(windows)]
mod system {
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateFontIndirectW, DEFAULT_CHARSET, DeleteDC, DeleteObject, FIXED, FW_BOLD, FW_NORMAL, GDI_ERROR, GGO_NATIVE,
        GLYPHMETRICS, GetDC, GetDeviceCaps, GetFontData, GetGlyphOutlineW, GetTextMetricsW, HDC, HFONT, HGDIOBJ, LOGFONTW, LOGPIXELSY,
        MAT2, ReleaseDC, SelectObject, TEXTMETRICW,
    };
    use windows::Win32::UI::Controls::Dialogs::{CF_EFFECTS, CF_INITTOLOGFONTSTRUCT, CF_SCREENFONTS, CHOOSEFONTW, ChooseFontW};

    use super::{Face, Letter, Loop};

    fn described(face: &Face, height: i32) -> LOGFONTW {
        let mut font = LOGFONTW {
            lfHeight: height,
            lfWeight: if face.bold { FW_BOLD.0 } else { FW_NORMAL.0 } as i32,
            lfItalic: u8::from(face.italic),
            lfCharSet: DEFAULT_CHARSET,
            ..Default::default()
        };
        // Последний знак остаётся нулём.
        font.lfFaceName.iter_mut().take(31).zip(face.name.encode_utf16()).for_each(|(to, from)| *to = from);
        font
    }

    /// Холст в памяти, на котором выбран шрифт.
    struct Canvas {
        dc: HDC,
        font: HFONT,
        before: HGDIOBJ,
    }

    impl Canvas {
        fn new(face: &Face, height: i32) -> Option<Self> {
            // SAFETY: описание шрифта живёт до конца вызова, а холст и шрифт освобождает `drop`.
            unsafe {
                let dc = CreateCompatibleDC(None);
                if dc.is_invalid() {
                    return None;
                }
                let font = CreateFontIndirectW(&described(face, height));
                Some(Self { dc, font, before: SelectObject(dc, font.into()) })
            }
        }
    }

    impl Drop for Canvas {
        fn drop(&mut self) {
            // SAFETY: всё это создано в `new` и больше никому не нужно.
            unsafe {
                SelectObject(self.dc, self.before);
                let _ = DeleteObject(self.font.into());
                let _ = DeleteDC(self.dc);
            }
        }
    }

    pub fn ask(now: &Face) -> Option<Face> {
        // SAFETY: экран отдаётся сразу же.
        let dots = unsafe {
            let screen = GetDC(None);
            let dots = GetDeviceCaps(Some(screen), LOGPIXELSY);
            ReleaseDC(None, screen);
            dots.max(1) as f32
        };
        let modal = crate::native::Modal::new();
        let mut font = described(now, -(now.size * dots / 72.0).round() as i32);
        let mut question = CHOOSEFONTW {
            lStructSize: size_of::<CHOOSEFONTW>() as u32,
            hwndOwner: modal.as_ref().map(|m| m.owner).unwrap_or_default(),
            lpLogFont: &mut font,
            Flags: CF_SCREENFONTS | CF_EFFECTS | CF_INITTOLOGFONTSTRUCT,
            ..Default::default()
        };
        // SAFETY: все указатели ведут в переменные, которые живут до конца вызова, размер указан верно.
        if !unsafe { ChooseFontW(&mut question) }.as_bool() {
            return None;
        }
        let length = font.lfFaceName.iter().position(|c| *c == 0).unwrap_or(font.lfFaceName.len());
        let chosen = Face {
            name: String::from_utf16_lossy(&font.lfFaceName[..length]),
            // Размер считается по целым точкам экрана: 28 становится 27,75, как и в PMX Editor.
            size: font.lfHeight.unsigned_abs() as f32 * 72.0 / dots,
            bold: font.lfWeight >= FW_BOLD.0 as i32,
            italic: font.lfItalic != 0,
        };
        letters(&chosen, "A").is_some().then_some(chosen)
    }

    /// Файл шрифта и номер внутри него.
    pub fn file(face: &Face) -> Option<(Vec<u8>, u32)> {
        const FAILED: u32 = GDI_ERROR as u32;
        const COLLECTION: u32 = u32::from_le_bytes(*b"ttcf");
        let canvas = Canvas::new(face, 2048)?;
        let read = |table: u32| {
            // SAFETY: без буфера вызов только сообщает размер, а потом пишет ровно в буфер этого размера.
            unsafe {
                let size = GetFontData(canvas.dc, table, 0, None, 0);
                if size == FAILED || size == 0 {
                    return None;
                }
                let mut data = vec![0u8; size as usize];
                (GetFontData(canvas.dc, table, 0, Some(data.as_mut_ptr().cast()), size) == size).then_some(data)
            }
        };
        let Some(all) = read(COLLECTION) else { return Some((read(0)?, 0)) };
        // Сам шрифт начинается там, где до конца файла остаётся столько, сколько о нём сообщили.
        // SAFETY: без буфера вызов только сообщает размер.
        let start = all.len().checked_sub(unsafe { GetFontData(canvas.dc, 0, 0, None, 0) } as usize)?;
        let index = all.get(12..)?.as_chunks::<4>().0.iter().position(|at| u32::from_be_bytes(*at) as usize == start)?;
        Some((all, index as u32))
    }

    pub fn letters(face: &Face, text: &str) -> Option<Vec<Letter>> {
        // Высота строки в точках: с ней контуры почти не округляются.
        let canvas = Canvas::new(face, 4096)?;
        let mut metrics = TEXTMETRICW::default();
        // SAFETY: запись живёт до конца вызова.
        unsafe { GetTextMetricsW(canvas.dc, &mut metrics) }.ok().ok()?;
        let scale = 1.0 / metrics.tmHeight.max(1) as f32;
        text.encode_utf16().map(|c| letter(&canvas, c, scale)).collect()
    }

    fn letter(canvas: &Canvas, code: u16, scale: f32) -> Option<Letter> {
        let one = FIXED { fract: 0, value: 1 };
        let same = MAT2 { eM11: one, eM22: one, ..Default::default() };
        let (kind, mut metrics) = (GGO_NATIVE, GLYPHMETRICS::default());
        // SAFETY: без буфера вызов только сообщает размер, а потом пишет ровно в буфер этого размера.
        let data = unsafe {
            let size = GetGlyphOutlineW(canvas.dc, u32::from(code), kind, &mut metrics, 0, None, &same);
            if size == GDI_ERROR as u32 {
                return None;
            }
            let mut data = vec![0u8; size as usize];
            if size > 0 {
                let written = GetGlyphOutlineW(canvas.dc, u32::from(code), kind, &mut metrics, size, Some(data.as_mut_ptr().cast()), &same);
                if written == GDI_ERROR as u32 {
                    return None;
                }
            }
            data
        };
        Some(Letter { loops: loops(&data, scale), advance: f32::from(metrics.gmCellIncX) * scale })
    }

    /// Разобрать записи `TTPOLYGONHEADER` и `TTPOLYCURVE`, идущие подряд.
    fn loops(data: &[u8], scale: f32) -> Vec<Loop> {
        let half = |at: usize| data.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        let fixed = |at: usize| (f32::from(half(at + 2) as i16) + f32::from(half(at)) / 65536.0) * scale;
        let point = |at: usize| [fixed(at), fixed(at + 4)];
        let mut found = Vec::new();
        let mut from = 0;
        while from + 16 <= data.len() {
            let whole = usize::from(half(from)) | usize::from(half(from + 2)) << 16;
            let end = (from + whole.max(16)).min(data.len());
            let mut contour = Loop { start: point(from + 8), steps: Vec::new() };
            let mut at = from + 16;
            while at + 4 <= end {
                let (kind, count) = (half(at), usize::from(half(at + 2)));
                let points: Vec<[f32; 2]> = (0..count).map(|n| point(at + 4 + n * 8)).collect();
                if kind == 1 {
                    contour.steps.extend(points.iter().map(|p| (None, *p)));
                } else {
                    // Между соседними опорными точками кривая проходит ровно посередине.
                    for (n, pair) in points.windows(2).enumerate() {
                        let to = if n + 2 == count { pair[1] } else { [0, 1].map(|k| (pair[0][k] + pair[1][k]) * 0.5) };
                        contour.steps.push((Some(pair[0]), to));
                    }
                }
                at += 4 + count * 8;
            }
            found.push(contour);
            from = end;
        }
        found
    }
}

#[cfg(not(windows))]
mod system {
    use super::{Face, Letter};

    pub fn ask(_: &Face) -> Option<Face> {
        None
    }

    pub fn file(_: &Face) -> Option<(Vec<u8>, u32)> {
        None
    }

    pub fn letters(_: &Face, _: &str) -> Option<Vec<Letter>> {
        None
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn letters_come_from_windows_in_shares_of_the_line() {
        let near = |a: [f32; 2], b: [f32; 2]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3);
        let face = Face::new("Microsoft Sans Serif", 28.0);
        let found = letters(&face, "l o").unwrap();
        assert_eq!(found.iter().map(|l| l.loops.len()).collect::<Vec<_>>(), [1, 0, 2]);
        assert!(found.iter().all(|l| l.advance > 0.1));
        // Числа — те же, что у D3DXCreateText с этим шрифтом.
        let places: Vec<[f32; 2]> = found[0].loops[0].steps.iter().map(|s| s.1).collect();
        assert!(places.iter().any(|p| near(*p, [0.14146, 0.63229])), "{places:?}");
        let curves = &found[2].loops[0].steps;
        assert!(curves.iter().any(|s| s.0.is_some_and(|c| near(c, [0.4602, 0.34288]))), "{curves:?}");
        // Наклонный сдвинут вбок на высоте.
        let italic = letters(&Face { italic: true, ..face }, "l").unwrap();
        assert!(italic[0].loops[0].steps.iter().any(|s| s.1[0] > 0.3));
    }

    #[test]
    fn a_font_in_a_collection_is_found_by_its_place() {
        let (data, index) = system::file(&Face::new("MS PGothic", 9.0)).unwrap();
        assert!(data.starts_with(b"ttcf") && index > 0);
        let (data, index) = system::file(&Face::new("Microsoft Sans Serif", 9.0)).unwrap();
        assert!(!data.starts_with(b"ttcf") && index == 0);
    }
}
