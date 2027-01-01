//! Движения губ по нотам VOCALOID: файл VSQ — это MIDI, внутри которого лежит текст с нотами и слогами.

use std::collections::HashMap;
use std::path::Path;

use mmd_scene::Studio;

use crate::i18n::own;

/// Нота: с какой по какую секунду и какой гласной открыт рот.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub from: f32,
    pub to: f32,
    /// Номер в `MOUTHS`; `None` — рот закрыт («ん»).
    pub vowel: Option<usize>,
}

const MOUTHS: [&str; 5] = ["あ", "い", "う", "え", "お"];

pub fn load(path: &Path) -> Result<Vec<Note>, String> {
    let data = std::fs::read(path).map_err(|e| t!("не удалось прочитать файл: {}", e))?;
    let notes = parse(&data).ok_or(own!("разбор", "это не файл VSQ"))?;
    if notes.is_empty() { Err(t!("в файле нет нот со словами").into()) } else { Ok(notes) }
}

struct Track {
    text: Vec<u8>,
    /// Смена темпа: такт и микросекунды на четверть.
    tempo: Vec<(u32, u32)>,
}

fn variable(data: &[u8], at: &mut usize) -> Option<u32> {
    let mut value = 0u32;
    for _ in 0..4 {
        let byte = *data.get(*at)?;
        *at += 1;
        value = value << 7 | u32::from(byte & 0x7F);
        if byte < 0x80 {
            break;
        }
    }
    Some(value)
}

fn track(data: &[u8]) -> Option<Track> {
    let (mut at, mut time, mut status) = (0, 0u32, 0u8);
    let mut out = Track { text: Vec::new(), tempo: Vec::new() };
    while at < data.len() {
        time = time.saturating_add(variable(data, &mut at)?);
        if *data.get(at)? >= 0x80 {
            status = data[at];
            at += 1;
        }
        match status {
            0xFF => {
                let kind = *data.get(at)?;
                at += 1;
                let length = variable(data, &mut at)? as usize;
                let body = data.get(at..at.checked_add(length)?)?;
                at += length;
                match (kind, body) {
                    (0x51, [a, b, c]) => out.tempo.push((time, u32::from_be_bytes([0, *a, *b, *c]))),
                    // Кусок текста начинается с номера: «DM:0012:».
                    (0x01, _) => {
                        let start = body.iter().enumerate().filter(|(_, b)| **b == b':').nth(1).map_or(0, |(i, _)| i + 1);
                        out.text.extend(&body[start..]);
                    }
                    (0x2F, _) => break,
                    _ => {}
                }
            }
            0xF0 | 0xF7 => at += variable(data, &mut at)? as usize,
            0xC0..=0xDF => at += 1,
            _ => at += 2,
        }
    }
    Some(out)
}

fn parse(data: &[u8]) -> Option<Vec<Note>> {
    if data.get(..4)? != b"MThd" {
        return None;
    }
    let division = u32::from(u16::from_be_bytes([*data.get(12)?, *data.get(13)?])).max(1);
    let (mut at, mut tracks) = (14, Vec::new());
    while let Some(b"MTrk") = data.get(at..at + 4) {
        let size = u32::from_be_bytes(data.get(at + 4..at + 8)?.try_into().ok()?) as usize;
        let end = (at + 8).saturating_add(size).min(data.len());
        tracks.push(track(&data[at + 8..end])?);
        at = end;
    }
    let mut tempo: Vec<(u32, u32)> = tracks.iter().flat_map(|t| t.tempo.clone()).collect();
    tempo.sort_unstable();
    let seconds = |tick: u32| {
        let (mut from, mut speed, mut sum) = (0u32, 500_000u32, 0f64);
        for &(at, next) in tempo.iter().take_while(|(at, _)| *at <= tick) {
            sum += f64::from(at - from) * f64::from(speed);
            (from, speed) = (at, next);
        }
        ((sum + f64::from(tick - from) * f64::from(speed)) / f64::from(division) / 1e6) as f32
    };
    let mut notes = Vec::new();
    for track in tracks.iter().filter(|t| !t.text.is_empty()) {
        notes = lyrics(&mmd_format::text::decode_any(&track.text), &seconds);
        if !notes.is_empty() {
            // Поёт первая дорожка со словами.
            break;
        }
    }
    Some(notes)
}

