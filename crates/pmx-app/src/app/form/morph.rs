//! «Операция морфа» и «Редактор материала морфа» прежнего вида.

use mmd_format::pmx::{MaterialOffset, MaterialOp, MorphPanel};

use super::super::sculpt::{Act, Sculpt, rows};
use super::tool::tool;
use super::*;

pub(in crate::app) const PANELS: [MorphPanel; 4] = [MorphPanel::Eyebrow, MorphPanel::Eye, MorphPanel::Mouth, MorphPanel::Other];

/// Числа строки материального морфа в одном ряду: так их правят и сравнивают.
fn flat(m: &MaterialOffset) -> [f32; 28] {
    let mut all = [0.0; 28];
    let parts: [&[f32]; 9] =
        [&m.diffuse, &m.specular, &[m.specular_power], &m.ambient, &m.edge_color, &[m.edge_size], &m.texture, &m.sphere, &m.toon];
    all.iter_mut().zip(parts.concat()).for_each(|(place, v)| *place = v);
    all
}

fn unflat(m: &mut MaterialOffset, all: &[f32; 28]) {
    let mut from = all.iter().copied();
    let parts: [&mut [f32]; 9] = [
        &mut m.diffuse,
        &mut m.specular,
        std::slice::from_mut(&mut m.specular_power),
        &mut m.ambient,
        &mut m.edge_color,
        std::slice::from_mut(&mut m.edge_size),
        &mut m.texture,
        &mut m.sphere,
        &mut m.toon,
    ];
    parts.into_iter().flatten().zip(&mut from).for_each(|(place, v)| *place = v);
}

/// Правка строк материального морфа: значения попадают в модель по «OK».
pub(in crate::app) struct Tint {
    morph: usize,
    rows: Vec<usize>,
    /// Числа, с которыми окно открылось: их возвращает «Сброс».
    first: [f32; 28],
    now: (MaterialOp, [f32; 28]),
}

/// Окна морфов: что в них помнится.
#[derive(Default)]
pub(in crate::app) struct Shaping {
    tint: Option<Tint>,
}

impl Shaping {
    /// Пока окошко открыто, остальная программа ждёт.
    pub fn waits(&self) -> bool {
        self.tint.is_some()
    }
}

impl App {
    /// Открыть редактор главного из выбранных морфов: у вершин и UV — «Операция
    /// морфа», у материалов — их числа, у остальных — подробные свойства.
    pub(in crate::app) fn edit_morph(&mut self) {
        let Some(model) = &self.model else { return };
        let Some(i) = model.selection.morph.primary() else { return };
        match &model.doc.pmx().morphs[i].offsets {
            MorphOffsets::Vertex(_) | MorphOffsets::Uv { .. } => self.sculpt_morph(Some(i)),
            MorphOffsets::Material(rows) if !rows.is_empty() => {
                let chosen: Vec<usize> = self.form.row.all().into_iter().filter(|n| *n < rows.len()).collect();
                let now = match chosen[..] {
                    [] => return,
                    [only] => (rows[only].op, flat(&rows[only])),
                    // Несколько строк правятся с чистого листа и становятся одинаковыми.
                    _ => (MaterialOp::Multiply, [1.0; 28]),
                };
                self.form.shaping.tint = Some(Tint { morph: i, rows: chosen, first: now.1, now });
            }
            _ => {}
        }
    }

    pub(in crate::app) fn old_shaping(&mut self, ctx: &egui::Context) {
        if !self.legacy() {
            return;
        }
        self.old_tint(ctx);
        self.old_poses(ctx);
    }

