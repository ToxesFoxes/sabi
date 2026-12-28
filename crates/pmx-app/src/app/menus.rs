//! Меню правой кнопки у списков: те же действия, что в PMX Editor.

use eframe::egui::Ui;
use pmx_doc::ops::material::{self, Copy, Part};

use super::classic::{BoneType, NewBone};
use super::form::Wish;
use super::*;
use crate::panels::ListAction;

/// Скопированный материал и то, какие его свойства переносить.
pub(crate) type MaterialClip = (pmx::Material, Vec<Part>);

/// Что можно сделать с видимостью материалов в окне маскировки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mask {
    ShowAll,
    HideAll,
    Invert,
    /// Оставить на виду только выбранные.
    Only,
    /// Удалить из модели то, что скрыто.
    RemoveHidden,
}

fn item(ui: &mut Ui, enabled: bool, title: &str) -> bool {
    let clicked = ui.add_enabled(enabled, eframe::egui::Button::new(title)).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// Строка меню старого вида.
pub(super) enum Item {
    Line,
    /// Название, клавиши списка и просьба.
    Do(&'static str, &'static str, Wish),
    Sub(&'static str, Vec<Item>),
}

/// Меню списка в порядке PMX Editor. Отсюда же берутся клавиши, которые действуют, пока щёлкнули в этот список.
pub(super) fn classic(list: List) -> Vec<Item> {
    use Item::{Do, Line, Sub};
    let act = |title, keys, action| Do(title, keys, Wish::List(list, action));
    let run = |title, keys, command| Do(title, keys, Wish::Command(command));
    let mut menu = Vec::new();
    let remove = || act(t!("Удалить"), "Delete", ListAction::Remove);
    let order = || [Line, act(t!("Выше"), "Ctrl+Up", ListAction::Up), act(t!("Ниже"), "Ctrl+Down", ListAction::Down)];
    let all = || [Line, run(t!("Выбрать всё"), "", "Выбрать всё")];
    let numbers = || [Line, Do(t!("Копировать номера"), "Ctrl+X", Wish::Numbers(list))];
    let add = |keys: [&'static str; 2]| {
        [Do(t!("Добавить"), keys[0], Wish::AddAt(list, false)), Do(t!("Добавить в конец"), keys[1], Wish::AddAt(list, true)), Line]
    };
    match list {
        List::Materials => {
            menu.extend([Do(t!("Объединить"), "Ctrl+J", Wish::MergeMaterials), Line, remove()]);
            menu.extend(order());
            menu.extend(all());
            menu.extend(numbers());
            let copy = |title, what| Do(title, "", Wish::DuplicateMaterials(what));
            menu.extend([
                Line,
                Sub(
                    t!("Дублировать"),
                    vec![
                        copy(t!("Только грани"), Copy::Faces),
                        copy(t!("Грани и вершины"), Copy::Vertices),
                        Line,
                        copy(t!("Всё, с морфами"), Copy::Everything),
                    ],
                ),
                Line,
                Do(t!("Копировать свойства"), "Ctrl+K", Wish::TakeMaterial(Part::ALL.to_vec())),
                Do(t!("Копировать свойства без имени"), "Ctrl+L", Wish::TakeMaterial(unnamed())),
                Sub(
                    t!("Копировать одно свойство"),
                    Part::ALL.into_iter().map(|p| Do(part_name(p), "", Wish::TakeMaterial(vec![p]))).collect(),
                ),
                Do(t!("Вставить свойства"), "Ctrl+P", Wish::PutMaterial),
            ]);
        }
        List::Bones => {
            let new = |title, keys, how| Do(title, keys, Wish::NewBone(how));
            let kind = |title, kind| Do(title, "", Wish::BoneType(kind));
            menu.extend([
                Sub(
                    t!("Добавить"),
                    vec![
                        new(t!("В конец"), "Ctrl+P", NewBone::End),
                        new(t!("Здесь"), "Ctrl+I", NewBone::Here),
                        Line,
                        new(t!("Копию"), "Ctrl+D", NewBone::Copy),
                        new(t!("Копию в конец"), "Ctrl+R", NewBone::CopyToEnd),
                        Line,
                        new(t!("Продолжение цепочки"), "Ctrl+L", NewBone::Link),
                    ],
                ),
                remove(),
            ]);
            menu.extend(order());
            menu.extend(all());
            menu.extend(numbers());
            menu.extend([
                Line,
                Sub(
                    t!("Тип"),
                    vec![
                        kind(t!("Вращение"), BoneType::Turns),
                        kind(t!("Вращение и движение"), BoneType::Moves),
                        kind("IK", BoneType::Ik),
                        kind(t!("Скручивание"), BoneType::Twist),
                        kind(t!("Скрытая"), BoneType::Hidden),
                    ],
                ),
            ]);
        }
        List::Morphs => {
            let new = |title, kind| Do(title, "", Wish::NewMorph(kind));
            menu.extend([
                Sub(
                    t!("Создать морф"),
                    vec![
                        Do(t!("Вершины или UV, правкой модели…"), "", Wish::DraftMorph),
                        new(t!("Вершины"), 1),
                        new("UV", 3),
                        new(t!("Кость"), 2),
                        new(t!("Импульс"), 10),
                        new(t!("Материал"), 8),
                        Line,
                        new(t!("Переключение"), 9),
                        new(t!("Группа"), 0),
                    ],
                ),
                Do(t!("Открыть редактор"), "Ctrl+E", Wish::EditMorph),
                act(t!("Дублировать"), "Ctrl+D", ListAction::Duplicate),
                Line,
                run(t!("Собрать в группу"), "Ctrl+G", "Собрать в группу"),
                run(t!("Собрать в переключатель"), "Ctrl+F", "Собрать в переключатель"),
                run(t!("Объединить, складывая"), "Ctrl+J", "Объединить, складывая"),
                run(t!("Объединить, дополняя"), "", "Объединить, дополняя"),
                Line,
                remove(),
            ]);
            menu.extend(order());
            menu.extend(all());
            menu.extend(numbers());
        }
        List::Frames => {
            menu.extend([Do(t!("Добавить"), "Ctrl+P", Wish::AddAt(list, true)), remove()]);
            menu.extend(order());
            menu.extend(all());
        }
        List::Bodies | List::Joints | List::SoftBodies => {
            menu.extend(add(["Ctrl+I", "Ctrl+P"]));
            menu.push(remove());
            menu.extend(order());
            menu.extend(all());
            match list {
                List::Bodies => {
                    menu.extend([Line, Do(t!("Имя из связанной кости"), "Ctrl+N", Wish::NameByLinks(list))]);
                    menu.extend(numbers());
                }
                List::Joints => menu.extend([Line, Do(t!("Имя из названия тела Б"), "Ctrl+N", Wish::NameByLinks(list))]),
                _ => {}
            }
        }
        List::Textures => {
            menu.extend(add(["Ctrl+I", "Ctrl+P"]));
            menu.push(remove());
            menu.extend(order());
            menu.extend(all());
            menu.extend(numbers());
            return menu;
        }
    }
    menu.extend(rows_csv());
    let more: &[(&'static str, &'static str)] = match list {
        List::Materials => &[("Выбрать вершины", "Вершины выбранных материалов")],
        List::Bones => &[
            ("Выбрать вершины", "Вершины выбранных костей"),
            ("Выбрать потомков", "Кости с потомками"),
            ("Выбрать парные", "Парные кости"),
        ],
        _ => &[],
    };
    menu.push(Line);
    menu.extend(more.iter().map(|(title, command)| run(crate::i18n::tr(title), "", command)));
    menu.push(run(t!("Показать в 3D"), "", "Показать выбранное"));
    menu
}

/// Строки списка файлом и через буфер обмена.
fn rows_csv() -> Vec<Item> {
    use Item::{Do, Line};
    vec![
        Line,
        Do(t!("Сохранить CSV…"), "", Wish::SaveRows),
        Do(t!("Загрузить CSV…"), "", Wish::Command("Импорт из CSV…")),
        Line,
        Do(t!("Копировать"), "Ctrl+C", Wish::Command("Копировать строки")),
        Do(t!("Вставить"), "Ctrl+V", Wish::Command("Вставить строки")),
    ]
}

/// Меню списков вершин и граней.
pub(super) fn classic_mesh(vertices: bool) -> Vec<Item> {
    use Item::{Do, Line};
    let mut menu = if vertices { rows_csv().split_off(1) } else { Vec::new() };
    if vertices {
        menu.push(Line);
    }
    let run = |title, keys, command| Do(title, keys, Wish::Command(command));
    menu.extend([
        run(t!("Удалить"), "Delete", "Удалить выбранное"),
        run(t!("Выбрать всё"), "Ctrl+A", "Выбрать всё"),
        run(t!("Показать в 3D"), "", "Показать выбранное"),
    ]);
    menu
}

pub(super) fn draw(ui: &mut Ui, items: &[Item], clip: bool, wishes: &mut Vec<Wish>) {
    for entry in items {
        match entry {
            Item::Line => drop(ui.separator()),
            Item::Sub(title, inner) => drop(ui.menu_button(*title, |ui| draw(ui, inner, clip, wishes))),
            Item::Do(title, keys, wish) => {
                let enabled = clip || !matches!(wish, Wish::PutMaterial);
                let response = ui.add_enabled(enabled, eframe::egui::Button::new(*title).shortcut_text(*keys));
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, *title));
                if response.clicked() {
                    wishes.push(wish.clone());
                    ui.close();
                }
            }
        }
    }
}