fn lyrics(text: &str, seconds: &dyn Fn(u32) -> f32) -> Vec<Note> {
    let mut parts: HashMap<&str, Vec<(&str, &str)>> = HashMap::new();
    let mut part = "";
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            part = name;
        } else if let Some((key, value)) = line.split_once('=') {
            parts.entry(part).or_default().push((key, value));
        }
    }
    let get = |part: &str, key: &str| parts.get(part).and_then(|p| p.iter().find(|(k, _)| *k == key)).map(|(_, v)| *v);
    let mut notes = Vec::new();
    for (tick, id) in parts.get("EventList").into_iter().flatten() {
        let (Ok(tick), Some("Anote")) = (tick.parse::<u32>(), get(id, "Type")) else { continue };
        let length: u32 = get(id, "Length").and_then(|l| l.parse().ok()).unwrap_or(0);
        // Слог записан так: "か","k a",0.000000,64,0,0 — нужен звук во вторых кавычках.
        let sound = get(id, "LyricHandle").and_then(|h| get(h, "L0")).and_then(|l| l.split('"').nth(3)).unwrap_or("");
        let vowel = sound.split_whitespace().rev().find_map(|s| match s {
            "a" => Some(0),
            "i" => Some(1),
            "M" | "u" => Some(2),
            "e" => Some(3),
            "o" => Some(4),
            _ => None,
        });
        notes.push(Note { from: seconds(tick), to: seconds(tick.saturating_add(length)), vowel });
    }
    notes
}

/// Какого звука нет среди морфов модели. Без «э» MMD обходится.
pub fn lacks(studio: &Studio) -> Option<&'static str> {
    let asset = &studio.model()?.asset;
    let letters = [(0, own!("губы", "a")), (1, own!("губы", "i")), (2, own!("губы", "u")), (4, own!("губы", "o"))];
    letters.into_iter().find(|(i, _)| asset.morph(MOUTHS[*i]).is_none()).map(|(_, name)| name)
}

/// Поставить ключи рта, как в MMD: секунды нот — это кадры сцены, а кадры дробью не округляются.
/// Вместо прежних выбранными становятся новые ключи. Возвращает, сколько ключей поставлено и где кончается последняя нота.
pub fn apply_classic(studio: &mut Studio, notes: &[Note]) -> (usize, u32) {
    studio.clear_key_selection();
    let frame = |seconds: f32| (seconds * crate::sound::FPS) as u32;
    let end = notes.last().map_or(0, |n| frame(n.to));
    let Some(m) = studio.model_mut() else { return (0, end) };
    let asset = m.asset.clone();
    let mut count = 0;
    for note in notes {
        // Своего «э» у MMD нет: это «а» и «и» пополам.
        let mouths: &[(&str, f32)] = match note.vowel {
            Some(0) => &[("あ", 0.7)],
            Some(1) => &[("い", 0.6)],
            Some(2) => &[("う", 1.0)],
            Some(3) => &[("あ", 0.5), ("い", 0.3)],
            Some(_) => &[("お", 1.0)],
            None => continue,
        };
        let (from, to) = (frame(note.from), frame(note.to));
        for (name, weight) in mouths {
            let Some(morph) = asset.morph(name) else { continue };
            for (at, value) in [(from.saturating_sub(2), 0.0), (from, *weight), (to.saturating_sub(2), *weight), (to, 0.0)] {
                m.morphs[morph].set_chosen(at, value);
                count += 1;
            }
        }
    }
    studio.refresh();
    (count, end)
}

