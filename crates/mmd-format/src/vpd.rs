//! Файл позы VPD (Vocaloid Pose Data): текст в Shift-JIS со сдвигом и
//! поворотом костей относительно исходной позы и, в поздних версиях MMD,
//! с весами морфов.

use encoding_rs::SHIFT_JIS;

use crate::text::decode_sjis;

const SIGNATURE: &str = "Vocaloid Pose Data file";

#[derive(Clone, Debug, PartialEq)]
pub struct VpdBone {
    pub name: String,
    /// Сдвиг относительно исходной позы.
    pub translation: [f32; 3],
    /// Поворот: кватернион x, y, z, w.
    pub rotation: [f32; 4],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vpd {
    /// Имя файла модели, для которой поза записана. Ни на что не влияет.
    pub model: String,
    pub bones: Vec<VpdBone>,
    pub morphs: Vec<(String, f32)>,
}

/// Числа через запятую из строки вида `0.1,0.2,0.3;`.
fn numbers<const N: usize>(line: &str) -> Option<[f32; N]> {
    let mut out = [0.0; N];
    let mut parts = line.trim_end_matches(';').split(',');
    for slot in &mut out {
        *slot = parts.next()?.trim().parse().ok().filter(|v: &f32| v.is_finite())?;
    }
    parts.next().is_none().then_some(out)
}

/// Кусок строки без учёта больших и малых букв: `strip("bone3", "Bone")` — это `Some("3")`.
fn strip<'a>(text: &'a str, head: &str) -> Option<&'a str> {
    text.get(..head.len()).filter(|t| t.eq_ignore_ascii_case(head)).map(|_| &text[head.len()..])
}

/// Числа так, как их берёт PMX Editor: непонятное число — ноль, а недостающего он не прощает.
fn loose_numbers<const N: usize>(line: &str) -> Option<[f32; N]> {
    let (line, _) = line.split_once(';')?;
    let mut parts = line.splitn(N, ',');
    let mut out = [0.0; N];
    for slot in &mut out {
        *slot = parts.next()?.trim().parse().ok().filter(|v: &f32| v.is_finite()).unwrap_or(0.0);
    }
    Some(out)
}

impl Vpd {
    /// Прочитать снисходительно, как PMX Editor: блоки, которых не понять, пропускаются, остальные действуют.
    /// `None` — в файле нет заголовка позы.
    pub fn from_bytes_loosely(bytes: &[u8]) -> Option<Self> {
        Self::from_text_loosely(&decode_sjis(bytes))
    }

    pub fn from_text_loosely(text: &str) -> Option<Self> {
        let mut lines =
            text.lines().map(str::trim).skip_while(|line| strip(line, SIGNATURE).is_none()).skip(1).filter(|line| !line.is_empty());
        let mut vpd = Vpd { model: lines.next()?.split(';').next().unwrap_or("").trim().to_owned(), ..Vpd::default() };
        while let Some(line) = lines.next() {
            let Some((kind, name)) = line.split_once('{') else { continue };
            let (bone, name) = (strip(kind, "Bone").is_some(), name.trim().to_owned());
            if !bone && strip(kind, "Morph").is_none() {
                continue;
            }
            // Строки блока берутся из копии: испорченный блок не съедает следующего.
            let mut body = lines.clone();
            let mut next = || body.next().unwrap_or("");
            if bone {
                let (translation, rotation) = (loose_numbers::<3>(next()), loose_numbers::<4>(next()));
                let (Some(translation), Some(rotation), true) = (translation, rotation, next().starts_with('}')) else { continue };
                vpd.bones.push(VpdBone { name, translation, rotation });
            } else {
                let (Some([weight]), true) = (loose_numbers::<1>(next()), next().starts_with('}')) else { continue };
                vpd.morphs.push((name, weight));
            }
            lines = body;
        }
        Some(vpd)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        Self::from_text(&decode_sjis(bytes))
    }

    pub fn from_text(text: &str) -> Result<Self, String> {
        // Комментарии идут после «//» до конца строки; пустые строки ничего не значат.
        let mut lines = text.lines().map(|line| line.split("//").next().unwrap_or("").trim()).filter(|line| !line.is_empty());
        if lines.next() != Some(SIGNATURE) {
            return Err("это не файл позы VPD: нет строки «Vocaloid Pose Data file»".to_owned());
        }
        let mut vpd = Vpd { model: lines.next().unwrap_or("").trim_end_matches(';').to_owned(), ..Vpd::default() };
        // Число костей в заголовке не используется: считается то, что есть в файле на самом деле.
        let mut lines = lines.skip(1).peekable();
        while let Some(head) = lines.next() {
            let Some((kind, name)) = head.split_once('{') else {
                return Err(format!("непонятная строка «{head}»: ожидалось начало блока кости или морфа"));
            };
            let name = name.trim().to_owned();
            let mut body = Vec::new();
            for line in lines.by_ref() {
                if line.starts_with('}') {
                    break;
                }
                body.push(line);
            }
            if kind.starts_with("Bone") {
                let (Some(translation), Some(rotation)) =
                    (body.first().and_then(|l| numbers::<3>(l)), body.get(1).and_then(|l| numbers::<4>(l)))
                else {
                    return Err(format!("кость «{name}»: не удалось прочитать сдвиг и поворот"));
                };
                vpd.bones.push(VpdBone { name, translation, rotation });
            } else if kind.starts_with("Morph") {
                let Some([weight]) = body.first().and_then(|l| numbers::<1>(l)) else {
                    return Err(format!("морф «{name}»: не удалось прочитать вес"));
                };
                vpd.morphs.push((name, weight));
            } else {
                return Err(format!("неизвестный блок «{kind}»"));
            }
        }
        Ok(vpd)
    }

