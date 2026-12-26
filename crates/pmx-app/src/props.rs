//! Редакторы свойств выбранного объекта. Каждое поле читает значение из
//! документа, а при изменении отправляет в него правку — напрямую модель
//! отсюда не меняется, поэтому любое действие можно отменить.

use std::ops::RangeInclusive;

use eframe::egui;
use mmd_format::pmx::{
    BodyMode, BodyShape, BoneFlags, FrameItem, IkLimit, IkLink, JointKind, MaterialFlags, MorphPanel, Pmx, SoftBodyFlags, SoftBodyShape,
    SphereMode, Toon,
};
use pmx_doc::{Document, Sections, softbody};

const MATERIAL: u64 = 1;
const BONE: u64 = 2;
const MORPH: u64 = 3;
const INFO: u64 = 4;
const BODY: u64 = 5;
const JOINT: u64 = 6;

const TEXTURE: u64 = 7;
const FRAME: u64 = 8;
const SOFT: u64 = 9;

const DEGREES: f32 = 180.0 / std::f32::consts::PI;

/// Ключ серии правок: одно поле одного объекта.
fn key(kind: u64, index: usize, field: u64) -> u64 {
    kind << 56 | field << 40 | index as u64
}

pub(crate) fn grid(ui: &mut egui::Ui, id: &str, contents: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id).num_columns(2).spacing([10.0, 6.0]).show(ui, contents);
}

pub(crate) fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(8.0);
    ui.strong(title);
    ui.separator();
}

// ───────────────────────────── строки с полями ─────────────────────────────

/// Строка «подпись — текстовое поле». Возвращает новый текст, если его изменили.
pub(crate) fn text_row(ui: &mut egui::Ui, label: &str, value: &str) -> Option<String> {
    let label = ui.label(label);
    let mut text = value.to_owned();
    let changed = ui.add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY)).labelled_by(label.id).changed();
    ui.end_row();
    changed.then_some(text)
}

fn multiline(ui: &mut egui::Ui, label: &str, value: &str, rows: usize) -> Option<String> {
    let label = ui.label(label);
    let mut text = value.to_owned();
    let edit = egui::TextEdit::multiline(&mut text).desired_width(f32::INFINITY).desired_rows(rows);
    ui.add(edit).labelled_by(label.id).changed().then_some(text)
}

fn rgb_row(ui: &mut egui::Ui, label: &str, value: [f32; 3]) -> Option<[f32; 3]> {
    let label = ui.label(label);
    let mut color = value;
    let changed = ui.color_edit_button_rgb(&mut color).labelled_by(label.id).changed();
    ui.end_row();
    changed.then_some(color)
}

pub(crate) fn read_only_row(ui: &mut egui::Ui, label: &str, value: impl Into<egui::WidgetText>) {
    ui.weak(label);
    ui.label(value);
    ui.end_row();
}

/// Строка с одним числом.
pub(crate) fn number_row(ui: &mut egui::Ui, label: &str, value: f32, speed: f64, range: RangeInclusive<f32>) -> Option<f32> {
    let label = ui.label(label);
    let mut number = value;
    let changed = ui.add(egui::DragValue::new(&mut number).speed(speed).range(range).max_decimals(4)).labelled_by(label.id).changed();
    ui.end_row();
    changed.then_some(number)
}

fn integer_row(ui: &mut egui::Ui, label: &str, value: i32, range: RangeInclusive<i32>) -> Option<i32> {
    let label = ui.label(label);
    let mut number = value;
    let changed = ui.add(egui::DragValue::new(&mut number).speed(0.1).range(range)).labelled_by(label.id).changed();
    ui.end_row();
    changed.then_some(number)
}

/// Место для «пилюль»: они переносятся на новую строку, а таблица знает их настоящую высоту.
fn chips(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.vertical(|ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 0.0;
            ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
            add(ui);
        });
    });
}

/// Переключатель-«пилюля»: включённый залит главным цветом. Возвращает `true`, если его нажали.
pub(crate) fn chip(ui: &mut egui::Ui, on: &mut bool, title: &str) -> bool {
    let font = egui::FontId::proportional(12.5);
    let v = ui.visuals();
    let accent = crate::theme::accent(ui);
    let color = if *on { v.selection.stroke.color } else { v.weak_text_color() };
    let galley = ui.painter().layout_no_wrap(title.to_owned(), font, color);
    let (rect, response) = ui.allocate_exact_size(galley.size() + egui::vec2(20.0, 8.0), egui::Sense::click());
    let v = ui.visuals();
    let (fill, line) = match (*on, response.hovered()) {
        (true, _) => (v.selection.bg_fill, accent),
        (false, true) => (v.widgets.hovered.bg_fill, v.widgets.hovered.bg_fill),
        (false, false) => (v.widgets.inactive.bg_fill, v.widgets.inactive.bg_fill),
    };
    ui.painter().rect(rect, rect.height() * 0.5, fill, egui::Stroke::new(1.0, line), egui::StrokeKind::Inside);
    ui.painter().galley(rect.min + egui::vec2(10.0, 4.0), galley, color);
    let pressed = response.clicked();
    *on ^= pressed;
    let now = *on;
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, now, title));
    pressed
}

/// Строка с тремя числами. `scale` переводит хранимое значение в показываемое
/// (радианы в градусы). Меняется только та составляющая, которую тронули:
/// остальные не проходят через пересчёт и не теряют точность.
pub(crate) fn vector_row(ui: &mut egui::Ui, label: &str, value: [f32; 3], speed: f64, scale: f32) -> Option<[f32; 3]> {
    let label = ui.label(label);
    let mut result = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for (axis, letter) in ["X", "Y", "Z"].into_iter().enumerate() {
            let mut shown = value[axis] * scale;
            // Буква оси того же цвета, что и рукоятка манипулятора.
            let (place, _) = ui.allocate_exact_size(egui::vec2(12.0, 18.0), egui::Sense::hover());
            let color = crate::gizmo::AXIS_COLORS[axis];
            ui.painter().text(place.center(), egui::Align2::CENTER_CENTER, letter, egui::FontId::proportional(12.0), color);
            let field = egui::DragValue::new(&mut shown).speed(speed).max_decimals(4);
            if ui.add(field).labelled_by(label.id).changed() {
                let mut next = result.unwrap_or(value);
                next[axis] = shown / scale;
                result = Some(next);
            }
        }
    });
    ui.end_row();
    result
}

/// Выпадающий список. Возвращает номер выбранного варианта, если выбор изменился.
fn combo(ui: &mut egui::Ui, label: &egui::Response, id: &str, current: usize, options: &[String]) -> Option<usize> {
    let mut picked = None;
    let shown = options.get(current).map_or("?", String::as_str);
    egui::ComboBox::from_id_salt(id)
        .selected_text(shown)
        .width(ui.available_width().min(260.0))
        // Короткие списки показываются целиком, без прокрутки.
        .height(360.0)
        .show_ui(ui, |ui| {
            for (i, option) in options.iter().enumerate() {
                if ui.selectable_label(i == current, option.as_str()).clicked() && i != current {
                    picked = Some(i);
                }
            }
        })
        .response
        .labelled_by(label.id);
    picked
}

