//! Шаблоны мягких тел и раскрывающиеся настройки вкладки «Мягкие тела».

use std::path::PathBuf;

use mmd_format::pmx::{SoftBody, SoftBodyAnchor, SoftBodyFlags};
use pmx_doc::softbody;

use super::*;

#[derive(Default)]
pub(in crate::app) struct Soft {
    /// В 3D-виде виден только материал мягкого тела, и какой именно.
    pub only: bool,
    pub shown: i32,
    /// Номера закреплённых вершин, которые набирают.
    pub typed: Option<String>,
    /// Настройки раскрыты; можно ли править кластеры.
    open: bool,
    /// Настройки уже закрывали: надпись кнопки с этого времени другая.
    closed: bool,
    clusters: bool,
    presets: Option<Vec<SoftBody>>,
    preset: Option<usize>,
}

#[derive(Clone, Copy)]
pub(in crate::app) enum Ask {
    /// Галочку нажали: показать только этот материал или снова всё.
    Only(i32),
    /// Галочка стоит, а материал уже другой.
    Follow(i32),
    Anchor(SoftBodyAnchor),
    OpenPresets,
}

/// Файл с шаблонами рядом с настройками. Пока его не открывали, шаблоны берутся из программы.
fn presets_file() -> Option<PathBuf> {
    Some(crate::settings::Settings::default_path()?.with_file_name("SoftBody.txt"))
}

fn presets() -> Vec<SoftBody> {
    let own = presets_file().and_then(|path| std::fs::read(path).ok()).map(|bytes| csv::from_file_bytes(&bytes));
    let read = |text: &str| {
        let mut p = Pmx::default();
        csv::paste(&mut p, text, Some(List::SoftBodies));
        p.soft_bodies
    };
    own.map(|text| read(&text)).filter(|list| !list.is_empty()).unwrap_or_else(|| read(softbody::TEMPLATES))
}

type Value = fn(&mut SoftBody) -> &mut f32;
type Count = fn(&mut SoftBody) -> &mut i32;

const LEFT: [(&str, f32, usize, f32, Value); 15] = [
    ("VCF", 53.0, 2, 0.0, |b| &mut b.vcf),
    ("DP", 73.0, 3, 0.0, |b| &mut b.dp),
    ("DG", 93.0, 4, 0.0, |b| &mut b.dg),
    ("LF", 113.0, 3, 0.0, |b| &mut b.lf),
    ("PR", 133.0, 2, -1.0, |b| &mut b.pr),
    ("VC", 153.0, 2, 0.0, |b| &mut b.vc),
    ("DF", 174.0, 2, 0.0, |b| &mut b.df),
    ("MT", 194.0, 2, 0.0, |b| &mut b.mt),
    ("CHR", 214.0, 2, 0.0, |b| &mut b.chr),
    ("KHR", 234.0, 2, 0.0, |b| &mut b.khr),
    ("SHR", 254.0, 2, 0.0, |b| &mut b.shr),
    ("AHR", 274.0, 2, 0.0, |b| &mut b.ahr),
    ("LST", 319.0, 2, 0.0, |b| &mut b.lst),
    ("AST", 299.0, 2, 0.0, |b| &mut b.ast),
    ("VST", 319.0, 2, 0.0, |b| &mut b.vst),
];
const CLUSTERS: [(&str, f32, Value); 6] = [
    ("SRHR_CL", 53.0, |b| &mut b.srhr_cl),
    ("SKHR_CL", 73.0, |b| &mut b.skhr_cl),
    ("SSHR_CL", 93.0, |b| &mut b.sshr_cl),
    ("SR_SPLT_CL", 113.0, |b| &mut b.sr_splt_cl),
    ("SK_SPLT_CL", 133.0, |b| &mut b.sk_splt_cl),
    ("SS_SPLT_CL", 153.0, |b| &mut b.ss_splt_cl),
];
const REPEATS: [(&str, f32, Count); 4] = [
    ("V_IT", 200.0, |b| &mut b.v_it),
    ("P_IT", 220.0, |b| &mut b.p_it),
    ("D_IT", 240.0, |b| &mut b.d_it),
    ("C_IT", 260.0, |b| &mut b.c_it),
];

