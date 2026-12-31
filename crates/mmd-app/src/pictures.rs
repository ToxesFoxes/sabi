//! Файлы картинок, которые знает MMD: фон и «render to picture file».

use std::io::Write;
use std::path::Path;

use image::{DynamicImage, ImageFormat, RgbaImage};

/// Сохраняется ли в таком файле прозрачность.
pub fn keeps_alpha(path: &Path) -> bool {
    !["jpg", "jpeg", "bmp", "dib", "pfm", "hdr"].contains(&kind(path).as_str())
}

fn kind(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Прочитать картинку: род файла виден по его началу, и только у TGA начала нет.
pub fn read(data: &[u8]) -> Option<DynamicImage> {
    if let Ok(image) = image::load_from_memory(data) {
        return Some(image);
    }
    match data {
        [b'D', b'D', b'S', b' ', ..] => dds(data),
        [b'P', b'F' | b'f', ..] => pfm(data),
        // DIB — это BMP без заголовка файла: первым идёт размер описания.
        [40 | 108 | 124, 0, 0, 0, ..] => {
            let bitmap = image::codecs::bmp::BmpDecoder::new_without_file_header(std::io::Cursor::new(data)).ok()?;
            DynamicImage::from_decoder(bitmap).ok()
        }
        _ => image::load_from_memory_with_format(data, ImageFormat::Tga).ok(),
    }
}

/// Записать картинку в том виде, какой назван расширением.
pub fn write(image: RgbaImage, path: &Path) -> Result<(), String> {
    let failed = |e: &dyn std::fmt::Display| t!("не удалось сохранить: {}", e);
    let kind = kind(path);
    let alpha = keeps_alpha(path);
    if alpha && kind != "dds" {
        return image.save(path).map_err(|e| failed(&e));
    }
    let size = image.dimensions();
    let mut data = Vec::new();
    match kind.as_str() {
        "dds" => data = to_dds(&image),
        "pfm" => data = to_pfm(&image),
        kind => {
            let rgb = DynamicImage::ImageRgba8(image).to_rgb8();
            let done = match kind {
                "bmp" | "dib" => rgb.write_to(&mut std::io::Cursor::new(&mut data), ImageFormat::Bmp),
                "hdr" => {
                    let points: Vec<_> = rgb.pixels().map(|p| image::Rgb(p.0.map(|v| f32::from(v) / 255.0))).collect();
                    image::codecs::hdr::HdrEncoder::new(&mut data).encode(&points, size.0 as usize, size.1 as usize)
                }
                _ => image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 95).encode_image(&rgb),
            };
            done.map_err(|e| failed(&e))?;
        }
    }
    std::fs::write(path, data).map_err(|e| failed(&e))
}

const DDS_HEADER: usize = 128;

/// DDS без сжатия, 32 бита на точку. Сжатые читает сама библиотека картинок.
fn to_dds(image: &RgbaImage) -> Vec<u8> {
    let (width, height) = image.dimensions();
    let mut out = b"DDS ".to_vec();
    // Описание: какие поля заполнены, размер, длина строки.
    let head = [124, 0x100F, height, width, width * 4, 0, 0];
    let format = [32, 0x41, 0, 32, 0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000];
    // Простая текстура без уменьшенных копий.
    let caps = [0x1000, 0, 0, 0, 0];
    for number in head.into_iter().chain([0; 11]).chain(format).chain(caps) {
        out.extend(u32::to_le_bytes(number));
    }
    out.extend(image.pixels().flat_map(|p| [p[2], p[1], p[0], p[3]]));
    out
}

fn dds(data: &[u8]) -> Option<DynamicImage> {
    let number = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let (height, width, flags, bits) = (number(12)?, number(16)?, number(80)?, number(88)?);
    let step = bits as usize / 8;
    if flags & 0x4 != 0 || !matches!(bits, 8 | 16 | 24 | 32) {
        return None;
    }
    let length = (width as usize).checked_mul(height as usize)?.checked_mul(step)?;
    let body = data.get(DDS_HEADER..DDS_HEADER.checked_add(length)?)?;
    let [red, green, blue, alpha] = [number(92)?, number(96)?, number(100)?, number(104)?];
    let part = |value: u32, mask: u32| {
        let top = u64::from(mask >> mask.trailing_zeros().min(31));
        (u64::from((value & mask) >> mask.trailing_zeros().min(31)) * 255 / top.max(1)) as u8
    };
    // У серых картинок маска одна.
    let grey = flags & 0x2_0000 != 0;
    let mut pixels = Vec::with_capacity(length / step * 4);
    for point in body.chunks_exact(step) {
        let value = point.iter().rev().fold(0, |sum, byte| sum << 8 | u32::from(*byte));
        let own = if grey { [red; 3] } else { [red, green, blue] };
        pixels.extend(own.map(|mask| part(value, mask)));
        pixels.push(if alpha == 0 { 255 } else { part(value, alpha) });
    }
    RgbaImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgba8)
}