pub(crate) fn combo_row(ui: &mut egui::Ui, label: &str, id: &str, current: usize, options: &[String]) -> Option<usize> {
    let label = ui.label(label);
    let picked = combo(ui, &label, id, current, options);
    ui.end_row();
    picked
}

/// Ссылка на объект по номеру: выпадающий список с поиском. В больших
/// моделях костей сотни, без поиска нужную не найти.
pub(crate) fn reference_row(ui: &mut egui::Ui, label: &str, id: &str, current: i32, names: &[&str]) -> Option<i32> {
    let label = ui.label(label);
    let shown = match usize::try_from(current).ok().and_then(|i| names.get(i)) {
        Some(name) => format!("{current}: {name}"),
        None if current < 0 => t!("— нет —").to_owned(),
        None => t!("{}: (не существует)", current),
    };
    let filter_id = ui.make_persistent_id((id, t!("поиск")));
    let mut picked = None;
    egui::ComboBox::from_id_salt(id)
        .selected_text(shown)
        .width(ui.available_width().min(260.0))
        // Щелчок по полю поиска не должен закрывать список.
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            let mut filter: String = ui.data(|d| d.get_temp(filter_id)).unwrap_or_default();
            ui.add(egui::TextEdit::singleline(&mut filter).hint_text(t!("Поиск по имени или номеру")).desired_width(240.0));
            let needle = filter.to_lowercase();
            ui.data_mut(|d| d.insert_temp(filter_id, filter));

            if needle.is_empty() && ui.selectable_label(current < 0, t!("— нет —")).clicked() {
                picked = Some(-1);
            }
            let matching: Vec<usize> = (0..names.len())
                .filter(|&i| needle.is_empty() || names[i].to_lowercase().contains(&needle) || i.to_string() == needle)
                .collect();
            let row_height = ui.spacing().interact_size.y;
            egui::ScrollArea::vertical().max_height(260.0).show_rows(ui, row_height, matching.len(), |ui, range| {
                for &i in &matching[range] {
                    if ui.selectable_label(i as i32 == current, format!("{i}: {}", names[i])).clicked() {
                        picked = Some(i as i32);
                    }
                }
            });
            if picked.is_some() {
                ui.close();
            }
        })
        .response
        .labelled_by(label.id);
    ui.end_row();
    picked.filter(|p| *p != current)
}

fn bone_names(pmx: &Pmx) -> Vec<&str> {
    pmx.bones.iter().map(|b| b.name.as_str()).collect()
}

fn body_names(pmx: &Pmx) -> Vec<&str> {
    pmx.rigid_bodies.iter().map(|b| b.name.as_str()).collect()
}

// ───────────────────────────── сведения о модели ─────────────────────────────

pub fn info(ui: &mut egui::Ui, doc: &mut Document) {
    let info = doc.pmx().info.clone();
    let version = doc.pmx().header.version;
    grid(ui, "имя модели", |ui| {
        if let Some(v) = text_row(ui, t!("Имя"), &info.name) {
            doc.edit_merged("Имя модели", Sections::INFO, key(INFO, 0, 1), |p| p.info.name = v);
        }
        if let Some(v) = text_row(ui, t!("Имя (англ.)"), &info.name_en) {
            doc.edit_merged("Английское имя модели", Sections::INFO, key(INFO, 0, 2), |p| p.info.name_en = v);
        }
        // Версию формата меняют явно: молча повышать или понижать её при
        // сохранении, как делал оригинал, нельзя.
        let versions = ["PMX 2.0".to_owned(), "PMX 2.1".to_owned()];
        if let Some(pick) = combo_row(ui, t!("Формат"), t!("формат"), usize::from(version >= 2.1), &versions) {
            doc.edit("Версия формата", Sections::HEADER, |p| p.header.version = if pick == 1 { 2.1 } else { 2.0 });
        }
    });
    ui.add_space(6.0);
    if let Some(v) = multiline(ui, t!("Комментарий"), &info.comment, 5) {
        doc.edit_merged("Комментарий", Sections::INFO, key(INFO, 0, 3), |p| p.info.comment = v);
    }
    ui.add_space(6.0);
    if let Some(v) = multiline(ui, t!("Комментарий (англ.)"), &info.comment_en, 5) {
        doc.edit_merged("Английский комментарий", Sections::INFO, key(INFO, 0, 4), |p| p.info.comment_en = v);
    }
}

// ───────────────────────────── материал ─────────────────────────────

const SPHERE_MODES: [(SphereMode, &str); 4] = [
    (SphereMode::None, "нет"),
    (SphereMode::Multiply, "умножение (.sph)"),
    (SphereMode::Add, "сложение (.spa)"),
    (SphereMode::SubTexture, "вторая текстура по доп. UV"),
];

/// Варианты для выбора текстуры: «нет» и вся таблица текстур модели.
fn texture_options(pmx: &Pmx) -> Vec<String> {
    std::iter::once(t!("— нет —").to_owned()).chain(pmx.textures.iter().enumerate().map(|(i, t)| format!("{i}: {t}"))).collect()
}

/// Номер варианта в списке для индекса текстуры из файла.
fn texture_option(index: i32, count: usize) -> usize {
    usize::try_from(index).ok().filter(|i| *i < count).map_or(0, |i| i + 1)
}