/// Угол раскрывающейся части на странице.
pub(super) const CORNER: egui::Vec2 = vec2(176.0, 307.0);

/// Галочка, утопленная подпись, ползунок и поле в ряд. Поле принимает число по Enter и ползунком не
/// ограничено; галочка в старом редакторе ничего не включает и всегда серая.
fn knob(
    form: &mut Form<'_>,
    title: &str,
    (x, y, w, named): (f32, f32, f32, f32),
    value: f32,
    low: f32,
    high: f32,
    digits: usize,
) -> Option<f32> {
    let (x, y) = (x + CORNER.x, y + CORNER.y);
    form.c.tick(form.at(x + 3.0, y + 4.0, 12.0, 12.0), true, false, false, false);
    sunken(form, form.at(x + 24.0, y + 1.0, named, 18.0));
    form.label(x + 26.0, y + 3.0, named - 4.0, title);
    let (left, field) = (x + 26.0 + named, x + w - 43.0);
    let moved = form.track(title, (left, y + 1.0, field - left, 18.0), value, (low, high));
    // У ползунка сто делений, у целых чисел — по одному на единицу.
    let steps = if digits == 0 { high - low } else { 100.0 };
    let keyed = form.c.slider_keys(title, form.at(left, y + 1.0, field - left, 18.0), steps as i32, form.on) as f32;
    let shown = if form.blank { String::new() } else { format!("{value:.digits$}") };
    form.c.by_enter = true;
    let typed = form.c.field_aligned(title, form.at(field, y, 40.0, 19.0), &shown, form.on, Align2::RIGHT_CENTER);
    form.c.by_enter = false;
    let typed = typed.and_then(|text| {
        let text = text.trim().replace(',', ".");
        if digits == 0 { text.parse::<i32>().ok().map(|v| v as f32) } else { text.parse().ok() }
    });
    let scale = 10f32.powi(digits as i32);
    let step = |v: f32| ((v - low) / (high - low) * steps).round() / steps * (high - low) + low;
    // Клавиши двигают бегунок, а он стоит на целом делении и за края не выходит.
    let now = (((value - low) / (high - low)).clamp(0.0, 1.0) * steps + 1e-3).floor();
    let next = (now + keyed).clamp(0.0, steps);
    let keyed = (next != now).then(|| next / steps * (high - low) + low);
    let moved = moved.map(step).or(keyed).map(|v| (v * scale).round() / scale);
    // Нескольким телам число, принятое по Enter, достаётся, даже если у первого оно такое и было.
    let again = form.c.again && typed.is_some();
    typed.or(moved).filter(|v| v.is_finite() && (again || *v != value))
}

/// Утопленная рамка вокруг подписи.
fn sunken(form: &Form<'_>, rect: Rect) {
    let painter = form.c.ui.painter();
    let (dark, light) = (Stroke::new(1.0, Color32::from_gray(160)), Stroke::new(1.0, Color32::WHITE));
    painter.hline(rect.x_range(), rect.bottom() - 0.5, light);
    painter.vline(rect.right() - 0.5, rect.y_range(), light);
    painter.hline(rect.x_range(), rect.top() + 0.5, dark);
    painter.vline(rect.left() + 0.5, rect.y_range(), dark);
}

