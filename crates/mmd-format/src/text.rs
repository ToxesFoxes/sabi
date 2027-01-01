//! Строки старых форматов MMD: кодировка Shift-JIS в полях постоянной длины.

use std::fmt;

use encoding_rs::SHIFT_JIS;

/// Раскодировать Shift-JIS. Повреждённые символы заменяются знаком «�».
pub fn decode_sjis(bytes: &[u8]) -> String {
    SHIFT_JIS.decode_without_bom_handling(bytes).0.into_owned()
}

/// Закодировать в Shift-JIS не длиннее `limit` байт. Строка обрезается по
/// границе символа; символы, которых в кодировке нет, заменяются на «?».
pub fn encode_sjis(text: &str, limit: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(limit.min(text.len() * 2));
    let mut buffer = [0u8; 4];
    for ch in text.chars() {
        let (encoded, _, unmappable) = SHIFT_JIS.encode(ch.encode_utf8(&mut buffer));
        let bytes: &[u8] = if unmappable { b"?" } else { &encoded };
        if out.len() + bytes.len() > limit {
            break;
        }
        out.extend_from_slice(bytes);
    }
    out
}

/// Текст из файла: UTF-8 (с меткой или без), иначе Shift-JIS.
pub fn decode_any(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    std::str::from_utf8(bytes).map_or_else(|_| decode_sjis(bytes), str::to_owned)
}

/// Раскодировать файл в названной кодировке: UTF-8 или Shift-JIS. Метка в начале файла важнее названной.
pub fn decode_named(bytes: &[u8], utf8: bool) -> String {
    let wide = |bytes: &[u8], read: fn([u8; 2]) -> u16| {
        String::from_utf16_lossy(&bytes.as_chunks::<2>().0.iter().map(|pair| read(*pair)).collect::<Vec<_>>())
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => wide(rest, u16::from_be_bytes),
        _ if utf8 => String::from_utf8_lossy(bytes).into_owned(),
        _ => decode_sjis(bytes),
    }
}

/// Весь текст в Shift-JIS; `None`, если в нём есть знаки, которых в этой кодировке нет.
pub fn encode_sjis_text(text: &str) -> Option<Vec<u8>> {
    let (encoded, _, unmappable) = SHIFT_JIS.encode(text);
    (!unmappable).then(|| encoded.into_owned())
}

/// Можно ли записать строку в Shift-JIS без потерь и уложиться в `limit` байт.
pub fn fits_sjis(text: &str, limit: usize) -> bool {
    let (encoded, _, unmappable) = SHIFT_JIS.encode(text);
    !unmappable && encoded.len() <= limit
}

/// Поле постоянной длины, как оно лежит в файле. Хранятся сами байты, а не
/// раскодированная строка: после конца строки MMD оставляет в поле мусор, и
/// без него файл не получится записать байт в байт.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct FixedText<const N: usize>(pub [u8; N]);

impl<const N: usize> FixedText<N> {
    /// Поле с данным текстом, дополненное нулями.
    pub fn new(text: &str) -> Self {
        let mut bytes = [0u8; N];
        let encoded = encode_sjis(text, N);
        bytes[..encoded.len()].copy_from_slice(&encoded);
        Self(bytes)
    }

    /// То же, но длинное имя обрывается ровно на границе поля, хоть посреди знака: так пишет MMD. С именем, обрезанным
    /// по целым знакам, кость «右前スカート裾先» в движении стала бы своей соседкой «右前スカート裾».
    pub fn cut(text: &str) -> Self {
        let mut bytes = encode_sjis(text, text.len() * 2);
        bytes.resize(N, 0);
        Self(std::array::from_fn(|i| bytes[i]))
    }

    /// Текст до первого нулевого байта.
    pub fn text(&self) -> String {
        let end = self.0.iter().position(|b| *b == 0).unwrap_or(N);
        decode_sjis(&self.0[..end])
    }
}

impl<const N: usize> Default for FixedText<N> {
    fn default() -> Self {
        Self([0; N])
    }
}

impl<const N: usize> fmt::Debug for FixedText<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.text())
    }
}

impl<const N: usize> From<&str> for FixedText<N> {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

/// Ошибка разбора PMD или VMD.
#[derive(Clone, Debug, PartialEq)]
pub struct FormatError {
    pub offset: usize,
    pub message: String,
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (смещение 0x{:X})", self.message, self.offset)
    }
}

impl std::error::Error for FormatError {}

/// Чтение из памяти с проверкой границ.
pub(crate) struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
    /// Что сейчас читается — для сообщения об ошибке.
    pub what: &'static str,
}