pub fn material(ui: &mut egui::Ui, doc: &mut Document, i: usize) {
    let Some(m) = doc.pmx().materials.get(i).cloned() else { return };
    let textures = texture_options(doc.pmx());
    let texture_count = textures.len() - 1;
    let k = |field| key(MATERIAL, i, field);
    let s = Sections::MATERIALS;

    grid(ui, "материал", |ui| {
        if let Some(v) = text_row(ui, t!("Имя"), &m.name) {
            doc.edit_merged("Имя материала", s, k(1), |p| p.materials[i].name = v);
        }
        if let Some(v) = text_row(ui, t!("Имя (англ.)"), &m.name_en) {
            doc.edit_merged("Английское имя материала", s, k(2), |p| p.materials[i].name_en = v);
        }

        if let Some(v) = rgb_row(ui, t!("Цвет"), [m.diffuse[0], m.diffuse[1], m.diffuse[2]]) {
            doc.edit_merged("Цвет материала", s, k(3), |p| p.materials[i].diffuse[..3].copy_from_slice(&v));
        }
        let label = ui.label(t!("Непрозрачность"));
        let mut alpha = m.diffuse[3];
        if ui.add(egui::Slider::new(&mut alpha, 0.0..=1.0)).labelled_by(label.id).changed() {
            doc.edit_merged("Непрозрачность материала", s, k(4), |p| p.materials[i].diffuse[3] = alpha);
        }
        ui.end_row();
        if let Some(v) = rgb_row(ui, t!("Окружение"), m.ambient) {
            doc.edit_merged("Цвет окружения", s, k(5), |p| p.materials[i].ambient = v);
        }
        if let Some(v) = rgb_row(ui, t!("Блик"), m.specular) {
            doc.edit_merged("Цвет блика", s, k(6), |p| p.materials[i].specular = v);
        }
        if let Some(v) = number_row(ui, t!("Степень блика"), m.specular_power, 0.2, 0.0..=10_000.0) {
            doc.edit_merged("Степень блика", s, k(7), |p| p.materials[i].specular_power = v);
        }

        ui.label(t!("Отрисовка"));
        let modern = doc.pmx().header.version >= 2.1;
        chips(ui, |ui| {
            for (flag, title) in [
                (MaterialFlags::DOUBLE_SIDED, t!("Обе стороны")),
                (MaterialFlags::GROUND_SHADOW, t!("Тень на земле")),
                (MaterialFlags::CAST_SHADOW, t!("Отбрасывает тень")),
                (MaterialFlags::RECEIVE_SHADOW, t!("Принимает тень")),
                (MaterialFlags::EDGE, t!("Контур")),
                (MaterialFlags::VERTEX_COLOR, t!("Цвет вершин")),
                (MaterialFlags::POINTS, t!("Точками")),
                (MaterialFlags::LINES, t!("Линиями")),
            ] {
                let mut on = m.flags.contains(flag);
                let stroke = flag == MaterialFlags::POINTS || flag == MaterialFlags::LINES;
                // Последние три есть только в PMX 2.1.
                if !on && !modern && (stroke || flag == MaterialFlags::VERTEX_COLOR) {
                    continue;
                }
                if chip(ui, &mut on, title) {
                    doc.edit(&t!("Материал: {}", title.to_lowercase()), s, |p| {
                        let flags = &mut p.materials[i].flags;
                        if stroke {
                            flags.set(MaterialFlags::POINTS, false);
                            flags.set(MaterialFlags::LINES, false);
                        }
                        flags.set(flag, on);
                    });
                }
            }
        });
        ui.end_row();

        let label = ui.label(t!("Цвет контура"));
        let mut edge = m.edge_color;
        if ui.color_edit_button_rgba_unmultiplied(&mut edge).labelled_by(label.id).changed() {
            doc.edit_merged("Цвет контура", s, k(20), |p| p.materials[i].edge_color = edge);
        }
        ui.end_row();
        if let Some(v) = number_row(ui, t!("Толщина контура"), m.edge_size, 0.02, 0.0..=100.0) {
            doc.edit_merged("Толщина контура", s, k(21), |p| p.materials[i].edge_size = v);
        }

        if let Some(pick) = combo_row(ui, t!("Текстура"), t!("текстура"), texture_option(m.texture, texture_count), &textures)
        {
            doc.edit("Текстура материала", s, |p| p.materials[i].texture = pick as i32 - 1);
        }
        if let Some(pick) = combo_row(ui, t!("Сфера"), t!("сфера"), texture_option(m.sphere, texture_count), &textures) {
            doc.edit("Сфера материала", s, |p| p.materials[i].sphere = pick as i32 - 1);
        }
        let modes: Vec<String> = SPHERE_MODES.iter().map(|(_, title)| crate::i18n::tr(title).to_owned()).collect();
        let current = SPHERE_MODES.iter().position(|(mode, _)| *mode == m.sphere_mode).unwrap_or(0);
        if let Some(pick) = combo_row(ui, t!("Режим сферы"), t!("режим сферы"), current, &modes) {
            doc.edit("Режим сферы", s, |p| p.materials[i].sphere_mode = SPHERE_MODES[pick].0);
        }

        // Toon: нет, десять стандартных, затем текстуры модели.
        let mut toons: Vec<String> = vec![t!("— нет —").to_owned()];
        toons.extend((1..=10).map(|n| t!("стандартный toon{}.bmp", format!("{:02}", n))));
        toons.extend(textures.iter().skip(1).cloned());
        let current = match m.toon {
            Toon::Shared(n) if n < 10 => 1 + n as usize,
            Toon::Shared(_) => 0,
            Toon::Texture(t) => match texture_option(t, texture_count) {
                0 => 0,
                option => 10 + option,
            },
        };
        if let Some(pick) = combo_row(ui, "Toon", "toon", current, &toons) {
            let toon = match pick {
                0 => Toon::Texture(-1),
                1..=10 => Toon::Shared(pick as u8 - 1),
                _ => Toon::Texture(pick as i32 - 11),
            };
            doc.edit("Toon материала", s, |p| p.materials[i].toon = toon);
        }

        read_only_row(ui, t!("Треугольников"), (m.index_count / 3).to_string());
    });
    ui.add_space(6.0);
    if let Some(v) = multiline(ui, t!("Заметка"), &m.memo, 3) {
        doc.edit_merged("Заметка материала", s, k(30), |p| p.materials[i].memo = v);
    }
}

// ───────────────────────────── кость ─────────────────────────────

/// Флажок, переключающий один флаг кости.
fn bone_flag(ui: &mut egui::Ui, doc: &mut Document, i: usize, flags: BoneFlags, flag: BoneFlags, title: &str) {
    let mut on = flags.contains(flag);
    if chip(ui, &mut on, title) {
        doc.edit(&t!("Кость: {}", title.to_lowercase()), Sections::BONES, |p| p.bones[i].flags.set(flag, on));
    }
}