pub(super) fn panel(form: &mut Form<'_>, doc: &mut Document, state: &mut FormState, each: &[usize], b: &SoftBody, wishes: &mut Vec<Wish>) {
    let s = Sections::SOFT_BODIES;
    let state = &mut state.soft;
    let presets = state.presets.get_or_insert_with(presets);
    form.vector(334.0, 277.0, 78.0, t!("Шаблоны:"));
    let caption = form.tag.take();
    let names: Vec<String> =
        std::iter::once("-".to_owned()).chain(presets.iter().map(|b| crate::i18n::dynamic(&b.name).to_owned())).collect();
    state.preset = state.preset.filter(|n| *n <= presets.len());
    if let Some(v) = form.combo(t!("Шаблон мягкого тела"), 416.0, 274.0, 131.0, &names, state.preset) {
        state.preset = Some(v);
        if let Some(preset) = v.checked_sub(1).and_then(|v| presets.get(v)) {
            form.settled = true;
            doc.edit("Заготовка мягкого тела", s, |p| {
                each.iter().for_each(|i| softbody::copy_config(preset, &mut p.soft_bodies[*i]));
            });
        }
    }
    if let Some(caption) = caption {
        egui::Popup::context_menu(&caption).id(caption.id.with("меню шаблонов")).show(|ui| {
            use crate::app::legacy::menu_row;
            ui.spacing_mut().item_spacing.y = 0.0;
            if menu_row(ui, "Копировать|C", "", None, form.on).clicked() {
                ui.ctx().copy_text(softbody::template(b));
                ui.close();
            }
            ui.separator();
            if menu_row(ui, "Открыть|O", "", None, true).clicked() {
                wishes.push(Wish::Soft(Ask::OpenPresets));
                ui.close();
            }
            if menu_row(ui, "Обновить|L", "", None, true).clicked() {
                (state.presets, state.preset) = (None, None);
                ui.close();
            }
        });
    }
    let on = std::mem::replace(&mut form.on, true);
    let sign = match (state.open, state.closed) {
        (true, _) => t!("↑Закрыть"),
        (_, true) => t!("↓Ещё"),
        _ => t!("Ещё ↓"),
    };
    if form.press(558.0, 273.0, 75.0, 23.0, sign) {
        state.closed = state.open;
        state.open ^= true;
        wishes.push(Wish::Stretch(if state.open { 350.0 } else { 0.0 }));
    }
    form.on = on;
    if state.open {
        config(form, doc, state, each, b);
    }
}

fn config(form: &mut Form<'_>, doc: &mut Document, state: &mut Soft, each: &[usize], b: &SoftBody) {
    let i = each.first().copied().unwrap_or(0);
    let s = Sections::SOFT_BODIES;
    let label = "Параметр мягкого тела";
    let (x, y) = (CORNER.x, CORNER.y);
    let mut flag = |form: &mut Form<'_>, at: (f32, f32, f32), title: &str, bit: SoftBodyFlags| {
        let set = b.flags.contains(bit);
        if form.check(x + at.0, y + at.1, at.2, title, set) {
            doc.edit(label, s, |p| p.soft_bodies[i].flags.set(bit, !set));
        }
    };
    flag(form, (15.0, 6.0, 64.0), "B-Link", SoftBodyFlags::B_LINK);
    flag(form, (15.0, 22.0, 150.0), t!("Пересечение ссылок"), SoftBodyFlags::LINK_CROSS);
    form.part(state.clusters, |f| flag(f, (149.0, 6.0, 62.0), t!("Кластер"), SoftBodyFlags::CLUSTER));
    if let Some(v) = form.int(t!("Длина связи"), x + 80.0, y + 4.0, 50.0, b.bending_link_distance) {
        doc.edit(label, s, |p| each.iter().for_each(|i| p.soft_bodies[*i].bending_link_distance = v));
    }
    if let Some(v) = form.part(state.clusters, |f| f.int(t!("Число кластеров"), x + 212.0, y + 5.0, 40.0, b.cluster_count)) {
        doc.edit(label, s, |p| each.iter().for_each(|i| p.soft_bodies[*i].cluster_count = v));
    }
    form.label(x + 258.0, y + 8.0, 34.0, "Aero");
    let models = ["V_Point", "V_TwoSided", "V_OneSided", "F_TwoSided", "F_OneSided"].map(str::to_owned);
    let model = form.on.then_some(usize::try_from(b.aero_model).unwrap_or(0));
    if let Some(v) = form.combo(t!("Модель обдува"), x + 293.0, y + 5.0, 92.0, &models, model) {
        doc.edit(label, s, |p| p.soft_bodies[i].aero_model = v as i32);
    }
    if form.press(x + 397.0, y + 3.0, 55.0, 23.0, t!("Сброс")) {
        form.settled = true;
        doc.edit(label, s, |p| each.iter().for_each(|i| softbody::copy_config(&softbody::fresh(), &mut p.soft_bodies[*i])));
    }
    let on = std::mem::replace(&mut form.on, true);
    if form.toggle(x + 375.0, y + 26.0, 77.0, 23.0, t!("Вкл. отраж"), state.clusters) {
        state.clusters ^= true;
    }
    form.on = on;
    let captions = [
        (94.0, 37.0, t!("- настройка -"), true),
        (303.0, 37.0, t!("- кластер -"), state.clusters),
        (296.0, 184.0, t!("- повтор -"), true),
        (94.0, 307.0, t!("- материал -"), true),
    ];
    for (cx, cy, title, live) in captions {
        form.part(live, |f| f.label(x + cx, y + cy - 1.0, 80.0, title));
    }
    let mut old = b.clone();
    for (title, row, digits, low, field) in LEFT {
        let left = if matches!(title, "AST" | "VST") { (219.0, row, 200.0, 60.0) } else { (12.0, row, 200.0, 60.0) };
        if let Some(v) = knob(form, title, left, *field(&mut old), low, 1.0, digits) {
            doc.edit_held(label, s, 12 << 48 | row as u64, |p| each.iter().for_each(|i| *field(&mut p.soft_bodies[*i]) = v));
        }
    }
    for (title, row, field) in CLUSTERS {
        let now = *field(&mut old);
        if let Some(v) = form.part(state.clusters, |f| knob(f, title, (229.0, row, 220.0, 80.0), now, 0.0, 1.0, 2)) {
            doc.edit_held(label, s, 13 << 48 | row as u64, |p| each.iter().for_each(|i| *field(&mut p.soft_bodies[*i]) = v));
        }
    }
    for (title, row, field) in REPEATS {
        let now = *field(&mut old) as f32;
        let own = title != "C_IT" || state.clusters;
        if let Some(v) = form.part(own, |f| knob(f, title, (229.0, row, 220.0, 80.0), now, 0.0, 10.0, 0)) {
            doc.edit_held(label, s, 14 << 48 | row as u64, |p| each.iter().for_each(|i| *field(&mut p.soft_bodies[*i]) = v as i32));
        }
    }
}

