//! «Операция морфа», «Редактор материала морфа» и «Регулятор поз» прежнего вида.

use mmd_format::pmx::{MaterialOffset, MaterialOp, MorphPanel, UvOffset, VertexOffset};
use mmd_format::vpd::{Vpd, VpdBone};
use pmx_render::glam::{Quat, Vec3};

use super::tool::tool;
use super::*;

pub(super) const PANELS: [MorphPanel; 4] = [MorphPanel::Eyebrow, MorphPanel::Eye, MorphPanel::Mouth, MorphPanel::Other];

/// Место вершины и её развёртки — то, что может менять морф.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    more: [[f32; 4]; 4],
}

/// Морф, который собирают правкой самой модели: он — разница между тем, что
/// вышло, и тем, с чего начали. После записи модель возвращается к началу.
pub(in crate::app) struct Draft {
    morph: Option<usize>,
    name: String,
    /// 0 — вершины, 1 — UV, 2..=5 — дополнительные UV.
    kind: usize,
    panel: usize,
    limit: f32,
    base: Vec<Place>,
    /// Наработанное, пока ползунок показывает морф не в полную силу.
    kept: Option<Vec<Place>>,
    value: f32,
    count: Option<usize>,
}

fn places(p: &Pmx) -> Vec<Place> {
    p.vertices.iter().map(|v| Place { position: v.position, normal: v.normal, uv: v.uv, more: v.additional_uv }).collect()
}

fn place(p: &mut Pmx, all: &[Place]) {
    for (v, own) in p.vertices.iter_mut().zip(all) {
        (v.position, v.normal, v.uv, v.additional_uv) = (own.position, own.normal, own.uv, own.more);
    }
}

fn between<const K: usize>(a: [f32; K], b: [f32; K], t: f32) -> [f32; K] {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}

/// Чем вершины отличаются от начальных больше чем на `limit`.
fn difference(now: &[Place], base: &[Place], kind: usize, limit: f32) -> MorphOffsets {
    let moved = |d: &[f32]| d.iter().any(|v| v.abs() > limit);
    let pairs = now.iter().zip(base).enumerate();
    if kind == 0 {
        let rows = pairs.map(|(i, (a, b))| (i as u32, std::array::from_fn(|k| a.position[k] - b.position[k])));
        return MorphOffsets::Vertex(
            rows.filter(|(_, d): &(u32, [f32; 3])| moved(d)).map(|(vertex, offset)| VertexOffset { vertex, offset }).collect(),
        );
    }
    let rows = pairs.map(|(i, (a, b))| {
        let offset = match kind {
            1 => [a.uv[0] - b.uv[0], a.uv[1] - b.uv[1], 0.0, 0.0],
            n => std::array::from_fn(|k| a.more[n - 2][k] - b.more[n - 2][k]),
        };
        UvOffset { vertex: i as u32, offset }
    });
    MorphOffsets::Uv { channel: kind as u8 - 1, offsets: rows.filter(|r| moved(&r.offset)).collect() }
}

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
    first: (MaterialOp, [f32; 28]),
    now: (MaterialOp, [f32; 28]),
}

/// Две позы, между которыми ходят ползунки: общий и свой у каждой кости.
#[derive(Default)]
pub(in crate::app) struct Between {
    a: Vpd,
    b: Vpd,
    /// Имя, морф ли это, доля от А до Б, отмечено ли.
    parts: Vec<(String, bool, f32, bool)>,
    master: f32,
    sync: bool,
    top: f32,
}

impl Between {
    /// Перечислить то, чем позы различаются. Чего в позе нет, стоит на месте.
    fn refresh(&mut self) {
        let mut names: Vec<(String, bool)> = Vec::new();
        for pose in [&self.a, &self.b] {
            let own = pose.bones.iter().map(|b| (b.name.clone(), false)).chain(pose.morphs.iter().map(|m| (m.0.clone(), true)));
            own.for_each(|one| {
                if !names.contains(&one) {
                    names.push(one)
                }
            });
        }
        names.retain(|(name, morph)| match morph {
            true => weight(&self.a, name) != weight(&self.b, name),
            false => bone(&self.a, name) != bone(&self.b, name),
        });
        self.parts = names.into_iter().map(|(name, morph)| (name, morph, self.master, false)).collect();
        self.top = 0.0;
    }

