//! Левая панель: вкладки со списками объектов модели.

use eframe::egui::{self, Color32, RichText, vec2};
use mmd_format::pmx::{Encoding, Pmx, Severity, Skinning};

use crate::app::{ERROR_COLOR, OpenModel, WARNING_COLOR};
use crate::icons::{self, Icon};
use crate::props;
use crate::selection::Picked;
use pmx_doc::assist;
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
        let mut button = |ui: &mut egui::Ui, enabled: bool, icon: Icon, name: &str, hint: &str, result: ListAction| {
            if icons::named_button(ui, enabled, false, icon, name, &format!("{name}\n{hint}")).clicked() {
                action = Some(result);
            }
        };
        if list.can_add() {
            button(ui, true, Icon::Add, t!("Добавить"), t!("Новый объект после выбранного"), ListAction::Add);
        }
        if list.can_duplicate() {
            button(ui, any, Icon::Copy, t!("Копия"), t!("Копия каждого выбранного объекта сразу после него"), ListAction::Duplicate);
        }
        button(ui, any, Icon::Delete, t!("Удалить"), t!("Удалить выбранные объекты; ссылки на них будут убраны"), ListAction::Remove);
        button(ui, can_up, Icon::Up, t!("Выше"), t!("Передвинуть выбранное вверх по списку"), ListAction::Up);
        button(ui, can_down, Icon::Down, t!("Ниже"), t!("Передвинуть выбранное вниз по списку"), ListAction::Down);
    });
    ui.add_space(2.0);
    action
}

/// Строка поиска с кнопкой «Все». Возвращает `true`, если кнопку нажали:
/// выбрать надо все строки, оставленные поиском.
fn filter_box(ui: &mut egui::Ui, filter: &mut String, picked: &Picked, tree: Option<&mut bool>) -> bool {
    let mut all = false;
    ui.horizontal(|ui| {
        let hint = t!(
            "Выбрать все строки, оставленные поиском (Ctrl+A).\nCtrl+щелчок добавляет строку к выбранным, Shift+щелчок — все строки до неё."
        );
        all = ui.small_button(t!("Все")).on_hover_text(hint).clicked();
        if picked.len() > 1 {
            ui.weak(t!("выбрано {}", picked.len()));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(tree) = tree {
                let hint = t!("Потомки стоят под своими родителями с отступом. Порядок в самой модели не меняется.");
                if icons::named_button(ui, true, *tree, Icon::Tree, t!("Деревом"), hint).clicked() {
                    *tree ^= true;
                }
            }
            ui.add(egui::TextEdit::singleline(filter).hint_text(t!("Имя или номер")).desired_width(f32::INFINITY));
        });
    });
    ui.add_space(2.0);
    all
}

fn matches(needle: &str, index: usize, texts: &[&str]) -> bool {
    needle.is_empty() || index.to_string() == needle || texts.iter().any(|t| t.to_lowercase().contains(needle))
}

fn display_name(name: &str) -> &str {
    if name.is_empty() { t!("(без имени)") } else { name }
}

pub fn info_tab(ui: &mut egui::Ui, model: &mut OpenModel) {
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        props::info(ui, &mut model.doc);
        ui.add_space(10.0);
        ui.separator();

        summary(ui, model);
    });
}

/// Сколько чего в модели. Числа по правому краю, нули приглушены.
pub fn summary(ui: &mut egui::Ui, model: &OpenModel) {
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
    let encoding = if p.header.encoding == Encoding::Utf8 { "UTF-8" } else { "UTF-16" };
    ui.label(RichText::new(model.display_name()).strong());
    ui.weak(format!("PMX {:.1} · {encoding}", p.header.version));
    let groups: [(&str, Vec<(&str, usize)>); 3] = [
        (
            t!("Геометрия"),
            vec![
                (t!("Вершины"), p.vertices.len()),
                ("BDEF1", skinning[0]),
                ("BDEF2", skinning[1]),
                ("BDEF4", skinning[2]),
                ("SDEF", skinning[3]),
                ("QDEF", skinning[4]),
                (t!("Треугольники"), p.triangle_count()),
                (t!("Материалы"), p.materials.len()),
                (t!("Текстуры"), p.textures.len()),
                (t!("Доп. UV"), usize::from(p.header.additional_uv_count)),
            ],
        ),
        (t!("Скелет"), vec![(t!("Кости"), p.bones.len()), (t!("Морфы"), p.morphs.len()), (t!("Рамки"), p.display_frames.len())]),
        (
            t!("Физика"),
            vec![(t!("Твёрдые тела"), p.rigid_bodies.len()), (t!("Соединения"), p.joints.len()), (t!("Мягкие тела"), p.soft_bodies.len())],
        ),
    ];
    for (title, rows) in groups {
        ui.add_space(8.0);
        ui.label(crate::theme::caption(title));
        for (name, value) in rows {
            stat(ui, name, value);
        }
    }
}

