//! Панель морфа: ползунок предпросмотра и правка состава для каждого вида морфов.

use std::hash::{Hash, Hasher};

use eframe::egui;
use mmd_format::pmx::{MaterialOp, MorphOffsets, Pmx};
use pmx_doc::transform::{euler_matrix, matrix_euler};
use pmx_doc::{Document, Sections, morphs};
use pmx_render::glam::{Mat3, Quat};

use crate::app::OpenModel;
use crate::props::{self, combo_row, grid, number_row, read_only_row, reference_row, section, vector_row};
use crate::vertices::SelectMode;

/// Виды морфов по их кодам в файле PMX, в порядке, удобном для выбора.
const KINDS: [(u8, &str); 11] = [
    (1, "вершинный"),
    (3, "UV"),
    (4, "доп. UV 1"),
    (5, "доп. UV 2"),
    (6, "доп. UV 3"),
    (7, "доп. UV 4"),
    (2, "костный"),
    (8, "материальный"),
    (0, "групповой"),
    (9, "флип (PMX 2.1)"),
    (10, "импульсный (PMX 2.1)"),
];
const DEGREES: f32 = 180.0 / std::f32::consts::PI;
const RGBA: [&str; 4] = ["R ", "G ", "B ", "A "];

/// Ключ серии правок одного поля одной строки морфа.
fn row_key(morph: usize, row: usize, field: u64) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (t!("строка морфа"), morph, row, field).hash(&mut hasher);
    hasher.finish()
}

/// Изменить одну строку морфа, если она ещё на месте.
macro_rules! edit_row {
    ($doc:expr, $label:expr, $morph:expr, $row:expr, $field:expr, $kind:pat => $rows:ident, |$r:ident| $change:expr) => {
        $doc.edit_merged($label, Sections::MORPHS, row_key($morph, $row, $field), |p: &mut Pmx| {
            if let Some(m) = p.morphs.get_mut($morph)
                && let $kind = &mut m.offsets
                && let Some($r) = $rows.get_mut($row)
            {
                $change;
            }
        })
    };
}

/// Четыре числа в одной строке.
fn vector4_row(ui: &mut egui::Ui, label: &str, value: [f32; 4], prefixes: [&str; 4]) -> Option<[f32; 4]> {
    let label = ui.label(label);
    let mut result = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for (axis, prefix) in prefixes.into_iter().enumerate() {
            let mut shown = value[axis];
            if ui.add(egui::DragValue::new(&mut shown).speed(0.01).max_decimals(3).prefix(prefix)).labelled_by(label.id).changed() {
                let mut next = result.unwrap_or(value);
                next[axis] = shown;
                result = Some(next);
            }
        }
    });
    ui.end_row();
    result
}

fn add_button(ui: &mut egui::Ui, doc: &mut Document, i: usize) {
    ui.add_space(4.0);
    if ui.button(t!("Добавить строку")).clicked() {
        doc.edit("Добавить строку морфа", Sections::MORPHS, |p| morphs::add_row(p, i));
    }
}

fn remove_row(doc: &mut Document, i: usize, row: Option<usize>) {
    if let Some(row) = row {
        doc.edit("Убрать строку морфа", Sections::MORPHS, |p| morphs::remove_row(p, i, row));
    }
}