pub fn bone(ui: &mut egui::Ui, doc: &mut Document, i: usize) {
    let Some(b) = doc.pmx().bones.get(i).cloned() else { return };
    // Имена копируются: список нужен и тогда, когда документ уже меняется.
    let names: Vec<String> = doc.pmx().bones.iter().map(|x| x.name.clone()).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let k = |field| key(BONE, i, field);
    let s = Sections::BONES;

    grid(ui, "кость", |ui| {
        if let Some(v) = text_row(ui, t!("Имя"), &b.name) {
            doc.edit_merged("Имя кости", s, k(1), |p| p.bones[i].name = v);
        }
        if let Some(v) = text_row(ui, t!("Имя (англ.)"), &b.name_en) {
            doc.edit_merged("Английское имя кости", s, k(2), |p| p.bones[i].name_en = v);
        }
        if let Some(v) = vector_row(ui, t!("Позиция"), b.position, 0.01, 1.0) {
            doc.edit_merged("Позиция кости", s, k(3), |p| p.bones[i].position = v);
        }
        if let Some(v) = reference_row(ui, t!("Родитель"), t!("родитель"), b.parent, &names) {
            doc.edit("Родитель кости", s, |p| p.bones[i].parent = v);
        }
        if let Some(v) = integer_row(ui, t!("Слой"), b.layer, 0..=1000) {
            doc.edit_merged("Слой кости", s, k(4), |p| p.bones[i].layer = v);
        }

        ui.label(t!("Свойства"));
        chips(ui, |ui| {
            for (flag, title) in [
                (BoneFlags::ROTATABLE, t!("Вращение")),
                (BoneFlags::MOVABLE, t!("Перемещение")),
                (BoneFlags::VISIBLE, t!("Видимая")),
                (BoneFlags::ENABLED, t!("Управляемая")),
                (BoneFlags::AFTER_PHYSICS, t!("После физики")),
            ] {
                bone_flag(ui, doc, i, b.flags, flag, title);
            }
        });
        ui.end_row();

        // Хвост: либо другая кость, либо смещение от начала этой.
        let tail_is_bone = b.flags.contains(BoneFlags::TAIL_IS_BONE);
        let kinds = [t!("смещение").to_owned(), t!("кость").to_owned()];
        if let Some(pick) = combo_row(ui, t!("Хвост"), t!("вид хвоста"), usize::from(tail_is_bone), &kinds) {
            doc.edit("Вид хвоста кости", s, |p| p.bones[i].flags.set(BoneFlags::TAIL_IS_BONE, pick == 1));
        }
        if tail_is_bone {
            if let Some(v) = reference_row(ui, t!("Кость хвоста"), t!("хвост"), b.tail_bone, &names) {
                doc.edit("Хвост кости", s, |p| p.bones[i].tail_bone = v);
            }
        } else if let Some(v) = vector_row(ui, t!("Смещение хвоста"), b.tail_offset, 0.01, 1.0) {
            doc.edit_merged("Хвост кости", s, k(5), |p| p.bones[i].tail_offset = v);
        }
    });

    section(ui, t!("Наследование"));
    ui.horizontal_wrapped(|ui| {
        bone_flag(ui, doc, i, b.flags, BoneFlags::INHERIT_ROTATION, t!("Наследует вращение"));
        bone_flag(ui, doc, i, b.flags, BoneFlags::INHERIT_TRANSLATION, t!("Наследует перемещение"));
    });
    if b.has_inherit() {
        grid(ui, "наследование", |ui| {
            if let Some(v) = reference_row(ui, t!("Источник"), t!("источник"), b.inherit_parent, &names) {
                doc.edit("Источник наследования", s, |p| p.bones[i].inherit_parent = v);
            }
            if let Some(v) = number_row(ui, t!("Коэффициент"), b.inherit_ratio, 0.01, -100.0..=100.0) {
                doc.edit_merged("Коэффициент наследования", s, k(6), |p| p.bones[i].inherit_ratio = v);
            }
        });
        bone_flag(ui, doc, i, b.flags, BoneFlags::INHERIT_LOCAL, t!("Брать локальную трансформацию"));
    }

    section(ui, t!("Оси"));
    let mut fixed = b.flags.contains(BoneFlags::FIXED_AXIS);
    if chip(ui, &mut fixed, t!("Фиксированная ось")) {
        doc.edit("Кость: фиксированная ось", s, |p| {
            let bone = &mut p.bones[i];
            bone.flags.set(BoneFlags::FIXED_AXIS, fixed);
            // Нулевая ось бессмысленна: при первом включении берётся ось X.
            if fixed && bone.fixed_axis == [0.0; 3] {
                bone.fixed_axis = [1.0, 0.0, 0.0];
            }
        });
    }
    if b.flags.contains(BoneFlags::FIXED_AXIS) {
        grid(ui, "ось", |ui| {
            if let Some(v) = vector_row(ui, t!("Ось"), b.fixed_axis, 0.01, 1.0) {
                doc.edit_merged("Фиксированная ось", s, k(7), |p| p.bones[i].fixed_axis = v);
            }
        });
    }
    bone_flag(ui, doc, i, b.flags, BoneFlags::LOCAL_AXES, t!("Локальные оси"));
    if b.flags.contains(BoneFlags::LOCAL_AXES) {
        grid(ui, "локальные оси", |ui| {
            if let Some(v) = vector_row(ui, t!("Ось X"), b.local_x, 0.01, 1.0) {
                doc.edit_merged("Локальная ось X", s, k(8), |p| p.bones[i].local_x = v);
            }
            if let Some(v) = vector_row(ui, t!("Ось Z"), b.local_z, 0.01, 1.0) {
                doc.edit_merged("Локальная ось Z", s, k(9), |p| p.bones[i].local_z = v);
            }
        });
    }
    bone_flag(ui, doc, i, b.flags, BoneFlags::EXTERNAL_PARENT, t!("Внешний родитель"));
    if b.flags.contains(BoneFlags::EXTERNAL_PARENT) {
        grid(ui, "внешний родитель", |ui| {
            if let Some(v) = integer_row(ui, t!("Ключ"), b.external_key, 0..=i32::MAX) {
                doc.edit_merged("Ключ внешнего родителя", s, k(10), |p| p.bones[i].external_key = v);
            }
        });
    }

    section(ui, "IK");
    let mut is_ik = b.flags.contains(BoneFlags::IK);
    if chip(ui, &mut is_ik, t!("Кость управляет IK")) {
        doc.edit("Кость: IK", s, |p| {
            let bone = &mut p.bones[i];
            bone.flags.set(BoneFlags::IK, is_ik);
            // У впервые включённого IK нулевые повторы и шаг, с которыми он
            // не работает; ставятся значения, обычные для моделей MMD.
            if is_ik && bone.ik.loop_count == 0 && bone.ik.limit_angle == 0.0 && bone.ik.links.is_empty() {
                bone.ik.loop_count = 40;
                bone.ik.limit_angle = 2.0;
            }
        });
    }
    if b.flags.contains(BoneFlags::IK) {
        grid(ui, "ik", |ui| {
            if let Some(v) = reference_row(ui, t!("Цель"), t!("цель ik"), b.ik.target, &names) {
                doc.edit("Цель IK", s, |p| p.bones[i].ik.target = v);
            }
            if let Some(v) = integer_row(ui, t!("Повторов"), b.ik.loop_count, 0..=10_000) {
                doc.edit_merged("Число повторов IK", s, k(11), |p| p.bones[i].ik.loop_count = v);
            }
            if let Some(v) = number_row(ui, t!("Шаг, °"), b.ik.limit_angle * DEGREES, 0.1, 0.0..=360.0) {
                doc.edit_merged("Предельный шаг IK", s, k(12), |p| p.bones[i].ik.limit_angle = v / DEGREES);
            }
        });
        for (n, link) in b.ik.links.iter().enumerate() {
            ui.add_space(4.0);
            // У каждого звена свои идентификаторы полей.
            ui.push_id(("звено", n), |ui| {
                ui.horizontal(|ui| {
                    ui.label(t!("Звено {}", n));
                    if ui.small_button(t!("Убрать звено")).clicked() {
                        doc.edit("Удалить звено IK", s, |p| {
                            p.bones[i].ik.links.remove(n);
                        });
                    }
                });
                let field = 100 + n as u64 * 10;
                grid(ui, "звено", |ui| {
                    if let Some(v) = reference_row(ui, t!("Кость"), t!("кость звена"), link.bone, &names) {
                        doc.edit("Кость звена IK", s, |p| p.bones[i].ik.links[n].bone = v);
                    }
                    ui.label(t!("Пределы углов"));
                    let mut limited = link.limit.is_some();
                    if ui.checkbox(&mut limited, t!("ограничить")).changed() {
                        let limit = limited.then_some(IkLimit { lower: [0.0; 3], upper: [0.0; 3] });
                        doc.edit("Пределы углов звена IK", s, |p| p.bones[i].ik.links[n].limit = limit);
                    }
                    ui.end_row();
                    if let Some(limit) = link.limit {
                        if let Some(v) = vector_row(ui, t!("От, °"), limit.lower, 0.5, DEGREES) {
                            doc.edit_merged("Нижний предел звена IK", s, k(field + 1), |p| {
                                p.bones[i].ik.links[n].limit = Some(IkLimit { lower: v, ..limit });
                            });
                        }
                        if let Some(v) = vector_row(ui, t!("До, °"), limit.upper, 0.5, DEGREES) {
                            doc.edit_merged("Верхний предел звена IK", s, k(field + 2), |p| {
                                p.bones[i].ik.links[n].limit = Some(IkLimit { upper: v, ..limit });
                            });
                        }
                    }
                });
            });
        }
        ui.add_space(4.0);
        if ui.button(t!("Добавить звено")).clicked() {
            // Новое звено по умолчанию продолжает цепочку вверх по родителям.
            let last = b.ik.links.last().map_or(b.ik.target, |l| l.bone);
            let next = usize::try_from(last).ok().and_then(|n| doc.pmx().bones.get(n)).map_or(-1, |x| x.parent);
            doc.edit("Добавить звено IK", s, |p| p.bones[i].ik.links.push(IkLink { bone: next, limit: None }));
        }
    }
}