/// Строка «ключ — число».
fn stat(ui: &mut egui::Ui, name: &str, value: usize) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), egui::Sense::hover());
    let v = ui.visuals();
    let weak = v.weak_text_color();
    let (left, right) = if value == 0 { (weak.gamma_multiply(0.6), weak.gamma_multiply(0.6)) } else { (weak, v.text_color()) };
    // Виды привязки — подробности строки «Вершины».
    let inset = if name.ends_with("EF") || name.starts_with("BDEF") { 12.0 } else { 0.0 };
    let painter = ui.painter();
    painter.text(rect.left_center() + vec2(inset, 0.0), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(12.5), left);
    painter.text(rect.right_center(), egui::Align2::RIGHT_CENTER, grouped(value), egui::FontId::monospace(12.0), right);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{name}: {value}")));
}

pub fn materials_tab(ui: &mut egui::Ui, model: &mut OpenModel, filter: &mut String, select_all: bool) {
    let select_all = filter_box(ui, filter, &model.selection.material, None) || select_all;
    ui.horizontal(|ui| {
        if ui.small_button(t!("Показать все")).clicked() {
            model.hidden.fill(false);
        }
        if ui.small_button(t!("Скрыть все")).clicked() {
            model.hidden.fill(true);
        }
        let hidden = model.hidden.iter().filter(|h| **h).count();
        if hidden > 0 {
            ui.weak(t!("скрыто {}", hidden));
        }
    });
    ui.add_space(2.0);

    let pmx = model.doc.pmx();
    let needle = filter.to_lowercase();
    let shown: Vec<usize> = (0..pmx.materials.len())
        .filter(|&i| matches(&needle, i, &[pmx.materials[i].name.as_str(), pmx.materials[i].name_en.as_str()]))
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
                let toggle = ui.checkbox(&mut visible, "").on_hover_text(t!("Показывать в 3D-виде"));
                // У флажка нет подписи на экране, но программам чтения с экрана она нужна.
                toggle.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::CheckBox, true, visible, t!("Показывать «{}»", display_name(&m.name)))
                });
                if toggle.changed() {
                    model.hidden[i] = !visible;
                }
                let picked = &mut model.selection.material;
                let faces = grouped((m.index_count / 3).max(0) as usize);
                let row = Row::of(picked, i, &m.name, &faces);
                if row.show(ui).on_hover_text(material_hint(pmx, i)).clicked() {
                    row_click(picked, i, &shown, modifiers);
                }
            });
        }
    });
}

fn material_hint(pmx: &Pmx, index: usize) -> String {
    let m = &pmx.materials[index];
    let texture = |i: i32| usize::try_from(i).ok().and_then(|i| pmx.textures.get(i)).map_or("—", |s| s.as_str());
    t!("Англ. имя: {}\nТекстура: {}\nСфера: {}", display_name(&m.name_en), texture(m.texture), texture(m.sphere))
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

/// Строка списка во всю ширину: номер, имя, пояснение справа.
pub struct Row<'a> {
    pub index: Option<usize>,
    pub name: &'a str,
    pub detail: &'a str,
    pub depth: usize,
    pub on: bool,
    /// Главная из нескольких выбранных: её свойства показаны.
    pub main: bool,
    /// Название для программ чтения с экрана, если имени мало.
    pub label: Option<String>,
}

impl<'a> Row<'a> {
    fn of(picked: &Picked, index: usize, name: &'a str, detail: &'a str) -> Self {
        let main = picked.len() > 1 && picked.primary() == Some(index);
        Self { index: Some(index), name, detail, depth: 0, on: picked.contains(index), main, label: None }
    }