/// Панель выбранного морфа. Возвращает сообщение для строки состояния.
pub(crate) fn panel(ui: &mut egui::Ui, model: &mut OpenModel, i: usize) -> Option<String> {
    props::morph(ui, &mut model.doc, i);
    let mut notice = None;
    let morph = model.doc.pmx().morphs.get(i)?;
    let (kind, count) = (morph.offsets.kind_byte(), morph.offsets.len());
    let editing = model.morph_edit && matches!(morph.offsets, MorphOffsets::Vertex(_));

    section(ui, t!("Предпросмотр"));
    ui.horizontal(|ui| {
        let label = ui.label(t!("Сила"));
        let mut weight = model.morph_weights.get(i).copied().unwrap_or(0.0);
        // Пока морф правят в 3D, он показан в полную силу и ползунок ничего не решает.
        let slider = ui.add_enabled(!editing, egui::Slider::new(&mut weight, 0.0..=1.0).max_decimals(2)).labelled_by(label.id);
        if slider.changed()
            && let Some(stored) = model.morph_weights.get_mut(i)
        {
            *stored = weight;
        }
        let any = model.morph_weights.iter().any(|w| *w != 0.0);
        if ui.add_enabled(any, egui::Button::new(t!("Сбросить все"))).clicked() {
            model.morph_weights.fill(0.0);
        }
    });
    let shown = model.morph_weights.iter().filter(|w| **w != 0.0).count();
    if editing {
        ui.weak(t!("Идёт правка в 3D: показан только этот морф, в полную силу."));
    } else if shown > 1 {
        ui.weak(t!("Сейчас показано морфов: {}. В модель ползунок ничего не записывает.", shown));
    } else {
        ui.weak(t!("Только показ в 3D-виде: в модель ползунок ничего не записывает."));
    }

    section(ui, t!("Состав"));
    grid(ui, "состав", |ui| {
        let titles: Vec<String> = KINDS.iter().map(|(_, title)| crate::i18n::tr(title).to_owned()).collect();
        let current = KINDS.iter().position(|(code, _)| *code == kind).unwrap_or(0);
        if let Some(pick) = combo_row(ui, t!("Вид"), t!("вид морфа"), current, &titles) {
            let wanted = KINDS[pick].0;
            if !model.doc.edit("Вид морфа", Sections::MORPHS, |p| morphs::set_kind(p, i, wanted)) {
                notice = Some(t!("Вид не изменён: строки морфа пропали бы. Сначала очистите морф.").to_owned());
            }
        }
        read_only_row(ui, t!("Строк"), count.to_string());
    });
    if count > 0 && ui.button(t!("Очистить морф")).clicked() {
        let removed = model.doc.edit("Очистить морф", Sections::MORPHS, |p| morphs::clear(p, i));
        notice = Some(t!("Убрано строк: {}", removed));
    }
    ui.add_space(4.0);

    let message = match kind {
        1 => vertex_rows(ui, model, i),
        3..=7 => uv_rows(ui, model, i),
        2 => bone_rows(ui, &mut model.doc, i),
        8 => material_rows(ui, &mut model.doc, i),
        0 | 9 => group_rows(ui, &mut model.doc, i),
        _ => impulse_rows(ui, &mut model.doc, i),
    };
    notice.or(message)
}

/// Кнопки, общие для вершинного и UV-морфа: выбор и чистка по вершинам.
fn vertex_buttons(ui: &mut egui::Ui, model: &mut OpenModel, i: usize, can_add: bool) -> Option<String> {
    let mut notice = None;
    let selected = model.selected_vertices();
    ui.horizontal_wrapped(|ui| {
        if ui.button(t!("Выбрать вершины морфа")).clicked() {
            let found = morphs::vertices(model.doc.pmx(), i);
            notice = Some(t!("Вершин в морфе: {}", found.len()));
            model.select_vertices(found, SelectMode::Replace);
        }
        if can_add && ui.add_enabled(!selected.is_empty(), egui::Button::new(t!("Добавить выбранные вершины"))).clicked()
        {
            let added =
                model.doc.edit("Добавить вершины в морф", Sections::MORPHS, |p| morphs::add_vertices(p, i, &selected));
            notice = Some(t!("Добавлено строк: {}", added));
        }
        if ui.add_enabled(!selected.is_empty(), egui::Button::new(t!("Убрать выбранные из морфа"))).clicked() {
            let removed = model
                .doc
                .edit("Убрать вершины из морфа", Sections::MORPHS, |p| morphs::remove_vertices(p, i, &selected));
            notice = Some(t!("Убрано строк: {}", removed));
        }
        if ui.button(t!("Удалить нулевые строки")).clicked() {
            let removed =
                model.doc.edit("Удалить нулевые строки морфа", Sections::MORPHS, |p| morphs::remove_zero(p, i));
            notice = Some(t!("Убрано строк: {}", removed));
        }
    });
    notice
}

