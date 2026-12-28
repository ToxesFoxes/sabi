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
    /// В самое начало и в самый конец списка.
    Top,
    Bottom,
}

/// Кнопки над списком. Недоступные действия видны, но не нажимаются.
/// `groups` — группа каждого объекта, если список показан группами: двигают тогда внутри них.
pub fn toolbar(ui: &mut egui::Ui, list: List, picked: &Picked, len: usize, groups: &[usize]) -> Option<ListAction> {
    let mut action = None;
    let chosen = picked.all();
    let any = !chosen.is_empty();
    // Сдвигать есть куда, пока выбранные не прижаты к краю своей группы сплошным блоком.
    let group = |i: usize| groups.get(i).copied().unwrap_or(0);
    let can_move = |i: usize, free: &mut [bool; 8]| {
        let place = &mut free[group(i).min(7)];
        let chosen = picked.contains(i);
        *place |= !chosen;
        chosen && *place
    };
    let (mut above, mut below) = ([false; 8], [false; 8]);
    let can_up = any && (0..len).any(|i| can_move(i, &mut above));
    let can_down = any && (0..len).rev().any(|i| can_move(i, &mut below));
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
fn filter_box(ui: &mut egui::Ui, filter: &mut String, picked: &Picked, order: Option<&mut Order>) -> bool {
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
            if let Some(order) = order {
                let (on, name, hint) = match order {
                    Order::Tree { on, .. } => {
                        (on, t!("Деревом"), t!("Потомки стоят под своими родителями с отступом. Порядок в самой модели не меняется."))
                    }
                    Order::Groups { on, .. } => {
                        (on, t!("По панелям"), t!("Морфы собраны по панелям MMD. Порядок в самой модели не меняется."))
                    }
                };
                if icons::named_button(ui, true, **on, Icon::Tree, name, hint).clicked() {
                    **on ^= true;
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

pub fn materials_tab(ui: &mut egui::Ui, model: &mut OpenModel, filter: &mut String, select_all: bool, menu: &mut dyn FnMut(&mut egui::Ui)) {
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
                let response = row.show(ui).on_hover_text(material_hint(pmx, i));
                if response.clicked() {
                    row_click(picked, i, &shown, modifiers);
                }
                row_menu(&response, picked, i, menu);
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

/// Меню правой кнопки. Щелчок по невыбранной строке сначала выбирает её одну, как в старом редакторе.
pub fn row_menu(response: &egui::Response, picked: &mut Picked, index: usize, menu: &mut dyn FnMut(&mut egui::Ui)) {
    if response.secondary_clicked() && !picked.contains(index) {
        picked.click(index);
    }
    response.context_menu(menu);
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

/// Как расставить строки списка помимо порядка номеров.
pub enum Order<'a> {
    /// Под родителями: родитель каждого объекта.
    Tree { parents: &'a [i32], on: &'a mut bool },
    /// Под заголовками: группа каждого объекта и названия групп.
    Groups { of: &'a [usize], names: &'a [&'a str], on: &'a mut bool },
}

#[derive(Clone, Copy)]
enum Line {
    Head { group: usize, count: usize, open: bool },
    Item { index: usize, depth: usize },
}

/// Заголовок группы: стрелка, название и число объектов.
fn head(ui: &mut egui::Ui, name: &str, count: usize, open: bool) -> egui::Response {
    let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, format!("{name}: {count}")));
    let v = ui.visuals();
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect, 5.0, v.faint_bg_color);
    }
    let centre = rect.left_center() + vec2(14.0, 0.0);
    let arrow = if open { [(-4.0, -2.0), (4.0, -2.0), (0.0, 3.0)] } else { [(-2.0, -4.0), (3.0, 0.0), (-2.0, 4.0)] };
    let points = arrow.iter().map(|(x, y)| centre + vec2(*x, *y)).collect();
    painter.add(egui::Shape::convex_polygon(points, v.weak_text_color(), egui::Stroke::NONE));
    let font = egui::TextStyle::Body.resolve(ui.style());
    painter.text(rect.left_center() + vec2(26.0, 0.0), egui::Align2::LEFT_CENTER, name, font, v.strong_text_color());
    let number = egui::FontId::proportional(11.5);
    painter.text(rect.right_center() - vec2(8.0, 0.0), egui::Align2::RIGHT_CENTER, count, number, v.weak_text_color());
    response
}

/// Список «номер, имя, пояснение» с поиском и выбором. Рисуются только
/// видимые строки, поэтому тысячи элементов не тормозят окно.
/// `reveal` — прокрутить список так, чтобы главное из выбранного было видно;
/// `select_all` — выбрать все строки, оставленные поиском.
#[allow(clippy::too_many_arguments)]
pub fn name_list(
    ui: &mut egui::Ui,
    filter: &mut String,
    items: &[(&str, String)],
    picked: &mut Picked,
    reveal: bool,
    select_all: bool,
    mut order: Option<Order>,
    menu: &mut dyn FnMut(&mut egui::Ui),
) {
    let select_all = filter_box(ui, filter, picked, order.as_mut()) || select_all;
    let needle = filter.to_lowercase();
    let fits = |i: usize| matches(&needle, i, &[items[i].0, items[i].1.as_str()]);
    let main = picked.primary().filter(|_| reveal);
    // Свёрнутые группы помнятся, пока открыта программа: по биту на группу.
    let closed_id = ui.scope_id().with("свёрнутые группы");
    let mut closed: u32 = ui.data(|d| d.get_temp(closed_id)).unwrap_or(0);
    let item = |(index, depth)| Line::Item { index, depth };
    let mut rows: Vec<Line> = Vec::new();
    match &order {
        // Среди найденного родителей может не быть: дерево показывается только целиком.
        Some(Order::Tree { parents, on }) if **on && needle.is_empty() => rows.extend(tree(parents).into_iter().map(item)),
        Some(Order::Groups { of, names, on }) if **on => {
            for group in 0..names.len() {
                let inside: Vec<usize> = (0..items.len()).filter(|&i| of[i] == group && fits(i)).collect();
                if inside.is_empty() {
                    continue;
                }
                if main.is_some_and(|main| of.get(main) == Some(&group)) {
                    closed &= !(1 << group);
                }
                // Найденное видно всегда, даже если его группа свёрнута.
                let open = closed >> group & 1 == 0 || !needle.is_empty();
                rows.push(Line::Head { group, count: inside.len(), open });
                if open {
                    rows.extend(inside.into_iter().map(|i| item((i, 0))));
                }
            }
        }
        _ => rows.extend((0..items.len()).filter(|&i| fits(i)).map(|i| item((i, 0)))),
    }
    let place = |line: &Line| if let Line::Item { index, .. } = line { Some(*index) } else { None };
    let shown: Vec<usize> = rows.iter().filter_map(place).collect();
    if select_all {
        // «Все» — это и то, что лежит в свёрнутых группах.
        let primary = picked.primary();
        picked.set_many((0..items.len()).filter(|&i| fits(i)), primary);
    }
    let modifiers = ui.input(|i| i.modifiers);
    let row_height = ui.spacing().interact_size.y;
    let mut area = egui::ScrollArea::vertical().auto_shrink(false);
    if let Some(at) = main.and_then(|main| rows.iter().position(|line| place(line) == Some(main))) {
        // Над выбранной строкой остаётся несколько соседних: так понятнее, где она в списке.
        let row = row_height + ui.spacing().item_spacing.y;
        area = area.vertical_scroll_offset((at as f32 - 3.0).max(0.0) * row);
    }
    area.show_rows(ui, row_height, rows.len(), |ui, range| {
        for line in &rows[range] {
            match (*line, &order) {
                (Line::Item { index, depth }, _) => {
                    let (name, detail) = &items[index];
                    let row = Row { depth, ..Row::of(picked, index, name, detail) };
                    let response = row.show(ui);
                    if response.clicked() {
                        row_click(picked, index, &shown, modifiers);
                    }
                    row_menu(&response, picked, index, menu);
                }
                (Line::Head { group, count, open }, Some(Order::Groups { of, names, .. })) => {
                    let hint = t!("Щелчок сворачивает группу, Ctrl+щелчок выбирает её целиком");
                    if !head(ui, names[group], count, open).on_hover_text(hint).clicked() {
                        continue;
                    }
                    if modifiers.command {
                        picked.set_many((0..items.len()).filter(|&i| of[i] == group && fits(i)), None);
                    } else {
                        closed ^= 1 << group;
                    }
                }
                _ => {}
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(closed_id, closed));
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