    pub fn show(&self, ui: &mut egui::Ui) -> egui::Response {
        let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        let name = display_name(self.name);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, self.on, self.label.as_deref().unwrap_or(name)));
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let v = ui.visuals();
        let (text, weak) = if self.on {
            (v.selection.stroke.color, v.selection.stroke.color.gamma_multiply(0.75))
        } else {
            (v.text_color(), v.weak_text_color())
        };
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        if self.on {
            painter.rect_filled(rect, 5.0, v.selection.bg_fill);
            painter.rect_filled(
                egui::Rect::from_min_size(rect.min, vec2(if self.main { 5.0 } else { 2.0 }, rect.height())),
                1.0,
                crate::theme::accent(ui),
            );
        } else if response.hovered() {
            painter.rect_filled(rect, 5.0, v.faint_bg_color);
        }
        let line = |text: &str, font: egui::FontId, color: Color32, width: f32| {
            let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
            painter.layout_job(job)
        };
        let middle = |galley: &egui::Galley| rect.center().y - galley.size().y * 0.5;
        let mut left = rect.left() + 8.0;
        if let Some(index) = self.index {
            let galley = line(&index.to_string(), egui::FontId::monospace(11.0), weak, 60.0);
            let column = galley.size().x.max(26.0);
            painter.galley(egui::pos2(left + column - galley.size().x, middle(&galley)), galley, weak);
            left += column + 8.0;
        }
        left += (self.depth.min(12) * 9) as f32;
        let room = (rect.right() - 8.0 - left).max(0.0);
        // Имя важнее пояснения: пояснению достаётся то, что имя оставило, но не меньше трети.
        let font = egui::TextStyle::Body.resolve(ui.style());
        let wish = line(name, font.clone(), text, f32::INFINITY).size().x;
        let share = (room - wish - 10.0).max(room * 0.33);
        let detail = line(self.detail, egui::FontId::proportional(11.5), weak, share);
        let galley = line(name, font, text, room - detail.size().x - if self.detail.is_empty() { 0.0 } else { 10.0 });
        painter.galley(egui::pos2(left, middle(&galley)), galley, text);
        painter.galley(egui::pos2(rect.right() - 8.0 - detail.size().x, middle(&detail)), detail, weak);
        response
    }
}

/// Число с пробелами между тысячами: «150 110».
pub fn grouped(number: usize) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push('\u{a0}');
        }
        text.push(digit);
    }
    text
}

/// Порядок костей деревом: номер кости и её глубина. Кости, замкнутые друг на
/// друга, встают в конце без отступа: потерять их из списка нельзя.
pub fn tree(parents: &[i32]) -> Vec<(usize, usize)> {
    let parent = |i: usize| usize::try_from(parents[i]).ok().filter(|p| *p < parents.len() && *p != i);
    let mut children = vec![Vec::new(); parents.len()];
    let mut stack = Vec::new();
    for i in (0..parents.len()).rev() {
        match parent(i) {
            Some(p) => children[p].push(i),
            None => stack.push((i, 0)),
        }
    }
    let mut seen = vec![false; parents.len()];
    let mut order = Vec::with_capacity(parents.len());
    while let Some((i, depth)) = stack.pop() {
        seen[i] = true;
        order.push((i, depth));
        // Потомки собраны с конца, поэтому первым со стопки снимется младший номер.
        stack.extend(children[i].iter().map(|c| (*c, depth + 1)));
    }
    order.extend((0..parents.len()).filter(|i| !seen[*i]).map(|i| (i, 0)));
    order
}

/// Список «номер, имя, пояснение» с поиском и выбором. Рисуются только
/// видимые строки, поэтому тысячи элементов не тормозят окно.
/// `reveal` — прокрутить список так, чтобы главное из выбранного было видно;
/// `select_all` — выбрать все строки, оставленные поиском.
pub fn name_list(
    ui: &mut egui::Ui,
    filter: &mut String,
    items: &[(&str, String)],
    picked: &mut Picked,
    reveal: bool,
    select_all: bool,
    order: Option<(&[i32], &mut bool)>,
) {
    let (parents, toggle) = order.map_or((None, None), |(parents, on)| (Some(parents), Some(on)));
    let as_tree = toggle.as_ref().is_some_and(|on| **on);
    let select_all = filter_box(ui, filter, picked, toggle) || select_all;
    let needle = filter.to_lowercase();
    // Среди найденного родителей может не быть: дерево показывается только целиком.
    let mut rows = match parents {
        Some(parents) if as_tree && needle.is_empty() => tree(parents),
        _ => (0..items.len()).map(|i| (i, 0)).collect(),
    };
    rows.retain(|&(i, _)| matches(&needle, i, &[items[i].0, items[i].1.as_str()]));
    let shown: Vec<usize> = rows.iter().map(|r| r.0).collect();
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
        for &(i, depth) in &rows[range] {
            let (name, detail) = &items[i];
            let row = Row { depth, ..Row::of(picked, i, name, detail) };
            if row.show(ui).clicked() {
                row_click(picked, i, &shown, modifiers);
            }
        }
    });
}