/// Таблица строк «вершина — смещение». Показываются только строки, попавшие в
/// видимую часть прокрутки: в морфе их бывают десятки тысяч.
fn offset_table(ui: &mut egui::Ui, doc: &mut Document, i: usize, prefixes: &[&str]) {
    let rows: Vec<(u32, [f32; 4])> = match doc.pmx().morphs.get(i).map(|m| &m.offsets) {
        Some(MorphOffsets::Vertex(rows)) => rows.iter().map(|r| (r.vertex, [r.offset[0], r.offset[1], r.offset[2], 0.0])).collect(),
        Some(MorphOffsets::Uv { offsets, .. }) => offsets.iter().map(|r| (r.vertex, r.offset)).collect(),
        _ => return,
    };
    let last_vertex = u32::try_from(doc.pmx().vertices.len().saturating_sub(1)).unwrap_or(u32::MAX);
    let mut remove = None;
    let row_height = ui.spacing().interact_size.y;
    let area = egui::ScrollArea::vertical().id_salt("строки морфа").max_height(260.0).auto_shrink([false, true]);
    area.show_rows(ui, row_height, rows.len(), |ui, range| {
        for n in range {
            let (vertex, offset) = rows[n];
            ui.push_id(n, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    let mut picked = vertex;
                    let field = egui::DragValue::new(&mut picked).speed(0.2).range(0..=last_vertex).prefix("№ ");
                    if ui.add(field).on_hover_text(t!("Номер вершины")).changed() {
                        doc.edit_merged("Вершина строки морфа", Sections::MORPHS, row_key(i, n, 0), |p: &mut Pmx| match p
                            .morphs
                            .get_mut(i)
                            .map(|m| &mut m.offsets)
                        {
                            Some(MorphOffsets::Vertex(rows)) => rows[n].vertex = picked,
                            Some(MorphOffsets::Uv { offsets, .. }) => offsets[n].vertex = picked,
                            _ => {}
                        });
                    }
                    for (axis, prefix) in prefixes.iter().enumerate() {
                        let mut value = offset[axis];
                        if ui.add(egui::DragValue::new(&mut value).speed(0.005).max_decimals(4).prefix(*prefix)).changed() {
                            doc.edit_merged(
                                "Смещение в морфе",
                                Sections::MORPHS,
                                row_key(i, n, 1 + axis as u64),
                                |p: &mut Pmx| match p.morphs.get_mut(i).map(|m| &mut m.offsets) {
                                    Some(MorphOffsets::Vertex(rows)) => rows[n].offset[axis] = value,
                                    Some(MorphOffsets::Uv { offsets, .. }) => offsets[n].offset[axis] = value,
                                    _ => {}
                                },
                            );
                        }
                    }
                    if ui.small_button("×").on_hover_text(t!("Убрать строку")).clicked() {
                        remove = Some(n);
                    }
                });
            });
        }
    });
    remove_row(doc, i, remove);
}

fn vertex_rows(ui: &mut egui::Ui, model: &mut OpenModel, i: usize) -> Option<String> {
    ui.checkbox(&mut model.morph_edit, t!("Править в 3D"));
    ui.weak(t!(
        "Выберите вершины рамкой в 3D-виде и двигайте их манипулятором: сдвиг записывается в морф, сами вершины остаются на месте."
    ));
    ui.add_space(4.0);
    let notice = vertex_buttons(ui, model, i, false);
    ui.add_space(4.0);
    offset_table(ui, &mut model.doc, i, &["X ", "Y ", "Z "]);
    notice
}

fn uv_rows(ui: &mut egui::Ui, model: &mut OpenModel, i: usize) -> Option<String> {
    let extra = matches!(model.doc.pmx().morphs.get(i).map(|m| &m.offsets), Some(MorphOffsets::Uv { channel: 1.., .. }));
    ui.weak(t!("Вершины для морфа выбираются на вкладке «Вершины»; здесь к ним задаётся сдвиг текстурных координат."));
    ui.add_space(4.0);
    let notice = vertex_buttons(ui, model, i, true);
    ui.add_space(4.0);
    // У основной развёртки две координаты, у дополнительных — четыре.
    let prefixes: &[&str] = if extra { &["X ", "Y ", "Z ", "W "] } else { &["U ", "V "] };
    offset_table(ui, &mut model.doc, i, prefixes);
    add_button(ui, &mut model.doc, i);
    notice
}