impl<'a> Cursor<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0, what: "заголовок" }
    }

    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    pub fn at_end(&self) -> bool {
        self.pos >= self.data.len()
    }

    pub fn error(&self, message: impl Into<String>) -> FormatError {
        FormatError { offset: self.pos, message: message.into() }
    }

    pub fn take(&mut self, n: usize) -> Result<&'a [u8], FormatError> {
        if n > self.remaining() {
            return Err(self.error(format!("файл обрывается: раздел «{}», нужно ещё {n} байт, осталось {}", self.what, self.remaining())));
        }
        let slice = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    pub fn rest(&mut self) -> &'a [u8] {
        let slice = &self.data[self.pos..];
        self.pos = self.data.len();
        slice
    }

    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], FormatError> {
        let mut out = [0u8; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    pub fn fixed<const N: usize>(&mut self) -> Result<FixedText<N>, FormatError> {
        Ok(FixedText(self.array()?))
    }

    pub fn u8(&mut self) -> Result<u8, FormatError> {
        Ok(self.take(1)?[0])
    }

    pub fn u16(&mut self) -> Result<u16, FormatError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub fn u32(&mut self) -> Result<u32, FormatError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub fn f32(&mut self) -> Result<f32, FormatError> {
        Ok(f32::from_le_bytes(self.array()?))
    }

    pub fn floats<const N: usize>(&mut self) -> Result<[f32; N], FormatError> {
        let bytes = self.take(4 * N)?;
        let mut out = [0.0f32; N];
        for (value, chunk) in out.iter_mut().zip(bytes.as_chunks::<4>().0) {
            *value = f32::from_le_bytes(*chunk);
        }
        Ok(out)
    }

    /// Счётчик элементов с проверкой, что столько элементов вообще помещается в остатке файла.
    pub fn count(&mut self, declared: usize, item_size: usize) -> Result<usize, FormatError> {
        let fits = self.remaining() / item_size.max(1);
        if declared > fits {
            return Err(
                self.error(format!("раздел «{}»: заявлено {declared} элементов, а в остатке файла поместится не больше {fits}", self.what))
            );
        }
        Ok(declared)
    }
}

/// Запись в память.
#[derive(Default)]
pub(crate) struct Sink(pub Vec<u8>);

impl Sink {
    pub fn bytes(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes);
    }
    pub fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    pub fn u16(&mut self, v: u16) {
        self.bytes(&v.to_le_bytes());
    }
    pub fn u32(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes());
    }
    pub fn f32(&mut self, v: f32) {
        self.bytes(&v.to_le_bytes());
    }
    pub fn floats(&mut self, values: &[f32]) {
        for v in values {
            self.f32(*v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn japanese_names_survive_a_round_trip() {
        let field: FixedText<20> = "左ひざ".into();
        assert_eq!(field.text(), "左ひざ");
        assert_eq!(&field.0[..6], &[0x8D, 0xB6, 0x82, 0xD0, 0x82, 0xB4]);
        assert!(field.0[6..].iter().all(|b| *b == 0));
    }

    #[test]
    fn the_mark_of_a_file_beats_the_named_encoding() {
        assert_eq!(decode_named(&[0x8D, 0xB6], false), "左");
        assert_eq!(decode_named("左".as_bytes(), true), "左");
        assert_eq!(decode_named(&[0xEF, 0xBB, 0xBF, 0xE5, 0xB7, 0xA6], false), "左");
        assert_eq!(decode_named(&[0xFF, 0xFE, 0xE6, 0x5D], false), "左");
        assert_eq!(decode_named(&[0xFE, 0xFF, 0x5D, 0xE6, 0x00], true), "左");
    }

    #[test]
    fn long_names_are_cut_at_a_character_boundary() {
        // Каждый знак занимает два байта: в 15 байт помещается семь знаков, а не семь с половиной.
        let field: FixedText<15> = "あいうえおかきくけこ".into();
        assert_eq!(field.text(), "あいうえおかき");
        assert_eq!(field.0[14], 0);
        assert!(fits_sjis("あいうえおかき", 15));
        assert!(!fits_sjis("あいうえおかきく", 15));
    }

    #[test]
    fn text_after_the_terminator_is_kept_but_not_shown() {
        let mut field: FixedText<8> = "ab".into();
        field.0[3..].copy_from_slice(&[0xFD; 5]);
        assert_eq!(field.text(), "ab");
        assert_eq!(field.0, [b'a', b'b', 0, 0xFD, 0xFD, 0xFD, 0xFD, 0xFD]);
    }

    #[test]
    fn characters_missing_from_shift_jis_are_replaced() {
        // Кириллица в Shift-JIS есть, эмодзи нет.
        assert_eq!(FixedText::<20>::new("кость").text(), "кость");
        assert_eq!(FixedText::<20>::new("a🙂b").text(), "a?b");
        assert!(!fits_sjis("a🙂b", 20));
    }
}