    /// Текст файла в Shift-JIS. Знаки, которых в этой кодировке нет, запишутся
    /// числовыми ссылками: MMD таких имён всё равно не поймёт.
    pub fn to_bytes(&self) -> Vec<u8> {
        SHIFT_JIS.encode(&self.to_text()).0.into_owned()
    }

    pub fn to_text(&self) -> String {
        let mut text = format!("{SIGNATURE}\r\n\r\n");
        let model = if self.model.is_empty() { "model.osm" } else { self.model.as_str() };
        text += &format!("{model};\t\t// 親ファイル名\r\n{};\t\t\t\t// 総ポーズボーン数\r\n\r\n", self.bones.len());
        for (n, bone) in self.bones.iter().enumerate() {
            let (t, r) = (bone.translation, bone.rotation);
            text += &format!("Bone{n}{{{}\r\n", bone.name);
            text += &format!("  {:.6},{:.6},{:.6};\t\t\t\t// trans x,y,z\r\n", t[0], t[1], t[2]);
            text += &format!("  {:.6},{:.6},{:.6},{:.6};\t\t// Quaternion x,y,z,w\r\n}}\r\n\r\n", r[0], r[1], r[2], r[3]);
        }
        for (n, (name, weight)) in self.morphs.iter().enumerate() {
            text += &format!("Morph{n}{{{name}\r\n  {weight:.6};\t\t\t\t// weight\r\n}}\r\n\r\n");
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pose_survives_writing_and_reading() {
        let vpd = Vpd {
            model: "初音ミク.osm".to_owned(),
            bones: vec![
                VpdBone { name: "右肩".to_owned(), translation: [0.0, 0.0, 0.0], rotation: [0.0, 0.0, 0.382683, 0.92388] },
                VpdBone { name: "センター".to_owned(), translation: [1.5, -2.25, 0.125], rotation: [0.0, 0.0, 0.0, 1.0] },
            ],
            morphs: vec![("あ".to_owned(), 0.75)],
        };
        let bytes = vpd.to_bytes();
        assert!(bytes.starts_with(b"Vocaloid Pose Data file\r\n"));
        assert!(std::str::from_utf8(&bytes).is_err(), "файл записан в Shift-JIS, а не в UTF-8");
        assert_eq!(Vpd::from_bytes(&bytes).unwrap(), vpd);
    }

    #[test]
    fn files_written_by_mmd_are_read() {
        // Так пишет сам MMD: табуляции, комментарии, пустые строки, блоков морфов нет.
        let text = "Vocaloid Pose Data file\r\n\r\nmiku.osm;\t\t// 親ファイル名\r\n1;\t\t\t\t// 総ポーズボーン数\r\n\r\n\
                    Bone0{左腕\r\n  0.000000,1.000000,-2.500000;\t\t\t\t// trans x,y,z\r\n  \
                    0.000000,0.600000,0.000000,0.800000;\t\t// Quatanion x,y,z,w\r\n}\r\n";
        let vpd = Vpd::from_bytes(&SHIFT_JIS.encode(text).0).unwrap();
        assert_eq!(vpd.model, "miku.osm");
        assert_eq!(vpd.bones, [VpdBone { name: "左腕".to_owned(), translation: [0.0, 1.0, -2.5], rotation: [0.0, 0.6, 0.0, 0.8] }]);
        assert!(vpd.morphs.is_empty());
    }

    #[test]
    fn the_editor_reads_what_it_can_of_a_spoilt_file() {
        // Оригинал ставит из такого файла две кости и морф; непонятное число у него — ноль.
        let text = "vocaloid pose data file\r\n\r\nm.osm;\r\n4;\r\n\r\nbone0{a\r\n  x1,2,3;\r\n  0,0,0,1;\r\n}\r\nBone1[b\r\n  1,1,1;\r\n  0,0,0,1;\r\n}\r\n\
                    Bone2{c\r\n  1,2;\r\n  0,0,0,1;\r\n}\r\nBone3{d\r\n  4,5,6; // c\r\n  0,0,1,0;\r\n}\r\nMORPH0{e\r\n  0.5;\r\n}\r\n";
        let vpd = Vpd::from_bytes_loosely(text.as_bytes()).unwrap();
        let bones: Vec<_> = vpd.bones.iter().map(|b| (b.name.as_str(), b.translation)).collect();
        assert_eq!(bones, [("a", [0.0, 2.0, 3.0]), ("d", [4.0, 5.0, 6.0])]);
        assert_eq!(vpd.morphs, [("e".to_owned(), 0.5)]);
        assert!(Vpd::from_bytes_loosely(b"Vocaloid Motion Data 0002").is_none());
    }

    #[test]
    fn other_files_and_broken_blocks_are_refused_with_a_reason() {
        assert!(Vpd::from_bytes(b"Vocaloid Motion Data 0002").unwrap_err().contains("не файл позы"));
        let broken = "Vocaloid Pose Data file\r\nm.osm;\r\n1;\r\nBone0{a\r\n  1,2;\r\n  0,0,0,1;\r\n}\r\n";
        assert!(Vpd::from_bytes(broken.as_bytes()).unwrap_err().contains("кость «a»"));
    }
}