    /// Окошко «Добавление» или «Параметры морфа»: имя, группа, проверка и запись.
    pub(in crate::app) fn sculpt_control(&mut self, s: &mut Sculpt, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let Some(model) = &self.model else { return };
        let p = model.doc.pmx();
        let mut open = true;
        let title = if s.morph.is_some() { t!("Параметры морфа") } else { t!("Добавление") };
        let (mut recount, mut redraw) = (false, false);
        tool(ctx, title, vec2(205.0, 293.0), &mut open, |f| {
            f.group(9.0, 5.0, 184.0, 123.0, t!("Параметры"));
            f.label(14.0, 26.0, 58.0, t!("Модель:"));
            f.name(76.0, 26.0, 112.0, &p.info.name);
            f.label(14.0, 49.0, 58.0, t!("Имя:"));
            if let Some(v) = f.line(t!("Имя морфа"), 78.0, 46.0, 100.0, &s.name) {
                s.name = v;
            }
            f.label(14.0, 74.0, 58.0, t!("Тип:"));
            let kinds: Vec<String> =
                [t!("Вершина").to_owned(), "UV".to_owned()].into_iter().chain((1..=4).map(|n| format!("UV{n}"))).collect();
            f.when(s.morph.is_none(), |f| {
                if let Some(n) = f.combo(t!("Тип морфа"), 78.0, 71.0, 101.0, &kinds, Some(s.kind)) {
                    (s.kind, recount) = (n, true);
                }
            });
            f.label(14.0, 100.0, 58.0, t!("Группа:"));
            let panels = [t!("Брови"), t!("Глаза"), t!("Губы"), t!("Другое")].map(str::to_owned);
            if let Some(n) = f.combo(t!("Группа морфа"), 78.0, 97.0, 101.0, &panels, Some(s.panel.min(3))) {
                s.panel = n;
            }
            f.group(9.0, 134.0, 184.0, 115.0, t!("Проверка"));
            f.label(117.0, 153.0, 60.0, t!("Порог"));
            if let Some(v) = f.num_as(t!("Порог морфа"), 119.0, 168.0, 59.0, s.typed.clone()) {
                (s.limit, s.typed) = (v.max(0.0), format!("{}", v.max(0.0)));
            }
            // По-русски старый редактор назвал эту кнопку «Отразить».
            let again = if crate::i18n::is_russian() { "Отразить" } else { t!("Обновить") };
            recount |= f.press(26.0, 160.0, 75.0, 23.0, again);
            if let Some(v) = f.track(t!("Проверка морфа"), (22.0, 194.0, 160.0, 22.0), s.value * 100.0, (0.0, 100.0)) {
                (s.value, redraw) = (v.round() / 100.0, true);
            }
            f.label(26.0, 226.0, 75.0, t!("Вершин:"));
            f.label(100.0, 226.0, 75.0, &rows(&s.found).len().to_string());
            if f.press(38.0, 259.0, 75.0, 23.0, if s.morph.is_some() { t!("Применить") } else { t!("Добавить") }) {
                acts.push(Act::Make);
            }
            if f.press(119.0, 259.0, 75.0, 23.0, t!("Отмена")) {
                acts.push(Act::Leave);
            }
        });
        if !open {
            acts.push(Act::Leave);
        }
        if recount {
            s.count(self);
        } else if redraw {
            s.show(self);
        }
    }