    /// Текст файла `.spd`: сначала кости, затем морфы, по две строки на каждое имя.
    fn to_text(&self) -> String {
        let join = |all: &[f32]| all.iter().map(f32::to_string).collect::<Vec<_>>().join(",");
        let mut text = String::from("[SPD2]\r\n");
        for morphs in [false, true] {
            for (name, ..) in self.parts.iter().filter(|p| p.1 == morphs) {
                let row = if morphs {
                    join(&[weight(&self.a, name), weight(&self.b, name)])
                } else {
                    let ((ta, ra), (tb, rb)) = (bone(&self.a, name), bone(&self.b, name));
                    join(&[ta.as_slice(), &tb, &ra, &rb].concat())
                };
                text += &format!("\"{name}\"\r\n{row}\r\n");
            }
        }
        text
    }

    fn from_text(text: &str) -> Option<Self> {
        let mut lines = text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty());
        lines.next().filter(|l| ["[SPD]", "[SPD2]"].contains(l))?;
        let mut made = Self::default();
        while let (Some(name), Some(row)) = (lines.next(), lines.next()) {
            let name = name.trim_matches('"').to_owned();
            let v: Vec<f32> = row.split(',').filter_map(|v| v.trim().parse().ok()).filter(|v: &f32| v.is_finite()).collect();
            match v[..] {
                [a, b] => {
                    made.a.morphs.push((name.clone(), a));
                    made.b.morphs.push((name, b));
                }
                [ax, ay, az, bx, by, bz, a0, a1, a2, a3, b0, b1, b2, b3] => {
                    made.a.bones.push(VpdBone { name: name.clone(), translation: [ax, ay, az], rotation: [a0, a1, a2, a3] });
                    made.b.bones.push(VpdBone { name, translation: [bx, by, bz], rotation: [b0, b1, b2, b3] });
                }
                _ => {}
            }
        }
        made.refresh();
        Some(made)
    }
}

fn bone(pose: &Vpd, name: &str) -> ([f32; 3], [f32; 4]) {
    pose.bones.iter().find(|b| b.name == name).map_or(([0.0; 3], [0.0, 0.0, 0.0, 1.0]), |b| (b.translation, b.rotation))
}

fn weight(pose: &Vpd, name: &str) -> f32 {
    pose.morphs.iter().find(|m| m.0 == name).map_or(0.0, |m| m.1)
}

/// Окна морфов и поз: что в них помнится.
#[derive(Default)]
pub(in crate::app) struct Shaping {
    tint: Option<Tint>,
    poses: Between,
}

impl App {
    /// Открыть редактор главного из выбранных морфов: у вершин и UV — «Операция
    /// морфа», у материалов — их числа, у остальных — подробные свойства.
    pub(in crate::app) fn edit_morph(&mut self) {
        let Some(model) = &self.model else { return };
        let Some(i) = model.selection.morph.primary() else { return };
        match &model.doc.pmx().morphs[i].offsets {
            MorphOffsets::Vertex(_) | MorphOffsets::Uv { .. } => self.draft_morph(Some(i)),
            MorphOffsets::Material(rows) if !rows.is_empty() => {
                let mut chosen: Vec<usize> = self.form.row.all().into_iter().filter(|n| *n < rows.len()).collect();
                if chosen.is_empty() {
                    chosen = (0..rows.len()).collect();
                }
                let first = &rows[self.form.row.primary().filter(|n| *n < rows.len()).unwrap_or(chosen[0])];
                let own = (first.op, flat(first));
                self.form.shaping.tint = Some(Tint { morph: i, rows: chosen, first: own, now: own });
            }
            _ => self.settings.details = true,
        }
    }