/// О чём попросили на вкладке проверки.
pub enum CheckWish {
    Fix(&'static str),
    FixAll,
    Show(mmd_format::pmx::Section, usize),
}

/// Помощник по проверкам: каждое замечание с пояснением, чем оно грозит,
/// переходом к объекту и исправлением.
pub fn check_tab(ui: &mut egui::Ui, model: &OpenModel) -> Option<CheckWish> {
    let mut wish = None;
    let count = |s: Severity| model.issues.iter().filter(|i| i.severity == s).count();
    ui.label(t!("Ошибок {} · предупреждений {} · заметок {}", count(Severity::Error), count(Severity::Warning), count(Severity::Info)));
    let fixable = model.issues.iter().any(|i| i.severity != Severity::Info && assist::advice(i.code).fix.is_some());
    if ui
        .add_enabled(fixable, egui::Button::new(t!("Исправить всё")))
        .on_hover_text(t!("Исправить все ошибки и предупреждения разом; заметки не трогаются. Это один шаг отмены"))
        .clicked()
    {
        wish = Some(CheckWish::FixAll);
    }
    ui.add_space(4.0);
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        for note in model.notes() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(WARNING_COLOR, "⚠");
                ui.label(crate::i18n::dynamic(note));
            });
        }
        // Одинаковые замечания собраны под одним пояснением: исправляются они тоже разом.
        let mut shown: Vec<&str> = Vec::new();
        for first in &model.issues {
            if shown.contains(&first.code) {
                continue;
            }
            shown.push(first.code);
            let (mark, color) = match first.severity {
                Severity::Error => ("⛔", ERROR_COLOR),
                Severity::Warning => ("⚠", WARNING_COLOR),
                Severity::Info => ("ℹ", Color32::from_gray(150)),
            };
            let same: Vec<_> = model.issues.iter().filter(|i| i.code == first.code).collect();
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                for issue in same.iter().take(6) {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(color, mark);
                        let place = match issue.index {
                            Some(i) => t!("{} №{}", crate::i18n::dynamic(&issue.section.to_string()), i),
                            None => crate::i18n::dynamic(&issue.section.to_string()),
                        };
                        match issue.index {
                            Some(i) => {
                                if ui.link(RichText::new(place).strong()).on_hover_text(t!("Показать")).clicked() {
                                    wish = Some(CheckWish::Show(issue.section, i));
                                }
                            }
                            None => drop(ui.label(RichText::new(place).strong())),
                        }
                        ui.label(crate::i18n::dynamic(&issue.message));
                    });
                }
                if same.len() > 6 {
                    ui.weak(t!("и ещё {}", same.len() - 6));
                }
                let advice = assist::advice(first.code);
                if !advice.why.is_empty() {
                    ui.weak(crate::i18n::tr(advice.why));
                }
                if let Some(fix) = advice.fix
                    && ui.small_button(crate::i18n::tr(fix)).clicked()
                {
                    wish = Some(CheckWish::Fix(first.code));
                }
            });
        }
        if model.issues.is_empty() && model.notes().next().is_none() {
            ui.weak(t!("Замечаний нет."));
        }
    });
    wish
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bones_stand_under_their_parents_and_loops_are_not_lost() {
        assert_eq!(tree(&[-1, 0, 1, 0, -1, 4]), [(0, 0), (1, 1), (2, 2), (3, 1), (4, 0), (5, 1)]);
        // Родитель стоит позже потомка, а две кости держатся друг за друга.
        assert_eq!(tree(&[2, 3, -1, 1, 99, 5]), [(2, 0), (0, 1), (4, 0), (5, 0), (1, 0), (3, 0)]);
    }

    #[test]
    fn thousands_are_separated() {
        assert_eq!([0, 999, 1000, 150_110].map(grouped), ["0", "999", "1\u{a0}000", "150\u{a0}110"]);
    }
}