fn bone_rows(ui: &mut egui::Ui, doc: &mut Document, i: usize) -> Option<String> {
    let Some(MorphOffsets::Bone(rows)) = doc.pmx().morphs.get(i).map(|m| m.offsets.clone()) else { return None };
    let names: Vec<String> = doc.pmx().bones.iter().map(|b| b.name.clone()).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut remove = None;
    for (n, row) in rows.iter().enumerate() {
        ui.push_id(("кость", n), |ui| {
            grid(ui, "строка", |ui| {
                if let Some(v) = reference_row(ui, t!("Кость"), t!("кость морфа"), row.bone, &names) {
                    edit_row!(doc, t!("Кость морфа"), i, n, 0, MorphOffsets::Bone(rows) => rows, |r| r.bone = v);
                }
                if let Some(v) = vector_row(ui, t!("Смещение"), row.translation, 0.01, 1.0) {
                    edit_row!(doc, t!("Смещение кости в морфе"), i, n, 1, MorphOffsets::Bone(rows) => rows, |r| r.translation = v);
                }
                // В файле поворот хранится кватернионом; показывается углами, как у тел.
                let stored = Quat::from_array(row.rotation);
                let turn = if stored.length_squared() > 1e-12 && stored.is_finite() { stored.normalize() } else { Quat::IDENTITY };
                if let Some(v) = vector_row(ui, t!("Поворот, °"), matrix_euler(Mat3::from_quat(turn)), 0.5, DEGREES) {
                    let rotation = Quat::from_mat3(&euler_matrix(v)).to_array();
                    edit_row!(doc, t!("Поворот кости в морфе"), i, n, 2, MorphOffsets::Bone(rows) => rows, |r| r.rotation = rotation);
                }
            });
            if ui.small_button(t!("Убрать строку")).clicked() {
                remove = Some(n);
            }
            ui.separator();
        });
    }
    remove_row(doc, i, remove);
    add_button(ui, doc, i);
    None
}

fn group_rows(ui: &mut egui::Ui, doc: &mut Document, i: usize) -> Option<String> {
    let rows = match doc.pmx().morphs.get(i).map(|m| &m.offsets) {
        Some(MorphOffsets::Group(rows) | MorphOffsets::Flip(rows)) => rows.clone(),
        _ => return None,
    };
    let names: Vec<String> = doc.pmx().morphs.iter().map(|m| m.name.clone()).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut remove = None;
    for (n, row) in rows.iter().enumerate() {
        ui.push_id(("морф", n), |ui| {
            grid(ui, "строка", |ui| {
                if let Some(v) = reference_row(ui, t!("Морф"), t!("морф группы"), row.morph, &names) {
                    edit_row!(doc, t!("Морф в группе"), i, n, 0, MorphOffsets::Group(rows) | MorphOffsets::Flip(rows) => rows, |r| r.morph = v);
                }
                if let Some(v) = number_row(ui, t!("Доля"), row.ratio, 0.01, -100.0..=100.0) {
                    edit_row!(doc, t!("Доля морфа в группе"), i, n, 1, MorphOffsets::Group(rows) | MorphOffsets::Flip(rows) => rows, |r| r.ratio = v);
                }
            });
            if ui.small_button(t!("Убрать строку")).clicked() {
                remove = Some(n);
            }
            ui.separator();
        });
    }
    remove_row(doc, i, remove);
    add_button(ui, doc, i);
    // Группа из групп в MMD не работает: вложенная группа молча игнорируется.
    let pmx = doc.pmx();
    let nested = rows.iter().any(|r| {
        usize::try_from(r.morph).ok().and_then(|m| pmx.morphs.get(m)).is_some_and(|m| matches!(m.offsets, MorphOffsets::Group(_)))
    });
    if nested {
        ui.colored_label(crate::app::WARNING_COLOR, t!("В группе есть другой групповой морф: MMD такие вложения не применяет."));
    }
    None
}