/// Клавиши этого меню вместе с просьбами.
pub(super) fn keys(items: Vec<Item>) -> Vec<(&'static str, Wish)> {
    let mut found = Vec::new();
    for entry in items {
        match entry {
            // Эти сочетания программа понимает и без меню.
            Item::Do(_, "" | "Delete" | "Ctrl+C" | "Ctrl+V" | "Ctrl+A", _) | Item::Line => {}
            Item::Do(_, keys, wish) => found.push((keys, wish)),
            Item::Sub(_, inner) => found.extend(self::keys(inner)),
        }
    }
    found
}

/// Что делают со строками второго списка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowAct {
    Do(ListAction),
    All,
    /// Номера объектов, на которые указывают строки.
    Numbers,
    /// Строки для объектов, чьи номера скопированы.
    Paste,
}

pub(super) const ROW_KEYS: [(&str, RowAct); 8] = [
    ("Ctrl+P", RowAct::Do(ListAction::Add)),
    ("Ctrl+D", RowAct::Do(ListAction::Duplicate)),
    ("Delete", RowAct::Do(ListAction::Remove)),
    ("Ctrl+Up", RowAct::Do(ListAction::Up)),
    ("Ctrl+Down", RowAct::Do(ListAction::Down)),
    ("Ctrl+A", RowAct::All),
    ("Ctrl+X", RowAct::Numbers),
    ("Ctrl+V", RowAct::Paste),
];

