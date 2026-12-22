//! Вкладка «Грани»: выбор треугольников и операции над ними.
//!
//! Отдельного выбора граней нет: грань считается выбранной, когда выбраны все
//! три её вершины. Так выбор не расходится между вкладками вершин и граней.

use eframe::egui;
use pmx_doc::Sections;
use pmx_doc::ops::{self, mesh};

use crate::app::OpenModel;
use crate::props::section;
use crate::vertices::SelectMode;

/// Нарисовать вкладку. Возвращает сообщение для строки состояния, если было действие.
pub fn panel(ui: &mut egui::Ui, model: &mut OpenModel) -> Option<String> {
    let mut notice = None;
    let pmx = model.doc.pmx();
    let all = mesh::triangles(pmx);
    let selected = mesh::selected_triangles(pmx, &model.vertex_selection);
    let has_selection = !selected.is_empty();
    // По материалам: имя, сколько граней всего и сколько из них выбрано.
    let mut per_material: Vec<(String, usize, usize)> = pmx.materials.iter().map(|m| (m.name.clone(), 0, 0)).collect();
    let mut chosen = selected.iter().copied().peekable();
    for (number, triangle) in all.iter().enumerate() {
        let is_chosen = chosen.next_if_eq(&number).is_some();
        if let Some(row) = triangle.material.and_then(|m| per_material.get_mut(m)) {
            row.1 += 1;
            row.2 += usize::from(is_chosen);
        }
    }

    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.label(t!("Выбрано граней: {} из {}", selected.len(), all.len()));
        ui.weak(t!("Грань выбрана, когда выбраны все три её вершины. В 3D-виде: щелчок берёт грань, рамка — вершины; Shift добавляет, Ctrl убирает."));
        ui.horizontal_wrapped(|ui| {
            if ui.small_button(t!("Выбрать все")).clicked() {
                let vertices = mesh::triangle_vertices(model.doc.pmx(), &(0..all.len()).collect::<Vec<_>>());
                model.select_vertices(vertices, SelectMode::Replace);
            }
            if ui.add_enabled(model.vertex_selection.contains(&true), egui::Button::new(t!("Снять выбор")).small()).clicked() {
                model.select_vertices([], SelectMode::Replace);
            }
        });

        section(ui, t!("Выбранные грани"));
        ui.horizontal_wrapped(|ui| {
            let flip = egui::Button::new(t!("Развернуть грани"));
            if ui.add_enabled(has_selection, flip).on_hover_text(t!("Лицевая сторона становится изнанкой. Нормали вершин не меняются.")).clicked() {
                let flipped = model.doc.edit("Развернуть грани", Sections::FACES, |p| mesh::flip_triangles(p, &selected));
                notice = Some(t!("Развёрнуто граней: {}", flipped));
            }
            if ui.add_enabled(has_selection, egui::Button::new(t!("Удалить грани"))).on_hover_text(t!("Вершины остаются на месте")).clicked() {
                let removed = model.doc.edit("Удалить грани", mesh::SECTIONS, |p| mesh::remove_triangles(p, &selected));
                notice = Some(t!("Удалено граней: {}", removed));
            }
            let split = egui::Button::new(t!("В новый материал"));
            if ui.add_enabled(has_selection, split).on_hover_text(t!("Выбранные грани переходят в копию своего материала")).clicked() {
                let created = model.doc.edit("Грани в новый материал", mesh::SECTIONS, |p| mesh::split_material(p, &selected));
                notice = Some(if created.is_empty() {
                    t!("Материал не разделён: выбраны все его грани").to_owned()
                } else {
                    t!("Создано материалов: {}", created.len())
                });
            }
        });

        section(ui, t!("Чистка модели"));
        ui.horizontal_wrapped(|ui| {
            if ui.button(t!("Удалить вырожденные грани")).on_hover_text(t!("Грани нулевой площади, с повторной или несуществующей вершиной")).clicked() {
                let removed = model.doc.edit("Удалить вырожденные грани", mesh::SECTIONS, |p| {
                    let broken = mesh::degenerate_triangles(p);
                    mesh::remove_triangles(p, &broken)
                });
                notice = Some(t!("Удалено вырожденных граней: {}", removed));
            }
            if ui.button(t!("Удалить повторные грани")).on_hover_text(t!("Грани того же материала на тех же трёх вершинах; остаётся первая")).clicked() {
                let removed = model.doc.edit("Удалить повторные грани", mesh::SECTIONS, |p| {
                    let repeats = mesh::duplicate_triangles(p);
                    mesh::remove_triangles(p, &repeats)
                });
                notice = Some(t!("Удалено повторных граней: {}", removed));
            }
            if ui.button(t!("Выбрать вершины без граней")).clicked() {
                let loose = mesh::loose_vertices(model.doc.pmx());
                notice = Some(t!("Вершин без граней: {}", loose.len()));
                model.select_vertices(loose, SelectMode::Replace);
            }
            if ui.button(t!("Удалить вершины без граней")).clicked() {
                let (_, removal) = model.doc.edit("Удалить вершины без граней", ops::VERTEX_REMOVAL_SECTIONS, |p| {
                    let loose = mesh::loose_vertices(p);
                    ops::remove_vertices(p, &loose)
                });
                notice = Some(t!("Удалено вершин без граней: {}", removal.vertices));
            }
        });

        section(ui, t!("По материалам"));
        let mut pick = None;
        for (index, (name, total, taken)) in per_material.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.weak(format!("{index:>3}"));
                let title = if name.is_empty() { t!("(без имени)") } else { name.as_str() };
                if ui.selectable_label(*taken > 0 && taken == total, title).on_hover_text(t!("Выбрать грани этого материала")).clicked() {
                    pick = Some(index);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak(if *taken > 0 { t!("{} из {}", taken, total) } else { total.to_string() });
                });
            });
        }
        if let Some(material) = pick {
            let numbers: Vec<usize> = all.iter().enumerate().filter(|(_, t)| t.material == Some(material)).map(|(n, _)| n).collect();
            let vertices = mesh::triangle_vertices(model.doc.pmx(), &numbers);
            model.select_vertices(vertices, SelectMode::Replace);
        }
    });
    notice
}