fn material_rows(ui: &mut egui::Ui, doc: &mut Document, i: usize) -> Option<String> {
    let Some(MorphOffsets::Material(rows)) = doc.pmx().morphs.get(i).map(|m| m.offsets.clone()) else { return None };
    let names: Vec<String> = doc.pmx().materials.iter().map(|m| m.name.clone()).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let actions = [t!("умножение").to_owned(), t!("сложение").to_owned()];
    let mut remove = None;
    ui.weak(t!("Строка без материала действует на все материалы."));
    for (n, row) in rows.iter().enumerate() {
        ui.push_id(("материал", n), |ui| {
            grid(ui, "строка", |ui| {
                if let Some(v) = reference_row(ui, t!("Материал"), t!("материал морфа"), row.material, &names) {
                    edit_row!(doc, t!("Материал морфа"), i, n, 0, MorphOffsets::Material(rows) => rows, |r| r.material = v);
                }
                if let Some(pick) = combo_row(ui, t!("Действие"), t!("действие морфа"), usize::from(row.op == MaterialOp::Add), &actions)
                {
                    let op = if pick == 1 { MaterialOp::Add } else { MaterialOp::Multiply };
                    edit_row!(doc, t!("Действие материального морфа"), i, n, 1, MorphOffsets::Material(rows) => rows, |r| r.op = op);
                }
                if let Some(v) = vector4_row(ui, t!("Основной цвет"), row.diffuse, RGBA) {
                    edit_row!(doc, t!("Материальный морф"), i, n, 2, MorphOffsets::Material(rows) => rows, |r| r.diffuse = v);
                }
                if let Some(v) = vector_row(ui, t!("Блик"), row.specular, 0.01, 1.0) {
                    edit_row!(doc, t!("Материальный морф"), i, n, 3, MorphOffsets::Material(rows) => rows, |r| r.specular = v);
                }
                if let Some(v) = number_row(ui, t!("Сила блика"), row.specular_power, 0.1, -1000.0..=1000.0) {
                    edit_row!(doc, t!("Материальный морф"), i, n, 4, MorphOffsets::Material(rows) => rows, |r| r.specular_power = v);
                }
                if let Some(v) = vector_row(ui, t!("Фоновый цвет"), row.ambient, 0.01, 1.0) {
                    edit_row!(doc, t!("Материальный морф"), i, n, 5, MorphOffsets::Material(rows) => rows, |r| r.ambient = v);
                }
                if let Some(v) = vector4_row(ui, t!("Цвет контура"), row.edge_color, RGBA) {
                    edit_row!(doc, t!("Материальный морф"), i, n, 6, MorphOffsets::Material(rows) => rows, |r| r.edge_color = v);
                }
                if let Some(v) = number_row(ui, t!("Толщина контура"), row.edge_size, 0.01, -100.0..=100.0) {
                    edit_row!(doc, t!("Материальный морф"), i, n, 7, MorphOffsets::Material(rows) => rows, |r| r.edge_size = v);
                }
                if let Some(v) = vector4_row(ui, t!("Текстура"), row.texture, RGBA) {
                    edit_row!(doc, t!("Материальный морф"), i, n, 8, MorphOffsets::Material(rows) => rows, |r| r.texture = v);
                }
                if let Some(v) = vector4_row(ui, t!("Сфера"), row.sphere, RGBA) {
                    edit_row!(doc, t!("Материальный морф"), i, n, 9, MorphOffsets::Material(rows) => rows, |r| r.sphere = v);
                }
                if let Some(v) = vector4_row(ui, "Toon", row.toon, RGBA) {
                    edit_row!(doc, t!("Материальный морф"), i, n, 10, MorphOffsets::Material(rows) => rows, |r| r.toon = v);
                }
            });
            if ui.small_button(t!("Убрать строку")).clicked() {
                remove = Some(n);
            }
            ui.separator();
        });
    }
    remove_row(doc, i, remove);
    add_button(ui, doc, i);
    None
}

fn impulse_rows(ui: &mut egui::Ui, doc: &mut Document, i: usize) -> Option<String> {
    let Some(MorphOffsets::Impulse(rows)) = doc.pmx().morphs.get(i).map(|m| m.offsets.clone()) else { return None };
    let names: Vec<String> = doc.pmx().rigid_bodies.iter().map(|b| b.name.clone()).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut remove = None;
    for (n, row) in rows.iter().enumerate() {
        ui.push_id(("импульс", n), |ui| {
            grid(ui, "строка", |ui| {
                if let Some(v) = reference_row(ui, t!("Тело"), t!("тело морфа"), row.rigid_body, &names) {
                    edit_row!(doc, t!("Тело импульсного морфа"), i, n, 0, MorphOffsets::Impulse(rows) => rows, |r| r.rigid_body = v);
                }
                ui.label(t!("Оси"));
                let mut local = row.local;
                if ui.checkbox(&mut local, t!("В осях тела")).changed() {
                    edit_row!(doc, t!("Оси импульсного морфа"), i, n, 1, MorphOffsets::Impulse(rows) => rows, |r| r.local = local);
                }
                ui.end_row();
                if let Some(v) = vector_row(ui, t!("Скорость"), row.velocity, 0.01, 1.0) {
                    edit_row!(doc, t!("Скорость в импульсном морфе"), i, n, 2, MorphOffsets::Impulse(rows) => rows, |r| r.velocity = v);
                }
                if let Some(v) = vector_row(ui, t!("Момент"), row.torque, 0.01, 1.0) {
                    edit_row!(doc, t!("Момент в импульсном морфе"), i, n, 3, MorphOffsets::Impulse(rows) => rows, |r| r.torque = v);
                }
            });
            if ui.small_button(t!("Убрать строку")).clicked() {
                remove = Some(n);
            }
            ui.separator();
        });
    }
    remove_row(doc, i, remove);
    add_button(ui, doc, i);
    None
}
