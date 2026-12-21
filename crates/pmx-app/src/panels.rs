//! Левая панель: вкладки со списками объектов модели.

use eframe::egui::{self, Color32, RichText};
use mmd_format::pmx::{Pmx, Severity, Skinning};

use crate::app::{ERROR_COLOR, OpenModel, WARNING_COLOR};
use crate::props;
use crate::selection::Picked;
use pmx_doc::ops::List;

/// Действие над выбранными объектами списка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListAction {
    Add,
    Duplicate,
    Remove,
    Up,
    Down,
}

/// Кнопки над списком. Недоступные действия видны, но не нажимаются.
pub fn toolbar(ui: &mut egui::Ui, list: List, picked: &Picked, len: usize) -> Option<ListAction> {
    let mut action = None;
    let chosen = picked.all();
    let any = !chosen.is_empty();
    // Сдвигать есть куда, пока выбранные не прижаты к краю списка сплошным блоком.
    let can_up = chosen.iter().enumerate().any(|(n, &i)| i != n);
    let can_down = chosen.iter().rev().enumerate().any(|(n, &i)| i + n + 1 != len);
    ui.horizontal(|ui| {
        let mut button = |ui: &mut egui::Ui, enabled: bool, text: &str, hint: &str, result: ListAction| {
            if ui.add_enabled(enabled, egui::Button::new(text).small()).on_hover_text(hint).clicked() {
                action = Some(result);
            }
        };
        if list.can_add() {
            button(ui, true, "Добавить", "Новый объект после выбранного", ListAction::Add);
        }
        if list.can_duplicate() {
            button(ui, any, "Копия", "Копия каждого выбранного объекта сразу после него", ListAction::Duplicate);
        }
        button(ui, any, "Удалить", "Удалить выбранные объекты; ссылки на них будут убраны", ListAction::Remove);
        button(ui, can_up, "Выше", "Передвинуть выбранное вверх по списку", ListAction::Up);
        button(ui, can_down, "Ниже", "Передвинуть выбранное вниз по списку", ListAction::Down);
    });
    ui.add_space(2.0);
    action
}

/// Строка поиска с кнопкой «Все». Возвращает `true`, если кнопку нажали:
/// выбрать надо все строки, оставленные поиском.
fn filter_box(ui: &mut egui::Ui, filter: &mut String, picked: &Picked) -> bool {
    let mut all = false;
    ui.horizontal(|ui| {
        let hint = "Выбрать все строки, оставленные поиском (Ctrl+A).\nCtrl+щелчок добавляет строку к выбранным, Shift+щелчок — все строки до неё.";
        all = ui.small_button("Все").on_hover_text(hint).clicked();
        if picked.len() > 1 {
            ui.weak(format!("выбрано {}", picked.len()));
        }
        ui.add(egui::TextEdit::singleline(filter).hint_text("Поиск по имени").desired_width(f32::INFINITY));
    });
    ui.add_space(2.0);
    all
}

fn matches(needle: &str, texts: &[&str]) -> bool {
    needle.is_empty() || texts.iter().any(|t| t.to_lowercase().contains(needle))
}

fn display_name(name: &str) -> &str {
    if name.is_empty() { "(без имени)" } else { name }
}

pub fn info_tab(ui: &mut egui::Ui, model: &mut OpenModel) {
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        props::info(ui, &mut model.doc);
        ui.add_space(10.0);
        ui.separator();

        let p = model.doc.pmx();
        let mut skinning = [0usize; 5];
        for v in &p.vertices {
            skinning[match v.skinning {
                Skinning::Bdef1 { .. } => 0,
                Skinning::Bdef2 { .. } => 1,
                Skinning::Bdef4 { .. } => 2,
                Skinning::Sdef { .. } => 3,
                Skinning::Qdef { .. } => 4,
            }] += 1;
        }
        let rows: Vec<(&str, String)> = vec![
            ("Файл", model.display_name()),
            ("Формат", format!("PMX {:.1}, {:?}", p.header.version, p.header.encoding)),
            ("Вершины", p.vertices.len().to_string()),
            ("  BDEF1 / 2 / 4", format!("{} / {} / {}", skinning[0], skinning[1], skinning[2])),
            ("  SDEF / QDEF", format!("{} / {}", skinning[3], skinning[4])),
            ("Доп. UV", p.header.additional_uv_count.to_string()),
            ("Треугольники", p.triangle_count().to_string()),
            ("Текстуры", p.textures.len().to_string()),
            ("Материалы", p.materials.len().to_string()),
            ("Кости", p.bones.len().to_string()),
            ("Морфы", p.morphs.len().to_string()),
            ("Рамки", p.display_frames.len().to_string()),
            ("Твёрдые тела", p.rigid_bodies.len().to_string()),
            ("Соединения", p.joints.len().to_string()),
            ("Мягкие тела", p.soft_bodies.len().to_string()),
        ];
        egui::Grid::new("сведения").num_columns(2).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
            for (name, value) in rows {
                ui.weak(name);
                ui.label(value);
                ui.end_row();
            }
        });
    });
}