/// Меню второго списка: только то, что он умеет.
pub(super) fn of_rows(ui: &mut Ui, can: &[RowAct], asked: &mut Option<RowAct>) {
    for (keys, act) in ROW_KEYS {
        let title = match act {
            RowAct::Do(ListAction::Add) => t!("Добавить"),
            RowAct::Do(ListAction::Duplicate) => t!("Дублировать"),
            RowAct::Do(ListAction::Remove) => t!("Удалить"),
            RowAct::Do(ListAction::Up) => t!("Выше"),
            RowAct::Do(_) => t!("Ниже"),
            RowAct::All => t!("Выбрать всё"),
            RowAct::Numbers => t!("Копировать номера"),
            RowAct::Paste => t!("Вставить по скопированным номерам"),
        };
        if can.contains(&act) {
            let response = ui.add(eframe::egui::Button::new(title).shortcut_text(keys));
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
            if response.clicked() {
                *asked = Some(act);
                ui.close();
            }
        }
    }
}

fn unnamed() -> Vec<Part> {
    Part::ALL.into_iter().filter(|p| !matches!(p, Part::Name | Part::NameEn)).collect()
}

/// Меню списка `list`. `clip` — скопированы ли свойства материала.
pub(super) fn of_list(ui: &mut Ui, list: List, clip: bool, wishes: &mut Vec<Wish>) {
    let mut act = |ui: &mut Ui, title: &str, wish: Wish| {
        if item(ui, true, title) {
            wishes.push(wish);
        }
    };
    let each: &[(&str, &'static str)] = match list {
        List::Materials => &[("Выбрать вершины", "Вершины выбранных материалов")],
        List::Bones => &[
            ("Выбрать вершины", "Вершины выбранных костей"),
            ("Выбрать потомков", "Кости с потомками"),
            ("Выбрать парные", "Парные кости"),
        ],
        List::Morphs => &[
            ("Собрать в группу", "Собрать в группу"),
            ("Собрать в переключатель", "Собрать в переключатель"),
            ("Объединить, складывая", "Объединить, складывая"),
            ("Объединить, дополняя", "Объединить, дополняя"),
        ],
        List::Bodies => &[("Имена по костям", "Имена тел по костям")],
        List::Joints => &[("Имена по телам", "Имена соединений по телам")],
        _ => &[],
    };
    if list == List::Materials {
        act(ui, t!("Объединить"), Wish::MergeMaterials);
        ui.menu_button(t!("Дублировать"), |ui| {
            for (title, what) in
                [(t!("Только грани"), Copy::Faces), (t!("Грани и вершины"), Copy::Vertices), (t!("Всё, с морфами"), Copy::Everything)]
            {
                act(ui, title, Wish::DuplicateMaterials(what));
            }
        });
    }
    if list.can_add() {
        act(ui, t!("Добавить"), Wish::List(list, ListAction::Add));
    }
    if list.can_duplicate() {
        act(ui, t!("Дублировать"), Wish::List(list, ListAction::Duplicate));
    }
    act(ui, t!("Удалить"), Wish::List(list, ListAction::Remove));
    ui.separator();
    for (title, action) in [
        (t!("Выше"), ListAction::Up),
        (t!("Ниже"), ListAction::Down),
        (t!("В начало списка"), ListAction::Top),
        (t!("В конец списка"), ListAction::Bottom),
    ] {
        act(ui, title, Wish::List(list, action));
    }
    ui.separator();
    act(ui, t!("Выбрать всё"), Wish::Command("Выбрать всё"));
    for (title, command) in each {
        act(ui, crate::i18n::tr(title), Wish::Command(command));
    }
    act(ui, t!("Копировать номера"), Wish::Numbers(list));
    if list == List::Materials {
        ui.separator();
        act(ui, t!("Копировать свойства"), Wish::TakeMaterial(Part::ALL.to_vec()));
        act(ui, t!("Копировать свойства без имени"), Wish::TakeMaterial(unnamed()));
        ui.menu_button(t!("Копировать одно свойство"), |ui| {
            for part in Part::ALL {
                act(ui, part_name(part), Wish::TakeMaterial(vec![part]));
            }
        });
        if item(ui, clip, t!("Вставить свойства")) {
            wishes.push(Wish::PutMaterial);
        }
    }
    if list == List::Textures {
        return;
    }
    ui.separator();
    for (title, command) in [
        (t!("Копировать строки CSV"), "Копировать строки"),
        (t!("Вставить строки CSV"), "Вставить строки"),
        (t!("Экспорт в CSV…"), "Экспорт в CSV…"),
        (t!("Импорт из CSV…"), "Импорт из CSV…"),
    ] {
        if item(ui, true, title) {
            wishes.push(Wish::Command(command));
        }
    }
    ui.separator();
    if item(ui, true, t!("Показать в 3D")) {
        wishes.push(Wish::Command("Показать выбранное"));
    }
}

/// Меню материала в окне маскировки.
pub(super) fn of_mask(ui: &mut Ui, wishes: &mut Vec<Wish>) {
    let groups: [&[(&str, Wish)]; 5] = [
        &[
            (t!("Выбрать грани"), Wish::Command("Вершины выбранных материалов")),
            (t!("Снять выбор"), Wish::Command("Снять выбор")),
            (t!("Отделить выбранные грани в новый материал"), Wish::Command("Отделить в новый материал")),
        ],
        &[(t!("Выше"), Wish::List(List::Materials, ListAction::Up)), (t!("Ниже"), Wish::List(List::Materials, ListAction::Down))],
        &[
            (t!("Показать все"), Wish::Mask(Mask::ShowAll)),
            (t!("Скрыть все"), Wish::Mask(Mask::HideAll)),
            (t!("Обратить показ"), Wish::Mask(Mask::Invert)),
            (t!("Показать только выбранные"), Wish::Mask(Mask::Only)),
        ],
        &[(t!("Объединить"), Wish::MergeMaterials)],
        &[
            (t!("Удалить выбранные материалы"), Wish::List(List::Materials, ListAction::Remove)),
            (t!("Удалить скрытые материалы"), Wish::Mask(Mask::RemoveHidden)),
        ],
    ];
    for (n, group) in groups.into_iter().enumerate() {
        if n > 0 {
            ui.separator();
        }
        for (title, wish) in group {
            if item(ui, true, title) {
                wishes.push(wish.clone());
            }
        }
    }
}

fn part_name(part: Part) -> &'static str {
    match part {
        Part::Name => t!("Имя"),
        Part::NameEn => t!("Английское имя"),
        Part::Diffuse => t!("Основной цвет"),
        Part::Specular => t!("Блик"),
        Part::Ambient => t!("Окружение"),
        Part::Flags => t!("Тени и показ"),
        Part::Edge => t!("Контур"),
        Part::Texture => t!("Текстура"),
        Part::Sphere => t!("Сфера"),
        Part::Toon => "Toon",
        Part::Memo => t!("Заметка"),
    }
}