// ───────────────────────────── морф ─────────────────────────────

const PANELS: [(MorphPanel, &str); 5] = [
    (MorphPanel::System, "системная"),
    (MorphPanel::Eyebrow, "брови"),
    (MorphPanel::Eye, "глаза"),
    (MorphPanel::Mouth, "рот"),
    (MorphPanel::Other, "прочее"),
];

/// Панели в том порядке, в каком их группы стоят в списке морфов.
pub fn panel_names() -> [&'static str; 5] {
    PANELS_SHOWN.map(|i| crate::i18n::tr(PANELS[i].1))
}

const PANELS_SHOWN: [usize; 5] = [1, 2, 3, 4, 0];

/// Место панели в [`panel_names`]. Неизвестная считается прочей, как и в свойствах морфа.
pub fn panel_group(panel: MorphPanel) -> usize {
    let known = PANELS.iter().position(|(p, _)| *p == panel).unwrap_or(4);
    PANELS_SHOWN.iter().position(|i| *i == known).unwrap_or(0)
}

pub fn morph(ui: &mut egui::Ui, doc: &mut Document, i: usize) {
    let Some(m) = doc.pmx().morphs.get(i) else { return };
    let (name, name_en, panel) = (m.name.clone(), m.name_en.clone(), m.panel);
    let k = |field| key(MORPH, i, field);

    grid(ui, "морф", |ui| {
        if let Some(v) = text_row(ui, t!("Имя"), &name) {
            doc.edit_merged("Имя морфа", Sections::MORPHS, k(1), |p| p.morphs[i].name = v);
        }
        if let Some(v) = text_row(ui, t!("Имя (англ.)"), &name_en) {
            doc.edit_merged("Английское имя морфа", Sections::MORPHS, k(2), |p| p.morphs[i].name_en = v);
        }
        let titles: Vec<String> = PANELS.iter().map(|(_, title)| crate::i18n::tr(title).to_owned()).collect();
        let current = PANELS.iter().position(|(p, _)| *p == panel).unwrap_or(4);
        let label = ui.label(t!("Панель")).on_hover_text(t!(
            "Где морф стоит в MMD: у бровей, глаз, рта и прочего там свои панели ползунков. Записано в файле модели, на сам морф не влияет."
        ));
        let pick = combo(ui, &label, t!("панель"), current, &titles);
        ui.end_row();
        if let Some(pick) = pick {
            doc.edit("Панель морфа", Sections::MORPHS, |p| p.morphs[i].panel = PANELS[pick].0);
        }
    });
}

// ───────────────────────────── твёрдое тело ─────────────────────────────

const BODY_MODES: [(BodyMode, &str); 3] = [
    (BodyMode::Static, "следует за костью"),
    (BodyMode::Dynamic, "физика"),
    (BodyMode::DynamicWithBone, "физика с выравниванием по кости"),
];

const BODY_SHAPES: [(BodyShape, &str); 3] = [(BodyShape::Sphere, "шар"), (BodyShape::Box, "коробка"), (BodyShape::Capsule, "капсула")];

