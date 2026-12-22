//! Кадры на одной картинке: развёртка сжимается в первую клетку листа, а на
//! каждый следующий кадр создаётся UV-морф, который сдвигает её в свою клетку.

use mmd_format::pmx::*;

use crate::primitive::free_name;

/// Лист кадров: столбцы, строки и сколько клеток занято.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sheet {
    pub columns: usize,
    pub rows: usize,
    pub frames: usize,
    /// Развёртка сейчас занимает весь лист: её надо сжать до одной клетки.
    pub shrink: bool,
}

/// Создать морфы кадров для вершин. Возвращает номера новых морфов.
pub fn create(pmx: &mut Pmx, vertices: &[usize], sheet: Sheet, name: &str) -> Vec<usize> {
    let (columns, rows) = (sheet.columns.max(1), sheet.rows.max(1));
    let frames = sheet.frames.min(columns * rows);
    let vertices: Vec<usize> = vertices.iter().copied().filter(|v| *v < pmx.vertices.len()).collect();
    if vertices.is_empty() || frames < 2 {
        return Vec::new();
    }
    let cell = [1.0 / columns as f32, 1.0 / rows as f32];
    if sheet.shrink {
        for &v in &vertices {
            let uv = &mut pmx.vertices[v].uv;
            *uv = [uv[0] * cell[0], uv[1] * cell[1]];
        }
    }
    let first = pmx.morphs.len();
    for frame in 1..frames {
        let offset = [(frame % columns) as f32 * cell[0], (frame / columns) as f32 * cell[1], 0.0, 0.0];
        let rows = vertices.iter().map(|&v| UvOffset { vertex: v as u32, offset }).collect();
        pmx.morphs.push(Morph {
            name: free_name(&format!("{name}{}", frame + 1), pmx.morphs.iter().map(|m| m.name.as_str())),
            name_en: String::new(),
            panel: MorphPanel::Other,
            offsets: MorphOffsets::Uv { channel: 0, offsets: rows },
        });
    }
    (first..pmx.morphs.len()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_frame_after_the_first_gets_a_morph_with_its_cell() {
        let mut p = Pmx::default();
        p.vertices.extend([[0.0, 0.0], [1.0, 1.0]].map(|uv| Vertex { uv, ..Vertex::default() }));
        let sheet = Sheet { columns: 2, rows: 2, frames: 9, shrink: true };
        assert_eq!(create(&mut p, &[0, 1, 7], sheet, "кадр"), [0, 1, 2], "клеток четыре, первая — без морфа");
        assert_eq!(p.vertices[1].uv, [0.5, 0.5]);
        let MorphOffsets::Uv { channel: 0, offsets } = &p.morphs[2].offsets else { panic!("морф развёртки") };
        assert_eq!((p.morphs[2].name.as_str(), offsets.len(), offsets[0].offset), ("кадр4", 2, [0.5, 0.5, 0.0, 0.0]));
        assert!(create(&mut p, &[], sheet, "кадр").is_empty());
    }
}