/// Поставить ключи рта, начиная с текущего кадра. Возвращает, сколько их поставлено.
pub fn apply(studio: &mut Studio, notes: &[Note]) -> usize {
    let start = studio.at();
    let Some(m) = studio.model_mut() else { return 0 };
    let asset = m.asset.clone();
    let mouths = MOUTHS.map(|name| asset.morph(name));
    let mut count = 0;
    let mut put = |morph: usize, frame: u32, weight: f32| {
        // Нота, начавшаяся сразу после прошлой, важнее её конца.
        if weight > 0.0 || m.morphs[morph].get(frame).is_none_or(|k| k.value == 0.0) {
            m.morphs[morph].set(frame, weight);
            count += 1;
        }
    };
    for note in notes {
        let Some(morph) = note.vowel.and_then(|v| mouths[v]) else { continue };
        let [from, to] = [note.from, note.to].map(|s| start + (s * crate::sound::FPS).round() as u32);
        let to = to.max(from + 2);
        put(morph, from.saturating_sub(1), 0.0);
        put(morph, from + 1, 0.8);
        if to > from + 3 {
            put(morph, to - 2, 0.6);
        }
        put(morph, to, 0.0);
    }
    studio.refresh();
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Кадры, громкости и «э» — как в MMD; текущий кадр ни при чём, а выбраны вместо прежних новые ключи.
    #[test]
    fn mouths_open_as_in_mmd() {
        use mmd_format::pmx::{Morph, MorphOffsets, MorphPanel, Pmx};
        let mouth = |name: &str| Morph {
            name: name.into(),
            name_en: String::new(),
            panel: MorphPanel::Mouth,
            offsets: MorphOffsets::Vertex(Vec::new()),
        };
        let pmx = Pmx { morphs: ["あ", "い", "え"].map(mouth).into(), ..Default::default() };
        let mut studio = Studio::new();
        studio.add_model(mmd_scene::Asset::new("x.pmx".into(), pmx));
        studio.model_mut().unwrap().morphs[2].set(5, 1.0);
        studio.model_mut().unwrap().morphs[2].select(true, |_| true);
        studio.seek(100.0);
        let note = |from, to, vowel| Note { from, to, vowel };
        let notes = [note(0.0, 0.66, Some(0)), note(1.0, 2.0, Some(3)), note(3.0, 3.5, None)];
        assert_eq!(apply_classic(&mut studio, &notes), (12, 105));
        let m = studio.model().unwrap();
        let keys = |i: usize| m.morphs[i].keys().map(|(f, k)| (f, k.value)).collect::<Vec<_>>();
        assert_eq!(keys(0), [(0, 0.7), (17, 0.7), (19, 0.0), (28, 0.0), (30, 0.5), (58, 0.5), (60, 0.0)]);
        assert_eq!(keys(1), [(0, 0.0), (28, 0.0), (30, 0.3), (58, 0.3), (60, 0.0)]);
        assert_eq!(keys(2), [(0, 0.0), (5, 1.0)], "свой «э» MMD не трогает");
        let chosen = |i: usize| m.morphs[i].keys().filter(|(_, k)| k.selected).map(|(f, _)| f).collect::<Vec<_>>();
        assert_eq!([0, 1, 2].map(chosen), [vec![0, 17, 19, 28, 30, 58, 60], vec![28, 30, 58, 60], vec![]]);
    }

    #[test]
    fn notes_are_read_from_a_vsq() {
        let text = "[Common]\nName=V\n[EventList]\n480=ID#0001\n960=ID#0002\n1440=EOS\n[ID#0001]\nType=Anote\nLength=240\nLyricHandle=h#0001\n[ID#0002]\nType=Anote\nLength=480\nLyricHandle=h#0002\n[h#0001]\nL0=\"ka\",\"k a\",0.0,64,0,0\n[h#0002]\nL0=\"n\",\"n\",0.0,64\n";
        let mut body = Vec::new();
        // Темп: 250 000 мкс на четверть, со второй четверти.
        body.extend([0x83, 0x60, 0xFF, 0x51, 3, 0x03, 0xD0, 0x90]);
        for (i, piece) in text.as_bytes().chunks(100).enumerate() {
            let piece = [format!("DM:{i:04}:").as_bytes(), piece].concat();
            body.extend([0, 0xFF, 1, piece.len() as u8]);
            body.extend(piece);
        }
        body.extend([0, 0xFF, 0x2F, 0]);
        let mut file = b"MThd\0\0\0\x06\0\x01\0\x01\x01\xE0MTrk".to_vec();
        file.extend((body.len() as u32).to_be_bytes());
        file.extend(body);
        let notes = parse(&file).unwrap();
        assert_eq!(notes, [Note { from: 0.5, to: 0.625, vowel: Some(0) }, Note { from: 0.75, to: 1.0, vowel: None }]);
        assert!(parse(b"RIFF").is_none());
    }
}