    /// Начать правку морфа; `None` — нового.
    pub(in crate::app) fn draft_morph(&mut self, morph: Option<usize>) {
        self.cancel_draft();
        self.clear_motion();
        let Some(model) = &mut self.model else { return };
        let base = places(model.doc.pmx());
        let own = morph.and_then(|i| model.doc.pmx().morphs.get(i)).cloned();
        let kind = match own.as_ref().map(|m| &m.offsets) {
            Some(MorphOffsets::Uv { channel, .. }) => usize::from(*channel) + 1,
            _ => 0,
        };
        let draft = Draft {
            morph,
            name: own.as_ref().map_or_else(|| t!("Новый морф").to_owned(), |m| m.name.clone()),
            kind,
            panel: own.as_ref().map_or(0, |m| PANELS.iter().position(|p| *p == m.panel).unwrap_or(3)),
            limit: 0.00001,
            base,
            kept: None,
            value: 1.0,
            count: None,
        };
        model.morph_weights.fill(0.0);
        if let Some(own) = own {
            // Модель принимает вид морфа в полную силу: его и продолжают лепить.
            model.doc.edit("Правка морфа", Sections::VERTICES, |p| match &own.offsets {
                MorphOffsets::Vertex(rows) => {
                    for row in rows {
                        if let Some(v) = p.vertices.get_mut(row.vertex as usize) {
                            (0..3).for_each(|k| v.position[k] += row.offset[k]);
                        }
                    }
                }
                MorphOffsets::Uv { channel, offsets } => {
                    for row in offsets {
                        let Some(v) = p.vertices.get_mut(row.vertex as usize) else { continue };
                        match channel {
                            0 => (0..2).for_each(|k| v.uv[k] += row.offset[k]),
                            n => (0..4).for_each(|k| v.additional_uv[usize::from(*n) - 1][k] += row.offset[k]),
                        }
                    }
                }
                _ => {}
            });
        }
        model.draft = Some(draft);
        self.go_to(Tab::Vertices);
    }

    /// Бросить правку морфа: модель возвращается к виду, с которого начали.
    pub(in crate::app) fn cancel_draft(&mut self) {
        let Some(model) = &mut self.model else { return };
        let Some(draft) = model.draft.take() else { return };
        if places(model.doc.pmx()) != draft.base && model.doc.pmx().vertices.len() == draft.base.len() {
            model.doc.edit("Отменить правку морфа", Sections::VERTICES, |p| place(p, &draft.base));
        }
    }

    fn finish_draft(&mut self) {
        let Some(model) = &mut self.model else { return };
        let Some(draft) = &model.draft else { return };
        let now = draft.kept.clone().unwrap_or_else(|| places(model.doc.pmx()));
        if now.len() != draft.base.len() {
            self.say(t!("Число вершин изменилось: морф собрать нельзя. Отмените добавление или удаление вершин."));
            return;
        }
        let offsets = difference(&now, &draft.base, draft.kind, draft.limit);
        if offsets.is_empty() {
            self.say(t!("Нет изменений в форме модели"));
            return;
        }
        let Some(draft) = model.draft.take() else { return };
        let panel = PANELS[draft.panel.min(3)];
        let sections = Sections::VERTICES | List::Morphs.sections();
        let made = model.doc.edit("Морф из правки", sections, |p| {
            place(p, &draft.base);
            match draft.morph.filter(|i| *i < p.morphs.len()) {
                Some(i) => {
                    (p.morphs[i].name, p.morphs[i].panel, p.morphs[i].offsets) = (draft.name, panel, offsets);
                    i
                }
                None => add_morph(p, pmx::Morph { name: draft.name, name_en: String::new(), panel, offsets }),
            }
        });
        model.reconcile();
        model.selection.morph.set(Some(made));
        self.go_to(Tab::Morphs);
        self.say(t!("Морф записан, модель вернулась к исходному виду"));
    }