impl App {
    /// Исполнить просьбы форм и меню.
    pub(super) fn grant(&mut self, wishes: Vec<Wish>, ctx: &egui::Context) {
        for wish in wishes {
            match wish {
                Wish::List(list, action) => self.list_action(list, action),
                Wish::Command(title) => drop(self.run_command(title, ctx)),
                Wish::Say(text) => self.say(text),
                Wish::Details(on) => {
                    self.settings.details = on;
                    self.store_settings();
                }
                Wish::EditMorph if self.legacy() => self.edit_morph(),
                Wish::EditMorph => self.settings.details = true,
                Wish::DraftMorph => self.draft_morph(None),
                Wish::Numbers(list) => {
                    let all = self.selected_all(list);
                    ctx.copy_text(bridge::joined(&all));
                    self.form.copied = Some((list, all));
                }
                Wish::NewBone(how) => self.new_bone(how),
                Wish::BoneType(kind) => self.set_bone_type(kind),
                Wish::NewMorph(kind) => self.new_morph(kind),
                Wish::AddAt(list, tail) => self.add_at(list, tail),
                Wish::NameByLinks(list) => self.name_by_links(list),
                Wish::SaveRows => self.save_rows(),
                Wish::Jump(tab, index) => self.jump(tab, index),
                Wish::MergeMaterials => self.merge_materials(),
                Wish::DuplicateMaterials(what) => self.duplicate_materials(what),
                Wish::TakeMaterial(parts) => {
                    if let Some(model) = &mut self.model
                        && let Some(from) = model.selection.material.primary().and_then(|i| model.doc.pmx().materials.get(i))
                    {
                        model.material_clip = Some((from.clone(), parts));
                    }
                }
                Wish::PutMaterial => {
                    if let Some(model) = &mut self.model
                        && let Some((from, parts)) = &model.material_clip
                    {
                        let to = model.selection.material.all();
                        let changed = model.doc.edit("Вставить свойства материала", Sections::MATERIALS, |p| {
                            material::paste(p, from, parts, &to)
                        });
                        self.say(t!("Изменено материалов: {}", changed));
                    }
                }
                Wish::Mask(what) => self.mask_materials(what),
            }
        }
    }