pub fn materials_tab(ui: &mut egui::Ui, model: &mut OpenModel, filter: &mut String, select_all: bool) {
    let select_all = filter_box(ui, filter, &model.selection.material) || select_all;
    ui.horizontal(|ui| {
        if ui.small_button("Показать все").clicked() {
            model.hidden.fill(false);
        }
        if ui.small_button("Скрыть все").clicked() {
            model.hidden.fill(true);
        }
        let hidden = model.hidden.iter().filter(|h| **h).count();
        if hidden > 0 {
            ui.weak(format!("скрыто {hidden}"));
        }
    });
    ui.add_space(2.0);

    let pmx = model.doc.pmx();
    let needle = filter.to_lowercase();
    let shown: Vec<usize> = (0..pmx.materials.len())
        .filter(|&i| matches(&needle, &[pmx.materials[i].name.as_str(), pmx.materials[i].name_en.as_str()]))
        .collect();
    if select_all {
        let primary = model.selection.material.primary();
        model.selection.material.set_many(shown.iter().copied(), primary);
    }
    let modifiers = ui.input(|i| i.modifiers);
    let row_height = ui.spacing().interact_size.y;
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, row_height, shown.len(), |ui, range| {
        for &i in &shown[range] {
            let m = &pmx.materials[i];
            ui.horizontal(|ui| {
                let mut visible = !model.hidden[i];
                let toggle = ui.checkbox(&mut visible, "").on_hover_text("Показывать в 3D-виде");
                // У флажка нет подписи на экране, но программам чтения с экрана она нужна.
                toggle.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::CheckBox, true, visible, format!("Показывать «{}»", display_name(&m.name)))
                });
                if toggle.changed() {
                    model.hidden[i] = !visible;
                }
                ui.weak(format!("{i:>3}"));
                let picked = &mut model.selection.material;
                if ui.selectable_label(picked.contains(i), row_text(picked, i, &m.name)).on_hover_text(material_hint(pmx, i)).clicked() {
                    row_click(picked, i, &shown, modifiers);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak((m.index_count / 3).to_string());
                });
            });
        }
    });
}

fn material_hint(pmx: &Pmx, index: usize) -> String {
    let m = &pmx.materials[index];
    let texture = |i: i32| usize::try_from(i).ok().and_then(|i| pmx.textures.get(i)).map_or("—", |s| s.as_str());
    format!("Англ. имя: {}\nТекстура: {}\nСфера: {}", display_name(&m.name_en), texture(m.texture), texture(m.sphere))
}

/// Щелчок по строке списка: простой выбирает её одну, с Ctrl добавляет к
/// выбранным или убирает, с Shift берёт все строки от прежней до этой.
fn row_click(picked: &mut Picked, index: usize, shown: &[usize], modifiers: egui::Modifiers) {
    if modifiers.shift {
        picked.extend_to(index, shown);
    } else if modifiers.command {
        picked.toggle(index);
    } else {
        picked.click(index);
    }
}

/// Подпись строки. Среди нескольких выбранных главная выделена жирным:
/// её свойства показаны справа.
fn row_text(picked: &Picked, index: usize, name: &str) -> RichText {
    let text = RichText::new(display_name(name));
    if picked.len() > 1 && picked.primary() == Some(index) { text.strong() } else { text }
}

/// Список «номер, имя, пояснение» с поиском и выбором. Рисуются только
/// видимые строки, поэтому тысячи элементов не тормозят окно.
/// `reveal` — прокрутить список так, чтобы главное из выбранного было видно;
/// `select_all` — выбрать все строки, оставленные поиском.
pub fn name_list(ui: &mut egui::Ui, filter: &mut String, items: &[(&str, String)], picked: &mut Picked, reveal: bool, select_all: bool) {
    let select_all = filter_box(ui, filter, picked) || select_all;
    let needle = filter.to_lowercase();
    let shown: Vec<usize> = (0..items.len()).filter(|&i| matches(&needle, &[items[i].0, items[i].1.as_str()])).collect();
    if select_all {
        let primary = picked.primary();
        picked.set_many(shown.iter().copied(), primary);
    }
    let modifiers = ui.input(|i| i.modifiers);
    let row_height = ui.spacing().interact_size.y;
    let mut area = egui::ScrollArea::vertical().auto_shrink(false);
    if reveal && let Some(at) = picked.primary().and_then(|i| shown.iter().position(|&shown| shown == i)) {
        // Над выбранной строкой остаётся несколько соседних: так понятнее, где она в списке.
        let row = row_height + ui.spacing().item_spacing.y;
        area = area.vertical_scroll_offset((at as f32 - 3.0).max(0.0) * row);
    }
    area.show_rows(ui, row_height, shown.len(), |ui, range| {
        for &i in &shown[range] {
            let (name, detail) = &items[i];
            ui.horizontal(|ui| {
                ui.weak(format!("{i:>4}"));
                if ui.selectable_label(picked.contains(i), row_text(picked, i, name)).clicked() {
                    row_click(picked, i, &shown, modifiers);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak(detail.as_str());
                });
            });
        }
    });
}

pub fn check_tab(ui: &mut egui::Ui, model: &OpenModel) {
    let count = |s: Severity| model.issues.iter().filter(|i| i.severity == s).count();
    ui.label(format!(
        "Ошибок {} · предупреждений {} · заметок {}",
        count(Severity::Error),
        count(Severity::Warning),
        count(Severity::Info)
    ));
    ui.add_space(4.0);
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        for note in model.notes() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(WARNING_COLOR, "⚠");
                ui.label(note);
            });
        }
        for issue in &model.issues {
            let (mark, color) = match issue.severity {
                Severity::Error => ("⛔", ERROR_COLOR),
                Severity::Warning => ("⚠", WARNING_COLOR),
                Severity::Info => ("ℹ", Color32::from_gray(150)),
            };
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(color, mark);
                let place = match issue.index {
                    Some(i) => format!("{} №{i}", issue.section),
                    None => issue.section.to_string(),
                };
                ui.label(RichText::new(place).strong());
                ui.label(&issue.message);
            });
        }
        if model.issues.is_empty() && model.notes().next().is_none() {
            ui.weak("Замечаний нет.");
        }
    });
}