    pub(in crate::app) fn old_shaping(&mut self, ctx: &egui::Context) {
        if !self.legacy() {
            return;
        }
        self.old_draft(ctx);
        self.old_tint(ctx);
        self.old_poses(ctx);
    }

    fn old_draft(&mut self, ctx: &egui::Context) {
        let Some(model) = &mut self.model else { return };
        let Some(mut draft) = model.draft.take() else { return };
        let (mut open, mut done, mut cancel) = (true, false, false);
        let uvs = usize::from(model.doc.pmx().header.additional_uv_count).min(4);
        tool(ctx, t!("Операция морфа"), vec2(205.0, 293.0), &mut open, |f| {
            f.group(9.0, 5.0, 184.0, 123.0, t!("Параметры"));
            f.label(14.0, 26.0, 58.0, t!("Модель:"));
            f.name(76.0, 26.0, 112.0, &model.doc.pmx().info.name);
            f.label(14.0, 49.0, 58.0, t!("Имя:"));
            if let Some(v) = f.line(t!("Имя морфа"), 78.0, 46.0, 100.0, &draft.name) {
                draft.name = v;
            }
            f.label(14.0, 74.0, 58.0, t!("Тип:"));
            let kinds: Vec<String> =
                [t!("Вершина").to_owned(), "UV".to_owned()].into_iter().chain((1..=uvs).map(|n| format!("UV{n}"))).collect();
            f.when(draft.morph.is_none(), |f| {
                if let Some(n) = f.combo(t!("Тип морфа"), 78.0, 71.0, 101.0, &kinds, Some(draft.kind)) {
                    (draft.kind, draft.count) = (n, None);
                }
            });
            f.label(14.0, 100.0, 58.0, t!("Группа:"));
            let panels = [t!("Брови"), t!("Глаза"), t!("Губы"), t!("Другое")].map(str::to_owned);
            if let Some(n) = f.combo(t!("Группа морфа"), 78.0, 97.0, 101.0, &panels, Some(draft.panel.min(3))) {
                draft.panel = n;
            }
            f.group(9.0, 134.0, 184.0, 115.0, t!("Проверка"));
            f.label(117.0, 153.0, 60.0, t!("Порог"));
            if let Some(v) = f.num(t!("Порог морфа"), 119.0, 168.0, 59.0, draft.limit) {
                draft.limit = v.max(0.0);
            }
            if f.press(26.0, 160.0, 75.0, 23.0, t!("Сосчитать")) {
                let now = draft.kept.clone().unwrap_or_else(|| places(model.doc.pmx()));
                draft.count = Some(difference(&now, &draft.base, draft.kind, draft.limit).len());
            }
            if let Some(v) = f.track(t!("Проверка морфа"), (22.0, 194.0, 160.0, 22.0), draft.value * 100.0, (0.0, 100.0)) {
                let v = v.round() / 100.0;
                let same = model.doc.pmx().vertices.len() == draft.base.len();
                if v != draft.value && same {
                    let (base, edited) = (&draft.base, &*draft.kept.get_or_insert_with(|| places(model.doc.pmx())));
                    model.doc.edit_held("Проверка морфа", Sections::VERTICES, 0x6d6f_7270_6864, |p| {
                        for ((own, a), b) in p.vertices.iter_mut().zip(base).zip(edited) {
                            own.position = between(a.position, b.position, v);
                            own.uv = between(a.uv, b.uv, v);
                            own.additional_uv = std::array::from_fn(|k| between(a.more[k], b.more[k], v));
                        }
                    });
                    draft.value = v;
                    if v == 1.0 {
                        draft.kept = None;
                    }
                }
            }
            f.label(26.0, 226.0, 75.0, t!("Вершин:"));
            f.label(100.0, 226.0, 75.0, &draft.count.map_or_else(|| "—".to_owned(), |c| c.to_string()));
            done = f.press(38.0, 259.0, 75.0, 23.0, if draft.morph.is_some() { t!("Применить") } else { t!("Добавить") });
            cancel = f.press(119.0, 259.0, 75.0, 23.0, t!("Отмена"));
        });
        model.draft = Some(draft);
        if done {
            self.finish_draft();
        } else if cancel || !open {
            self.cancel_draft();
        }
    }