/// PFM: три дробных числа на точку, строки снизу вверх.
fn to_pfm(image: &RgbaImage) -> Vec<u8> {
    let mut out = Vec::new();
    let _ = write!(out, "PF\n{} {}\n-1.0\n", image.width(), image.height());
    for row in image.rows().rev() {
        for point in row {
            out.extend(point.0[..3].iter().flat_map(|v| (f32::from(*v) / 255.0).to_le_bytes()));
        }
    }
    out
}

fn pfm(data: &[u8]) -> Option<DynamicImage> {
    // Четыре слова заголовка, после последнего — один пробел или перевод строки.
    let (mut words, mut at) = (Vec::new(), 0);
    while words.len() < 4 {
        let length = data.get(at..)?.iter().take(64).position(u8::is_ascii_whitespace)?;
        if length > 0 {
            words.push(std::str::from_utf8(&data[at..at + length]).ok()?);
        }
        at += length + 1;
    }
    let (width, height): (u32, u32) = (words[1].parse().ok()?, words[2].parse().ok()?);
    let little = words[3].parse::<f32>().ok()? < 0.0;
    let parts = if words[0] == "PF" { 3 } else { 1 };
    let row = (width as usize).checked_mul(parts * 4)?;
    let body = data.get(at..at.checked_add(row.checked_mul(height as usize)?)?)?;
    if row == 0 {
        return None;
    }
    let mut pixels = Vec::with_capacity(body.len());
    for line in body.chunks_exact(row).rev() {
        for point in line.chunks_exact(parts * 4) {
            let value = |i: usize| {
                let bytes = [0, 1, 2, 3].map(|b| point[(i % parts) * 4 + b]);
                let number = if little { f32::from_le_bytes(bytes) } else { f32::from_be_bytes(bytes) };
                (number.clamp(0.0, 1.0) * 255.0).round() as u8
            };
            pixels.extend([value(0), value(1), value(2), 255]);
        }
    }
    RgbaImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgba8)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Картинка, у которой видно и верх, и лево, и прозрачность.
    fn sample() -> RgbaImage {
        RgbaImage::from_fn(5, 3, |x, y| image::Rgba([x as u8 * 50, y as u8 * 100, 200, if x == 0 { 51 } else { 255 }]))
    }

    #[test]
    fn every_kind_of_file_is_written_and_read_back() {
        let folder = std::env::temp_dir().join(format!("sabi-pictures-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for kind in ["png", "dds", "bmp", "dib", "pfm", "hdr", "jpg"] {
            let path = folder.join(format!("a.{kind}"));
            write(sample(), &path).unwrap();
            let back = read(&std::fs::read(&path).unwrap()).unwrap_or_else(|| panic!("{kind}")).to_rgba8();
            assert_eq!(back.dimensions(), (5, 3), "{kind}");
            // HDR хранит цвет приближённо, а JPEG — ещё грубее.
            let slack = match kind {
                "jpg" => 90,
                "hdr" => 2,
                _ => 0,
            };
            for (now, was) in back.pixels().zip(sample().pixels()) {
                assert!((0..3).all(|i| now[i].abs_diff(was[i]) <= slack), "{kind}: {now:?} {was:?}");
                assert_eq!(now[3], if keeps_alpha(&path) { was[3] } else { 255 }, "{kind}");
            }
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn files_without_a_signature_are_read() {
        let mut data = Vec::new();
        sample().write_to(&mut std::io::Cursor::new(&mut data), ImageFormat::Tga).unwrap();
        assert_eq!(read(&data).unwrap().to_rgba8(), sample());
        // DIB без заголовка файла.
        let mut data = Vec::new();
        let solid = DynamicImage::ImageRgba8(sample()).to_rgb8();
        solid.write_to(&mut std::io::Cursor::new(&mut data), ImageFormat::Bmp).unwrap();
        assert_eq!(read(&data[14..]).unwrap().to_rgb8(), solid);
        // 16 бит на точку: 5, 6 и 5.
        let mut data = to_dds(&RgbaImage::new(1, 1));
        for (at, value) in [(80, 0x40u32), (88, 16), (92, 0xF800), (96, 0x07E0), (100, 0x001F), (104, 0)] {
            data[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        data[128..130].copy_from_slice(&0xF81Fu16.to_le_bytes());
        assert_eq!(read(&data).unwrap().to_rgba8()[(0, 0)].0, [255, 0, 255, 255]);
        // Обрезанный и пустой файлы — не картинки.
        for bad in [&data[..100], b"PF\n9 9\n-1.0\nabc", b"", b"DDS "] {
            assert!(read(bad).is_none());
        }
    }
}