impl App {
    /// Оставить на виду материал мягкого тела. Материала с таким номером нет — видно то же, что и было.
    fn follow_soft(&mut self, material: i32) {
        self.form.soft.shown = material;
        let count = self.model.as_ref().map_or(0, |m| m.doc.pmx().materials.len());
        if let Some(material) = usize::try_from(material).ok().filter(|m| self.form.soft.only && *m < count) {
            self.mask_to_materials((0..count).map(|m| m == material).collect());
        }
    }

    pub(in crate::app) fn soft_ask(&mut self, ask: Ask, _: &egui::Context) {
        match ask {
            Ask::Only(material) => {
                self.switch_materials(self.form.soft.only);
                self.follow_soft(material);
            }
            Ask::Follow(material) => self.follow_soft(material),
            Ask::Anchor(anchor) => {
                // В 3D-виде выбирается только то, чья кнопка вида нажата.
                let kinds = self.view_kinds();
                let Some(model) = &mut self.model else { return };
                if kinds.contains(&Tab::Bodies)
                    && let Some(body) = usize::try_from(anchor.rigid_body).ok().filter(|b| *b < model.doc.pmx().rigid_bodies.len())
                {
                    model.selection.of(List::Bodies).set(Some(body));
                }
                if kinds.contains(&Tab::Vertices) && (anchor.vertex as usize) < model.vertex_selection.len() {
                    model.select_vertices([anchor.vertex as usize], SelectMode::Replace);
                }
            }
            Ask::OpenPresets => {
                let Some(path) = presets_file() else { return };
                if !path.exists() {
                    let text = format!("\u{feff}{}", softbody::TEMPLATES);
                    if let Err(e) = std::fs::create_dir_all(path.parent().unwrap_or(&path)).and_then(|()| std::fs::write(&path, text)) {
                        self.error = Some(e.to_string());
                        return;
                    }
                }
                self.open_outside(&path);
            }
        }
    }
}