    fn old_tint(&mut self, ctx: &egui::Context) {
        let Some(mut tint) = self.form.shaping.tint.take() else { return };
        let Some(model) = &mut self.model else { return };
        let (mut open, mut done) = (true, false);
        tool(ctx, t!("Редактор материала морфа"), vec2(429.0, 396.0), &mut open, |f| {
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
                v.fill(if *op == MaterialOp::Multiply { 1.0 } else { 0.0 });
            }
            f.group(12.0, 66.0, 402.0, 97.0, t!("Цвет материала"));
            f.group(12.0, 169.0, 341.0, 68.0, t!("Контур"));
            f.group(12.0, 243.0, 341.0, 107.0, t!("Текстура"));
            for (x, sign) in [(108.0, "R"), (170.0, "G"), (232.0, "B"), (367.0, "A")] {
                f.label(x, 74.0, 12.0, sign);
            }
            for (x, sign) in [(108.0, "R"), (170.0, "G"), (232.0, "B"), (295.0, "A")] {
                f.label(x, 255.0, 12.0, sign);
            }
            let rgb = [83.0, 145.0, 207.0, 269.0];
            for (y, title, from, count) in [
                (88.0, t!("Рассеян:"), 0, 3),
                (109.0, t!("Блик:"), 4, 3),
                (131.0, t!("Фон:"), 8, 3),
                (209.0, t!("Цвет:"), 11, 4),
                (268.0, t!("Основ:"), 16, 4),
                (293.0, t!("Сфера:"), 20, 4),
                (317.0, t!("Тун:"), 24, 4),
            ] {
                f.label(29.0, y + 3.0, 52.0, title);
                if let Some(typed) = f.row(title, &rgb[..count], y, 60.0, &v[from..from + count], 1.0) {
                    typed.put(&mut v[from..from + count]);
                }
            }
            for (x, y, title, at) in
                [(277.0, 88.0, t!("Прозрачн:"), 3), (277.0, 109.0, t!("Сила блика:"), 7), (35.0, 185.0, t!("Разм:"), 15)]
            {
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
            let (first, now) = (tint.first, tint.now);
            // Меняется только то, что тронули: у строк с разными числами остальное остаётся своим.
            model.doc.edit("Строки морфа", Sections::MORPHS, |p| {
                let Some(MorphOffsets::Material(rows)) = p.morphs.get_mut(tint.morph).map(|m| &mut m.offsets) else { return };
                for n in &tint.rows {
                    let Some(row) = rows.get_mut(*n) else { continue };
                    if first.0 != now.0 {
                        row.op = now.0;
                    }
                    let mut own = flat(row);
                    for k in (0..own.len()).filter(|k| first.1[*k] != now.1[*k]) {
                        own[k] = now.1[k];
                    }
                    unflat(row, &own);
                }
            });
        } else if open && !tint.rows.is_empty() {
            self.form.shaping.tint = Some(tint);
        }
    }

    fn old_poses(&mut self, ctx: &egui::Context) {
        if !self.dialogs.poses || self.model.is_none() {
            return;
        }
        #[derive(PartialEq)]
        enum Ask {
            Take(bool),
            Load(bool),
            Open,
            Save,
        }
        let mut poses = std::mem::take(&mut self.form.shaping.poses);
        let (mut open, mut ask, mut moved) = (true, None, false);
        tool(ctx, t!("Регулятор поз"), vec2(284.0, 378.0), &mut open, |f| {
            f.menus(284.0, |ui| {
                ui.menu_button(t!("Файл"), |ui| {
                    for (title, what, on) in [
                        (t!("Открыть…"), Ask::Open, true),
                        (t!("Сохранить…"), Ask::Save, !poses.parts.is_empty()),
                        (t!("Загрузить позу А…"), Ask::Load(false), true),
                        (t!("Загрузить позу Б…"), Ask::Load(true), true),
                    ] {
                        if ui.add_enabled(on, egui::Button::new(title)).clicked() {
                            ask = Some(what);
                        }
                    }
                });
                ui.menu_button(t!("Правка"), |ui| {
                    if ui.button(t!("Сброс")).clicked() {
                        poses = Between::default();
                    }
                    for (title, to) in [(t!("Применить позу А"), 0.0), (t!("Применить позу Б"), 1.0)] {
                        if ui.button(title).clicked() {
                            poses.master = to;
                            poses.parts.iter_mut().for_each(|p| p.2 = to);
                            moved = true;
                        }
                    }
                    if ui.button(t!("Снять отметки")).clicked() {
                        poses.parts.iter_mut().for_each(|p| p.3 = false);
                    }
                    if ui.button(t!("Поменять местами А и Б")).clicked() {
                        let Between { a, b, .. } = &mut poses;
                        std::mem::swap(a, b);
                        moved = true;
                    }
                    ui.checkbox(&mut poses.sync, t!("Отмеченные — вместе"));
                });
            });
            for (x, title, second) in [(8.0, t!("Поза А"), false), (222.0, t!("Поза Б"), true)] {
                if f.press(x, 36.0, 54.0, 30.0, title) {
                    ask = Some(Ask::Take(second));
                }
            }
            if let Some(v) = f.track(t!("От А до Б"), (67.0, 41.0, 150.0, 22.0), poses.master, (0.0, 1.0)) {
                poses.master = v;
                let some = poses.parts.iter().any(|p| p.3);
                poses.parts.iter_mut().filter(|p| !some || p.3).for_each(|p| p.2 = v);
                moved = true;
            }
            f.group(12.0, 78.0, 260.0, 292.0, t!("Кости и морфы"));
            if poses.parts.is_empty() {
                f.label(20.0, 100.0, 244.0, t!("Поставьте позу и нажмите «Поза А»,"));
                f.label(20.0, 116.0, 244.0, t!("затем другую — и «Поза Б»."));
            }
            const FIT: usize = 9;
            let rect = f.at(256.0, 94.0, 12.0, 270.0);
            if let Some(v) = f.c.scrollbar("ползунки поз", rect, poses.top, FIT as f32, poses.parts.len() as f32) {
                poses.top = v;
            }
            let wheel = f.at(14.0, 92.0, 256.0, 276.0);
            if f.c.ui.rect_contains_pointer(wheel) {
                poses.top -= f.c.ui.input(|i| i.smooth_scroll_delta().y) / 30.0;
            }
            poses.top = poses.top.clamp(0.0, poses.parts.len().saturating_sub(FIT) as f32);
            let first = poses.top.round() as usize;
            for n in first..poses.parts.len().min(first + FIT) {
                let y = 96.0 + 30.0 * (n - first) as f32;
                let (name, _, value, checked) = poses.parts[n].clone();
                if f.check(18.0, y + 4.0, 92.0, &name, checked) {
                    poses.parts[n].3 ^= true;
                }
                if let Some(v) = f.track(&t!("Доля: {}", name), (112.0, y, 140.0, 22.0), value, (0.0, 1.0)) {
                    let together = poses.sync && checked;
                    poses.parts.iter_mut().enumerate().filter(|(k, p)| *k == n || together && p.3).for_each(|(_, p)| p.2 = v);
                    moved = true;
                }
            }
        });
        let dialog = |title: &str, end: &str| rfd::FileDialog::new().add_filter(title, &[end]);
        match ask {
            Some(Ask::Take(second)) => {
                self.enter_pose();
                let now = self.current_vpd().unwrap_or_default();
                *(if second { &mut poses.b } else { &mut poses.a }) = now;
                poses.master = f32::from(second);
                poses.refresh();
            }
            Some(Ask::Load(second)) => {
                if let Some(path) = dialog(t!("Позы"), "vpd").pick_file() {
                    let read = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| Vpd::from_bytes(&b));
                    match read {
                        Ok(vpd) => {
                            *(if second { &mut poses.b } else { &mut poses.a }) = vpd;
                            poses.refresh();
                            moved = true;
                        }
                        Err(e) => self.error = Some(format!("{}: {e}", file_name(&path))),
                    }
                }
            }
            Some(Ask::Open) => {
                if let Some(path) = dialog(t!("Две позы"), "spd").pick_file() {
                    let read = std::fs::read(&path).ok().and_then(|b| Between::from_text(&String::from_utf8_lossy(&b)));
                    match read {
                        Some(made) => (poses, moved) = (made, true),
                        None => self.error = Some(t!("{}: это не файл с двумя позами", file_name(&path))),
                    }
                }
            }
            Some(Ask::Save) => {
                if let Some(path) = dialog(t!("Две позы"), "spd").set_file_name("pose.spd").save_file() {
                    match std::fs::write(&path, poses.to_text()) {
                        Ok(()) => self.say(t!("Сохранено: {}", file_name(&path))),
                        Err(e) => self.error = Some(format!("{}: {e}", file_name(&path))),
                    }
                }
            }
            None => {}
        }
        if moved {
            self.apply_between(&poses);
        }
        self.form.shaping.poses = poses;
        self.dialogs.poses = open;
    }