pub fn body(ui: &mut egui::Ui, doc: &mut Document, i: usize) {
    let Some(b) = doc.pmx().rigid_bodies.get(i).cloned() else { return };
    let bones: Vec<String> = bone_names(doc.pmx()).into_iter().map(str::to_owned).collect();
    let bones: Vec<&str> = bones.iter().map(String::as_str).collect();
    let k = |field| key(BODY, i, field);
    let s = Sections::BODIES;

    grid(ui, "тело", |ui| {
        if let Some(v) = text_row(ui, t!("Имя"), &b.name) {
            doc.edit_merged("Имя тела", s, k(1), |p| p.rigid_bodies[i].name = v);
        }
        if let Some(v) = text_row(ui, t!("Имя (англ.)"), &b.name_en) {
            doc.edit_merged("Английское имя тела", s, k(2), |p| p.rigid_bodies[i].name_en = v);
        }
        if let Some(v) = reference_row(ui, t!("Кость"), t!("кость тела"), b.bone, &bones) {
            doc.edit("Кость тела", s, |p| p.rigid_bodies[i].bone = v);
        }
        let modes: Vec<String> = BODY_MODES.iter().map(|(_, title)| crate::i18n::tr(title).to_owned()).collect();
        let current = BODY_MODES.iter().position(|(m, _)| *m == b.mode).unwrap_or(0);
        if let Some(pick) = combo_row(ui, t!("Режим"), t!("режим тела"), current, &modes) {
            doc.edit("Режим тела", s, |p| p.rigid_bodies[i].mode = BODY_MODES[pick].0);
        }

        let shapes: Vec<String> = BODY_SHAPES.iter().map(|(_, title)| crate::i18n::tr(title).to_owned()).collect();
        let current = BODY_SHAPES.iter().position(|(m, _)| *m == b.shape).unwrap_or(0);
        if let Some(pick) = combo_row(ui, t!("Форма"), t!("форма тела"), current, &shapes) {
            doc.edit("Форма тела", s, |p| p.rigid_bodies[i].shape = BODY_SHAPES[pick].0);
        }
        // У каждой формы свои размеры; лишние числа из файла при этом сохраняются.
        match b.shape {
            BodyShape::Box => {
                if let Some(v) = vector_row(ui, t!("Полуразмеры"), b.size, 0.01, 1.0) {
                    doc.edit_merged("Размер тела", s, k(3), |p| p.rigid_bodies[i].size = v);
                }
            }
            BodyShape::Capsule => {
                if let Some(v) = number_row(ui, t!("Радиус"), b.size[0], 0.01, 0.0..=10_000.0) {
                    doc.edit_merged("Радиус тела", s, k(4), |p| p.rigid_bodies[i].size[0] = v);
                }
                if let Some(v) = number_row(ui, t!("Высота"), b.size[1], 0.01, 0.0..=10_000.0) {
                    doc.edit_merged("Высота тела", s, k(5), |p| p.rigid_bodies[i].size[1] = v);
                }
            }
            BodyShape::Sphere | BodyShape::Unknown(_) => {
                if let Some(v) = number_row(ui, t!("Радиус"), b.size[0], 0.01, 0.0..=10_000.0) {
                    doc.edit_merged("Радиус тела", s, k(4), |p| p.rigid_bodies[i].size[0] = v);
                }
            }
        }
        if let Some(v) = vector_row(ui, t!("Позиция"), b.position, 0.01, 1.0) {
            doc.edit_merged("Позиция тела", s, k(6), |p| p.rigid_bodies[i].position = v);
        }
        if let Some(v) = vector_row(ui, t!("Поворот, °"), b.rotation, 0.5, DEGREES) {
            doc.edit_merged("Поворот тела", s, k(7), |p| p.rigid_bodies[i].rotation = v);
        }
    });

    section(ui, t!("Физические свойства"));
    grid(ui, "физика тела", |ui| {
        if let Some(v) = number_row(ui, t!("Масса"), b.mass, 0.01, 0.0..=1.0e6) {
            doc.edit_merged("Масса тела", s, k(8), |p| p.rigid_bodies[i].mass = v);
        }
        if let Some(v) = number_row(ui, t!("Затухание движения"), b.linear_damping, 0.005, 0.0..=1.0) {
            doc.edit_merged("Затухание движения", s, k(9), |p| p.rigid_bodies[i].linear_damping = v);
        }
        if let Some(v) = number_row(ui, t!("Затухание вращения"), b.angular_damping, 0.005, 0.0..=1.0) {
            doc.edit_merged("Затухание вращения", s, k(10), |p| p.rigid_bodies[i].angular_damping = v);
        }
        if let Some(v) = number_row(ui, t!("Упругость"), b.restitution, 0.005, 0.0..=10.0) {
            doc.edit_merged("Упругость тела", s, k(11), |p| p.rigid_bodies[i].restitution = v);
        }
        if let Some(v) = number_row(ui, t!("Трение"), b.friction, 0.005, 0.0..=100.0) {
            doc.edit_merged("Трение тела", s, k(12), |p| p.rigid_bodies[i].friction = v);
        }
    });

    section(ui, t!("Столкновения"));
    grid(ui, "группа тела", |ui| {
        // В файле группы нумеруются с нуля, в MMD и PMX Editor — с единицы.
        if let Some(v) = integer_row(ui, t!("Группа"), b.group as i32 + 1, 1..=16) {
            doc.edit_merged("Группа тела", s, k(13), |p| p.rigid_bodies[i].group = (v - 1) as u8);
        }
    });
    ui.label(t!("Сталкивается с группами:"));
    ui.horizontal_wrapped(|ui| {
        for group in 0..16u16 {
            let mut collides = b.collision_mask & (1 << group) != 0;
            if ui.checkbox(&mut collides, (group + 1).to_string()).changed() {
                doc.edit("Группы столкновения тела", s, |p| {
                    let mask = &mut p.rigid_bodies[i].collision_mask;
                    *mask = if collides { *mask | 1 << group } else { *mask & !(1 << group) };
                });
            }
        }
    });
}

// ───────────────────────────── мягкое тело ─────────────────────────────

const AERO: [&str; 5] =
    ["по вершинам к ветру", "по вершинам, две стороны", "по вершинам, одна сторона", "по граням, две стороны", "по граням, одна сторона"];