    fn old_tint(&mut self, ctx: &egui::Context) {
        let Some(mut tint) = self.form.shaping.tint.take() else { return };
        let Some(model) = &mut self.model else { return };
        let (mut open, mut done) = (true, false);
        let title = t!("Редактор материала морфа");
        let title = if tint.rows.len() > 1 { format!("{title}{}", t!("- несколько строк")) } else { title.to_owned() };
        tool(ctx, &title, vec2(429.0, 396.0), &mut open, |f| {
            let (op, v) = &mut tint.now;
            f.group(12.0, 12.0, 131.0, 48.0, t!("Вычисл. смещения"));
            for (x, title, own) in [(17.0, t!("Умнож"), MaterialOp::Multiply), (81.0, t!("Добав"), MaterialOp::Add)] {
                if f.radio(x, 31.0, 60.0, title, *op == own) {
                    *op = own;
                }
            }
            if f.press(155.0, 28.0, 50.0, 23.0, "-> 1 <-") {
                v.fill(1.0);
            }
            if f.press(211.0, 28.0, 50.0, 23.0, "-> 0 <-") {
                v.fill(0.0);
            }
            if f.press(321.0, 12.0, 99.0, 23.0, t!("Сброс")) {
                *v = tint.first;
            }
            f.group(12.0, 66.0, 402.0, 97.0, t!("Цвет материала"));
            f.group(12.0, 169.0, 341.0, 68.0, t!("Контур"));
            f.group(12.0, 243.0, 341.0, 107.0, t!("Текстура"));
            for (x, sign) in [(131.0, "R"), (193.0, "G"), (255.0, "B"), (383.0, "A")] {
                f.label(x, 73.0, 12.0, sign);
            }
            f.label(316.0, 196.0, 12.0, "A");
            for (x, sign) in [(130.0, "R"), (194.0, "G"), (257.0, "B"), (317.0, "A")] {
                f.label(x, 255.0, 12.0, sign);
            }
            let rgb = [83.0, 145.0, 207.0, 269.0];
            for (y, title, from, count) in [
                (88.0, t!("Рассеян:"), 0, 4),
                (109.0, t!("Блик:"), 4, 3),
                (131.0, t!("Фон:"), 8, 3),
                (209.0, t!("Цвет:"), 11, 4),
                (268.0, t!("Основ:"), 16, 4),
                (293.0, t!("Сфера:"), 20, 4),
                (317.0, t!("Тун:"), 24, 4),
            ] {
                f.vector(29.0, y + 3.0, 52.0, title);
                let cell = |n: usize| {
                    // Прозрачность стоит поодаль, но копируется и вставляется вместе с цветом.
                    let (name, at) = if from + n == 3 {
                        (t!("Прозрачн:").to_owned(), (346.0, y, 59.0))
                    } else {
                        (format!("{title} {}", ["X", "Y", "Z", "W"][n]), (rgb[n], y, 60.0))
                    };
                    Cell { name, at, value: v[from + n], on: true }
                };
                let cells: Vec<Cell> = (0..count).map(cell).collect();
                if let Some(typed) = f.cells(&cells, 1.0, &number) {
                    typed.put(&mut v[from..from + count]);
                }
            }
            f.label(277.0, 91.0, 66.0, t!("Прозрачн:"));
            for (x, y, title, at) in [(277.0, 109.0, t!("Сила блика:"), 7), (35.0, 185.0, t!("Разм:"), 15)] {
                f.label(x, y + 3.0, 66.0, title);
                if let Some(n) = f.num(title, if at == 15 { 83.0 } else { 346.0 }, y, 59.0, v[at]) {
                    v[at] = n;
                }
            }
            done = f.press(256.0, 361.0, 77.0, 23.0, "OK");
            if f.press(340.0, 361.0, 77.0, 23.0, t!("Отмена")) {
                tint.rows.clear();
            }
        });
        if done {
            let (op, all) = tint.now;
            model.doc.edit("Строки морфа", Sections::MORPHS, |p| {
                let Some(MorphOffsets::Material(rows)) = p.morphs.get_mut(tint.morph).map(|m| &mut m.offsets) else { return };
                for n in &tint.rows {
                    let Some(row) = rows.get_mut(*n) else { continue };
                    row.op = op;
                    unflat(row, &all);
                }
            });
        } else if open && !tint.rows.is_empty() {
            self.form.shaping.tint = Some(tint);
        }
    }
}

/// Добавить морф и показать его в рамке «表情», как это делает прежний редактор.
pub(in crate::app) fn add_morph(p: &mut Pmx, morph: pmx::Morph) -> usize {
    p.morphs.push(morph);
    let made = p.morphs.len() - 1;
    if let Some(frame) = p.display_frames.iter_mut().find(|f| f.special && f.name == "表情") {
        frame.items.push(pmx::FrameItem::Morph(made as i32));
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_numbers_go_there_and_back() {
        let mut row = MaterialOffset {
            material: -1,
            op: MaterialOp::Add,
            diffuse: [0.0; 4],
            specular: [0.0; 3],
            specular_power: 0.0,
            ambient: [0.0; 3],
            edge_color: [0.0; 4],
            edge_size: 0.0,
            texture: [0.0; 4],
            sphere: [0.0; 4],
            toon: [0.0; 4],
        };
        let all: [f32; 28] = std::array::from_fn(|k| k as f32);
        unflat(&mut row, &all);
        assert_eq!((row.specular_power, row.edge_size, row.toon[3]), (7.0, 15.0, 27.0));
        assert_eq!(flat(&row), all);
    }
}