    fn merge_materials(&mut self) {
        let Some(model) = &mut self.model else { return };
        let chosen = model.selection.material.all();
        if chosen.len() < 2 {
            self.say(t!("Выберите два материала или больше: Ctrl+щелчок добавляет к выбранным").to_owned());
            return;
        }
        if let Some(map) = model.doc.edit("Объединить материалы", Sections::ALL, |p| material::merge(p, &chosen)) {
            map.apply(&mut model.hidden);
            model.selection.material.set(chosen.first().copied());
            self.say(t!("Объединено материалов: {}", chosen.len()));
        }
    }

    fn duplicate_materials(&mut self, what: Copy) {
        let Some(model) = &mut self.model else { return };
        let chosen = model.selection.material.all();
        let copies = model.doc.edit("Дублировать материалы", Sections::ALL, |p| material::duplicate(p, &chosen, what));
        for &at in &copies {
            model.hidden.insert(at.min(model.hidden.len()), false);
        }
        if !copies.is_empty() {
            model.selection.material.set_many(copies, None);
        }
    }

    fn mask_materials(&mut self, what: Mask) {
        let Some(model) = &mut self.model else { return };
        match what {
            Mask::ShowAll => model.hidden.fill(false),
            Mask::HideAll => model.hidden.fill(true),
            Mask::Invert => model.hidden.iter_mut().for_each(|h| *h ^= true),
            Mask::Only => {
                let chosen = &model.selection.material;
                model.hidden.iter_mut().enumerate().for_each(|(i, hidden)| *hidden = !chosen.contains(i));
            }
            Mask::RemoveHidden => {
                let hidden: Vec<usize> = (0..model.hidden.len()).filter(|i| model.hidden[*i]).collect();
                if hidden.is_empty() {
                    self.say(t!("Скрытых материалов нет").to_owned());
                    return;
                }
                model.selection.material.set_many(hidden, None);
                self.list_action(List::Materials, ListAction::Remove);
            }
        }
    }
}