/// Свойства мягкого тела. `vertices` и `rigid` — выбранные вершины и твёрдые
/// тела: их закрепляют и привязывают кнопками.
pub fn soft_body(ui: &mut egui::Ui, doc: &mut Document, i: usize, vertices: &[usize], rigid: &[usize]) -> Option<String> {
    let b = doc.pmx().soft_bodies.get(i).cloned()?;
    let materials: Vec<String> = doc.pmx().materials.iter().map(|m| m.name.clone()).collect();
    let materials: Vec<&str> = materials.iter().map(String::as_str).collect();
    let s = Sections::SOFT_BODIES;
    let k = |field| key(SOFT, i, field);
    let mut notice = None;
    if doc.pmx().header.version < 2.1 {
        ui.weak(t!("Мягкие тела есть только в PMX 2.1. MMD их не показывает: они нужны другим программам."));
        if ui.button(t!("Поднять версию модели до 2.1")).clicked() {
            doc.edit("Версия формата", Sections::HEADER, |p| p.header.version = 2.1);
        }
    }
    grid(ui, "мягкое тело", |ui| {
        if let Some(v) = text_row(ui, t!("Имя"), &b.name) {
            doc.edit_merged("Имя мягкого тела", s, k(1), |p| p.soft_bodies[i].name = v);
        }
        if let Some(v) = text_row(ui, t!("Имя (англ.)"), &b.name_en) {
            doc.edit_merged("Английское имя мягкого тела", s, k(2), |p| p.soft_bodies[i].name_en = v);
        }
        if let Some(v) = reference_row(ui, t!("Материал"), t!("материал мягкого тела"), b.material, &materials) {
            doc.edit("Материал мягкого тела", s, |p| p.soft_bodies[i].material = v);
        }
        let shapes = [t!("сетка").to_owned(), t!("верёвка").to_owned()];
        if let Some(pick) = combo_row(ui, t!("Вид"), t!("вид мягкого тела"), usize::from(b.shape == SoftBodyShape::Rope), &shapes)
        {
            doc.edit("Вид мягкого тела", s, |p| p.soft_bodies[i].shape = SoftBodyShape::from_byte(pick as u8));
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(t!("Заготовка:"));
        for (preset, title) in softbody::PRESETS {
            if ui
                .small_button(crate::i18n::tr(title))
                .on_hover_text(t!("Подставить подходящие параметры; крепления и имя останутся"))
                .clicked()
            {
                doc.edit("Заготовка мягкого тела", s, |p| softbody::apply_preset(&mut p.soft_bodies[i], preset));
            }
        }
    });
    section(ui, t!("Крепления"));
    ui.label(t!("Закреплено вершин: {}, привязано к телам: {}", b.pins.len(), b.anchors.len()));
    ui.weak(t!("Выберите вершины на вкладке вершин, а твёрдое тело — в списке тел."));
    ui.horizontal_wrapped(|ui| {
        let any = !vertices.is_empty();
        if ui.add_enabled(any, egui::Button::new(t!("Закрепить выбранные вершины"))).clicked() {
            let n = doc.edit("Закрепить вершины", s, |p| softbody::pin(p, i, vertices, true));
            notice = Some(t!("Закреплено вершин: {}", n));
        }
        if ui.add_enabled(any, egui::Button::new(t!("Отпустить выбранные вершины"))).clicked() {
            let n = doc.edit("Отпустить вершины", s, |p| softbody::pin(p, i, vertices, false));
            notice = Some(t!("Отпущено вершин: {}", n));
        }
        if ui.add_enabled(any && !rigid.is_empty(), egui::Button::new(t!("Привязать к выбранному телу"))).clicked()
        {
            let n = doc.edit("Привязать вершины к телу", s, |p| softbody::anchor(p, i, rigid[0], vertices, true));
            notice = Some(t!("Привязано вершин: {}", n));
        }
        if ui.add_enabled(!b.anchors.is_empty(), egui::Button::new(t!("Убрать привязки"))).clicked() {
            doc.edit("Убрать привязки", s, |p| p.soft_bodies[i].anchors.clear());
        }
    });
    section(ui, t!("Свойства"));
    grid(ui, "свойства мягкого тела", |ui| {
        macro_rules! number {
            ($field:ident, $label:literal, $id:literal) => {
                if let Some(v) = number_row(ui, t!($label), b.$field, 0.01, f32::MIN..=f32::MAX) {
                    doc.edit_merged("Параметр мягкого тела", s, k($id), |p| p.soft_bodies[i].$field = v);
                }
            };
        }
        macro_rules! whole {
            ($field:ident, $label:literal, $id:literal) => {
                if let Some(v) = integer_row(ui, t!($label), b.$field, 0..=10_000) {
                    doc.edit_merged("Параметр мягкого тела", s, k($id), |p| p.soft_bodies[i].$field = v);
                }
            };
        }
        number!(total_mass, "Общая масса", 10);
        number!(margin, "Зазор столкновений", 11);
        let aero: Vec<String> = AERO.iter().map(|a| crate::i18n::tr(a).to_owned()).collect();
        if let Some(pick) = combo_row(ui, t!("Ветер"), t!("ветер мягкого тела"), b.aero_model.clamp(0, 4) as usize, &aero)
        {
            doc.edit("Ветер мягкого тела", s, |p| p.soft_bodies[i].aero_model = pick as i32);
        }
        whole!(bending_link_distance, "Шаг связей на изгиб", 12);
        whole!(cluster_count, "Число кластеров", 13);
        number!(vcf, "Поправка скоростей (VCF)", 20);
        number!(dp, "Затухание (DP)", 21);
        number!(dg, "Сопротивление (DG)", 22);
        number!(lf, "Подъёмная сила (LF)", 23);
        number!(pr, "Давление (PR)", 24);
        number!(vc, "Сохранение объёма (VC)", 25);
        number!(df, "Трение (DF)", 26);
        number!(mt, "Возврат формы (MT)", 27);
        number!(chr, "Жёсткость с телами (CHR)", 28);
        number!(khr, "Жёсткость с ведомыми (KHR)", 29);
        number!(shr, "Жёсткость с мягкими (SHR)", 30);
        number!(ahr, "Жёсткость привязок (AHR)", 31);
        number!(srhr_cl, "Кластеры: с телами (SRHR)", 32);
        number!(skhr_cl, "Кластеры: с ведомыми (SKHR)", 33);
        number!(sshr_cl, "Кластеры: с мягкими (SSHR)", 34);
        number!(sr_splt_cl, "Кластеры: доля тел (SR)", 35);
        number!(sk_splt_cl, "Кластеры: доля ведомых (SK)", 36);
        number!(ss_splt_cl, "Кластеры: доля мягких (SS)", 37);
        whole!(v_it, "Повторы: скорость (V)", 40);
        whole!(p_it, "Повторы: положение (P)", 41);
        whole!(d_it, "Повторы: снос (D)", 42);
        whole!(c_it, "Повторы: кластеры (C)", 43);
        number!(lst, "Жёсткость на растяжение (LST)", 50);
        number!(ast, "Жёсткость на угол (AST)", 51);
        number!(vst, "Жёсткость объёма (VST)", 52);
    });
    for (flag, title) in [
        (SoftBodyFlags::B_LINK, t!("Связи на изгиб")),
        (SoftBodyFlags::CLUSTER, t!("Кластеры")),
        (SoftBodyFlags::LINK_CROSS, t!("Перемешивать связи")),
    ] {
        let mut on = b.flags.contains(flag);
        if ui.checkbox(&mut on, title).changed() {
            doc.edit("Мягкое тело: признаки", s, |p| p.soft_bodies[i].flags.set(flag, on));
        }
    }
    notice
}

// ───────────────────────────── соединение ─────────────────────────────

const JOINT_KINDS: [(JointKind, &str); 6] = [
    (JointKind::Spring6Dof, "6 степеней с пружиной"),
    (JointKind::SixDof, "6 степеней (PMX 2.1)"),
    (JointKind::PointToPoint, "точка (PMX 2.1)"),
    (JointKind::ConeTwist, "конус (PMX 2.1)"),
    (JointKind::Slider, "ползунок (PMX 2.1)"),
    (JointKind::Hinge, "шарнир (PMX 2.1)"),
];

pub fn joint(ui: &mut egui::Ui, doc: &mut Document, i: usize) {
    let Some(j) = doc.pmx().joints.get(i).cloned() else { return };
    let bodies: Vec<String> = body_names(doc.pmx()).into_iter().map(str::to_owned).collect();
    let bodies: Vec<&str> = bodies.iter().map(String::as_str).collect();
    let k = |field| key(JOINT, i, field);
    let s = Sections::JOINTS;

    grid(ui, "соединение", |ui| {
        if let Some(v) = text_row(ui, t!("Имя"), &j.name) {
            doc.edit_merged("Имя соединения", s, k(1), |p| p.joints[i].name = v);
        }
        if let Some(v) = text_row(ui, t!("Имя (англ.)"), &j.name_en) {
            doc.edit_merged("Английское имя соединения", s, k(2), |p| p.joints[i].name_en = v);
        }
        let kinds: Vec<String> = JOINT_KINDS.iter().map(|(_, title)| crate::i18n::tr(title).to_owned()).collect();
        let current = JOINT_KINDS.iter().position(|(kind, _)| *kind == j.kind).unwrap_or(0);
        if let Some(pick) = combo_row(ui, t!("Вид"), t!("вид соединения"), current, &kinds) {
            doc.edit("Вид соединения", s, |p| p.joints[i].kind = JOINT_KINDS[pick].0);
        }
        if let Some(v) = reference_row(ui, t!("Тело A"), t!("тело a"), j.body_a, &bodies) {
            doc.edit("Тело A соединения", s, |p| p.joints[i].body_a = v);
        }
        if let Some(v) = reference_row(ui, t!("Тело B"), t!("тело b"), j.body_b, &bodies) {
            doc.edit("Тело B соединения", s, |p| p.joints[i].body_b = v);
        }
        if let Some(v) = vector_row(ui, t!("Позиция"), j.position, 0.01, 1.0) {
            doc.edit_merged("Позиция соединения", s, k(3), |p| p.joints[i].position = v);
        }
        if let Some(v) = vector_row(ui, t!("Поворот, °"), j.rotation, 0.5, DEGREES) {
            doc.edit_merged("Поворот соединения", s, k(4), |p| p.joints[i].rotation = v);
        }
    });

    section(ui, t!("Пределы"));
    grid(ui, "пределы соединения", |ui| {
        if let Some(v) = vector_row(ui, t!("Сдвиг от"), j.linear_lower, 0.01, 1.0) {
            doc.edit_merged("Нижний предел сдвига", s, k(5), |p| p.joints[i].linear_lower = v);
        }
        if let Some(v) = vector_row(ui, t!("Сдвиг до"), j.linear_upper, 0.01, 1.0) {
            doc.edit_merged("Верхний предел сдвига", s, k(6), |p| p.joints[i].linear_upper = v);
        }
        if let Some(v) = vector_row(ui, t!("Поворот от, °"), j.angular_lower, 0.5, DEGREES) {
            doc.edit_merged("Нижний предел поворота", s, k(7), |p| p.joints[i].angular_lower = v);
        }
        if let Some(v) = vector_row(ui, t!("Поворот до, °"), j.angular_upper, 0.5, DEGREES) {
            doc.edit_merged("Верхний предел поворота", s, k(8), |p| p.joints[i].angular_upper = v);
        }
    });

    section(ui, t!("Пружины"));
    grid(ui, "пружины соединения", |ui| {
        if let Some(v) = vector_row(ui, t!("Сдвиг"), j.linear_spring, 0.1, 1.0) {
            doc.edit_merged("Пружина сдвига", s, k(9), |p| p.joints[i].linear_spring = v);
        }
        if let Some(v) = vector_row(ui, t!("Поворот"), j.angular_spring, 0.1, 1.0) {
            doc.edit_merged("Пружина поворота", s, k(10), |p| p.joints[i].angular_spring = v);
        }
    });
}

// ───────────────────────────── текстура ─────────────────────────────

pub fn texture(ui: &mut egui::Ui, doc: &mut Document, i: usize) {
    let Some(path) = doc.pmx().textures.get(i).cloned() else { return };
    let used = pmx_doc::ops::texture_usage(doc.pmx())[i];
    grid(ui, "текстура", |ui| {
        if let Some(v) = text_row(ui, t!("Путь"), &path) {
            doc.edit_merged("Путь к текстуре", Sections::TEXTURES, key(TEXTURE, i, 1), |p| p.textures[i] = v);
        }
        read_only_row(ui, t!("Используется"), if used == 0 { t!("нигде").to_owned() } else { t!("материалами: {}", used) });
    });
    ui.add_space(6.0);
    ui.weak(t!("Путь задаётся относительно папки модели."));
}

// ───────────────────────────── рамка отображения ─────────────────────────────

pub fn frame(ui: &mut egui::Ui, doc: &mut Document, i: usize) {
    let Some(f) = doc.pmx().display_frames.get(i).cloned() else { return };
    let bones: Vec<String> = bone_names(doc.pmx()).into_iter().map(str::to_owned).collect();
    let bones: Vec<&str> = bones.iter().map(String::as_str).collect();
    let morphs: Vec<String> = doc.pmx().morphs.iter().map(|m| m.name.clone()).collect();
    let morphs: Vec<&str> = morphs.iter().map(String::as_str).collect();
    let k = |field| key(FRAME, i, field);
    let s = Sections::FRAMES;

    grid(ui, "рамка", |ui| {
        if let Some(v) = text_row(ui, t!("Имя"), &f.name) {
            doc.edit_merged("Имя рамки", s, k(1), |p| p.display_frames[i].name = v);
        }
        if let Some(v) = text_row(ui, t!("Имя (англ.)"), &f.name_en) {
            doc.edit_merged("Английское имя рамки", s, k(2), |p| p.display_frames[i].name_en = v);
        }
        ui.label(t!("Вид"));
        let mut special = f.special;
        if ui.checkbox(&mut special, t!("Системная")).changed() {
            doc.edit("Рамка: системная", s, |p| p.display_frames[i].special = special);
        }
        ui.end_row();
    });

    section(ui, &t!("Состав ({})", f.items.len()));
    let name = |item: &FrameItem| {
        let (kind, index, names) = match *item {
            FrameItem::Bone(index) => (t!("кость"), index, &bones),
            FrameItem::Morph(index) => (t!("морф"), index, &morphs),
        };
        let name = usize::try_from(index).ok().and_then(|n| names.get(n)).copied().unwrap_or(t!("(не существует)"));
        format!("{kind} {index}: {name}")
    };
    // Рисуются только видимые строки: в испорченных моделях записей бывают тысячи.
    let row_height = ui.spacing().interact_size.y;
    let last = f.items.len().saturating_sub(1);
    egui::ScrollArea::vertical().id_salt("состав рамки").max_height(320.0).auto_shrink([false, true]).show_rows(
        ui,
        row_height,
        f.items.len(),
        |ui, range| {
            for n in range {
                ui.push_id(n, |ui| {
                    ui.horizontal(|ui| {
                        if ui.add_enabled(n > 0, egui::Button::new("↑").small()).clicked() {
                            doc.edit("Порядок в рамке", s, |p| p.display_frames[i].items.swap(n, n - 1));
                        }
                        if ui.add_enabled(n < last, egui::Button::new("↓").small()).clicked() {
                            doc.edit("Порядок в рамке", s, |p| p.display_frames[i].items.swap(n, n + 1));
                        }
                        if ui.small_button("✕").on_hover_text(t!("Убрать из рамки")).clicked() {
                            doc.edit("Убрать из рамки", s, |p| {
                                p.display_frames[i].items.remove(n);
                            });
                        }
                        ui.label(name(&f.items[n]));
                    });
                });
            }
        },
    );

    section(ui, t!("Добавить в рамку"));
    grid(ui, "добавить в рамку", |ui| {
        if let Some(v) = reference_row(ui, t!("Кость"), t!("кость в рамку"), -1, &bones) {
            doc.edit("Добавить кость в рамку", s, |p| p.display_frames[i].items.push(FrameItem::Bone(v)));
        }
        if let Some(v) = reference_row(ui, t!("Морф"), t!("морф в рамку"), -1, &morphs) {
            doc.edit("Добавить морф в рамку", s, |p| p.display_frames[i].items.push(FrameItem::Morph(v)));
        }
    });
}