    /// Поставить модель в позу между А и Б.
    fn apply_between(&mut self, poses: &Between) {
        self.enter_pose();
        let Some(p) = self.model.as_ref().map(|m| m.doc.pmx()) else { return };
        let find = |name: &str, morph: bool| match morph {
            true => p.morphs.iter().position(|m| m.name == name),
            false => p.bones.iter().position(|b| b.name == name),
        };
        let found: Vec<_> = poses.parts.iter().filter_map(|part| Some((find(&part.0, part.1)?, part))).collect();
        for (index, (name, morph, t, _)) in found {
            if *morph {
                let (a, b) = (weight(&poses.a, name), weight(&poses.b, name));
                self.set_morph_weight(index, a + (b - a) * t);
                continue;
            }
            let ((ta, ra), (tb, rb)) = (bone(&poses.a, name), bone(&poses.b, name));
            let turn = Quat::from_array(ra).normalize().slerp(Quat::from_array(rb).normalize(), *t);
            self.set_pose(index, Vec3::from(ta).lerp(tb.into(), *t).into(), turn.to_array());
        }
    }
}

/// Добавить морф и показать его в рамке «表情», как это делает прежний редактор.
pub(super) fn add_morph(p: &mut Pmx, morph: pmx::Morph) -> usize {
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
    fn two_poses_survive_the_file() {
        let mut poses = Between::default();
        let bone = |x: f32| VpdBone { name: "頭".into(), translation: [x, 0.0, 0.5], rotation: [0.0, 0.0, 0.0, 1.0] };
        (poses.a.bones, poses.b.bones) = (vec![bone(0.0)], vec![bone(2.0)]);
        poses.b.morphs = vec![("あ".into(), 0.75)];
        poses.refresh();
        assert_eq!(poses.parts.len(), 2);
        let read = Between::from_text(&poses.to_text()).unwrap();
        assert_eq!((&read.a.bones, &read.b.bones), (&poses.a.bones, &poses.b.bones));
        assert_eq!((weight(&read.a, "あ"), weight(&read.b, "あ")), (0.0, 0.75));
        assert!(Between::from_text("мусор").is_none());
    }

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
