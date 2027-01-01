//! Меню правой кнопки у списков: те же действия, что в PMX Editor.

use eframe::egui::Ui;
use pmx_doc::material_text;
use pmx_doc::ops::material::{self, Copy, Part};

use super::classic::NewBone;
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

/// Строка меню старого вида. Название — с клавишей доступа: «Удалить|R».
pub(super) enum Item {
    Line,
    /// Название, клавиши списка и просьба.
    Do(&'static str, &'static str, Wish),
    /// То, что сейчас нельзя.
    Off(&'static str, &'static str),
    Check(&'static str, bool, Wish),
    Sub(&'static str, Vec<Item>),
}

/// От чего зависит, что в меню списка доступно.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Facts {
    pub chosen: usize,
    pub with_faces: bool,
    /// Выбранные морфы: один вершинный или UV, все одного вида, есть что собрать в группу.
    pub editable: bool,
    pub alike: bool,
    pub groupable: bool,
    /// Среди выбранных рамок есть системная; перед единственной выбранной стоит системная.
    pub system: bool,
    pub after_system: bool,
}

/// Меню списка в порядке PMX Editor. Отсюда же берутся клавиши, которые действуют, пока щёлкнули в этот список.
pub(super) fn classic(list: List, facts: Facts) -> Vec<Item> {
    use Item::{Do, Line, Sub};
    let (some, many) = (facts.chosen > 0, facts.chosen > 1);
    let when = |on: bool, item: Item| match item {
        Do(title, keys, _) if !on => Item::Off(title, keys),
        item => item,
    };
    let act = |title, keys, action| Do(title, keys, Wish::List(list, action));
    let run = |title, keys, command| Do(title, keys, Wish::Command(command));
    let mut menu = Vec::new();
    let remove = |on: bool| when(on, act("Удалить|R", "Delete", ListAction::Remove));
    let order = |up: bool, down: bool| {
        [when(up, act("Поднять|U", "Ctrl+Up", ListAction::Up)), when(down, act("Опустить|D", "Ctrl+Down", ListAction::Down))]
    };
    let all = || run("Выбрать всё|A", "Ctrl+A", "Выбрать всё");
    // У материалов, тел и привязок эти пункты доступны и тогда, когда ничего не выбрано.
    let free_numbers = || Do("Копировать номер|X", "Ctrl+X", Wish::Numbers(list));
    let by_links = |title| Do(title, "Ctrl+N", Wish::NameByLinks(list));
    let numbers = || when(some, free_numbers());
    let add = |tail| {
        let new = |title, keys, tail| when(!many, Do(title, keys, Wish::AddAt(list, tail)));
        [new("Добавить|I", "Ctrl+I", false), new(tail, "Ctrl+P", true)]
    };
    match list {
        List::Materials => {
            menu.extend([when(many, Do("Объединить|J", "Ctrl+J", Wish::MergeMaterials)), Line, remove(some), Line]);
            menu.extend(order(some, some));
            menu.extend([Line, all(), Line, free_numbers(), Line]);
            let copy = |title, what| Do(title, "", Wish::DuplicateMaterials(what));
            menu.extend([
                Sub(
                    "Дублировать|P",
                    vec![
                        copy("Полигоны|F", Copy::Faces),
                        copy("Вершины и полигоны|V", Copy::Vertices),
                        Line,
                        copy("Всё|A", Copy::Everything),
                    ],
                ),
                Line,
                when(!many, Do("Копировать|C", "Ctrl+K", Wish::TakeMaterial(Part::ALL.to_vec()))),
                // Этот пункт доступен и при нескольких выбранных: берётся первый.
                Do("Копировать (без имени)|D", "Ctrl+L", Wish::TakeMaterial(unnamed())),
            ]);
            let part = |title, part| when(!many, Do(title, "", Wish::TakeMaterial(vec![part])));
            menu.push(Sub(
                "Копировать по частям|K",
                vec![
                    part("Имя|N", Part::Name),
                    part("Имя (англ)|E", Part::NameEn),
                    Line,
                    part("Рассеянный цвет|D", Part::Diffuse),
                    part("Блик|S", Part::Specular),
                    part("Фоновый|A", Part::Ambient),
                    Line,
                    part("Тени и прорисовка|F", Part::Flags),
                    part("Контур|G", Part::Edge),
                    Line,
                    part("Текстура|X", Part::Texture),
                    part("Сфера|P", Part::Sphere),
                    part("Тун-шейдер|T", Part::Toon),
                    Line,
                    part("Примечание|M", Part::Memo),
                ],
            ));
            menu.push(Do("Вставить|P", "Ctrl+P", Wish::PutMaterial));
            menu.push(Line);
            menu.extend(rows_csv(FILES, ["Копировать CSV|C", "Вставить CSV|V"]));
            menu.extend([Line, Item::Check("Сохранять полигоны в CSV|F", facts.with_faces, Wish::FacesInCsv)]);
            return menu;
        }
        List::Bones => {
            let new = |title, keys, how, on| when(on, Do(title, keys, Wish::NewBone(how)));
            menu.extend([
                Sub(
                    "Добавить|I",
                    vec![
                        new("В конец|P", "Ctrl+P", NewBone::End, !many),
                        new("Здесь|I", "Ctrl+I", NewBone::Here, some && !many),
                        Line,
                        new("Копию|X", "Ctrl+D", NewBone::Copy, some && !many),
                        new("Копию в конец|N", "Ctrl+R", NewBone::CopyToEnd, some && !many),
                        Line,
                        new("Связь|C", "Ctrl+L", NewBone::Link, some && !many),
                    ],
                ),
                remove(some),
                Line,
            ]);
            menu.extend(order(some, some));
            menu.extend([Line, all(), Line, numbers(), Line, when(some, Do("Тип…|T", "", Wish::AskBoneType))]);
        }
        List::Morphs => {
            let new = |title, wish| when(!many, Do(title, "", wish));
            menu.extend([
                Sub(
                    "Создать морф|N",
                    vec![
                        new("Вершины или UV…|V", Wish::DraftMorph),
                        new("Кость|B", Wish::NewMorph(2)),
                        new("Импульс|I", Wish::NewMorph(10)),
                        new("Материала|M", Wish::NewMorph(8)),
                        Line,
                        new("Переключение|F", Wish::NewMorph(9)),
                        new("Группу|G", Wish::NewMorph(0)),
                    ],
                ),
                when(facts.editable, Do("Открыть редактор|E", "Ctrl+E", Wish::EditMorph)),
                when(some, act("Дублировать|C", "Ctrl+D", ListAction::Duplicate)),
                Line,
                when(facts.groupable, run("Присоединить к группе|G", "Ctrl+G", "Собрать в группу")),
                // Этот пункт доступен всегда, но без выбранных ничего не делает.
                run("Присоединить к переключению|F", "Ctrl+F", "Собрать в переключатель"),
                when(facts.alike, run("Объединить с похожей трансф. (перекрытие)|J", "Ctrl+J", "Объединить, складывая")),
                when(facts.alike, run("Объединить с похожей трансф.|K", "", "Объединить, дополняя")),
                Line,
                remove(some),
                Line,
            ]);
            menu.extend(order(some, some));
            menu.extend([Line, all(), Line, numbers()]);
        }
        List::Frames => {
            let free = some && !facts.system;
            menu.extend([when(!many, Do("Создать|P", "Ctrl+P", Wish::AddAt(list, true))), remove(free), Line]);
            menu.extend(order(free && !facts.after_system, free));
            menu.extend([Line, all()]);
        }
        List::Bodies | List::Joints | List::SoftBodies => {
            menu.extend(add(if list == List::Joints { "Добавить снизу|P" } else { "Добавить в конец|P" }));
            menu.extend([Line, remove(some), Line]);
            menu.extend(order(some, some));
            menu.extend([Line, all()]);
            match list {
                List::Bodies => {
                    menu.extend([Line, by_links("Имя из связанной кости|N"), Line, free_numbers()]);
                }
                List::Joints => menu.extend([Line, by_links("Имя из названия тела Б|N")]),
                _ => {}
            }
        }
        List::Textures => {
            menu.extend(add("Добавить в конец|P"));
            menu.push(remove(some));
            menu.extend(order(some, some));
            menu.extend([all(), numbers()]);
            return menu;
        }
    }
    menu.push(Line);
    // Многоточие у этих пунктов стояло только у вершин, материалов и костей.
    let files = match list {
        List::Bones => FILES,
        List::Morphs => ["Сохранить CSV|S", "Вставить CSV|O"],
        _ => ["Сохранить CSV|S", "Загрузить CSV|O"],
    };
    menu.extend(rows_csv(files, ["Копировать|C", "Вставить|V"]));
    menu
}

const FILES: [&str; 2] = ["Сохранить CSV…|S", "Загрузить CSV…|O"];

/// Строки списка файлом и через буфер обмена.
fn rows_csv([save, load]: [&'static str; 2], [copy, paste]: [&'static str; 2]) -> [Item; 5] {
    use Item::{Do, Line};
    [
        Do(save, "", Wish::SaveRows),
        Do(load, "", Wish::LoadRows),
        Line,
        Do(copy, "Ctrl+C", Wish::Command("Копировать строки")),
        Do(paste, "Ctrl+V", Wish::Command("Вставить строки")),
    ]
}

/// Меню списка вершин.
pub(super) fn of_vertices() -> Vec<Item> {
    rows_csv(FILES, ["Копировать|C", "Вставить|V"]).into()
}

pub(super) fn draw(ui: &mut Ui, items: &[Item], wishes: &mut Vec<Wish>) {
    use super::legacy::{SUBMENU, menu_row};
    ui.spacing_mut().item_spacing.y = 0.0;
    for entry in items {
        let clicked = match entry {
            Item::Line => {
                ui.separator();
                None
            }
            Item::Sub(title, inner) => {
                // Если внутри всё недоступно, не открывается и само меню.
                let any = inner.iter().any(|i| matches!(i, Item::Do(..)));
                let response = menu_row(ui, title, SUBMENU, None, any);
                if any {
                    egui::containers::menu::SubMenu::new().show(ui, &response, |ui| draw(ui, inner, wishes));
                }
                None
            }
            Item::Off(title, keys) => {
                menu_row(ui, title, keys, None, false);
                None
            }
            Item::Do(title, keys, wish) => menu_row(ui, title, keys, None, true).clicked().then_some(wish),
            Item::Check(title, on, wish) => menu_row(ui, title, "", Some(*on), true).clicked().then_some(wish),
        };
        if let Some(wish) = clicked {
            wishes.push(wish.clone());
            ui.close();
        }
    }
}

/// Клавиши этого меню вместе с просьбами.
pub(super) fn keys(items: Vec<Item>) -> Vec<(&'static str, Wish)> {
    let mut found = Vec::new();
    for entry in items {
        match entry {
            // Эти сочетания программа понимает и без меню.
            Item::Do(_, "" | "Ctrl+C" | "Ctrl+V" | "Ctrl+A", _) | Item::Line | Item::Off(..) | Item::Check(..) => {}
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

/// Меню второго списка: названия строк, между которыми — черты.
pub(super) type RowMenu = &'static [&'static [(&'static str, RowAct)]];

const R_REMOVE: (&str, RowAct) = ("Удалить|R", RowAct::Do(ListAction::Remove));
const R_ORDER: &[(&str, RowAct)] = &[("Поднять|U", RowAct::Do(ListAction::Up)), ("Опустить|D", RowAct::Do(ListAction::Down))];
const R_ALL: &[(&str, RowAct)] = &[("Выбрать всё|A", RowAct::All)];

pub(super) const IK_MENU: RowMenu = &[&[R_REMOVE], R_ORDER, R_ALL, &[("Добавить из индекса|V", RowAct::Paste)]];
pub(super) const OFFSET_MENU: RowMenu = &[
    &[("Создать|P", RowAct::Do(ListAction::Add)), ("Дублировать|C", RowAct::Do(ListAction::Duplicate))],
    &[R_REMOVE],
    R_ORDER,
    R_ALL,
    &[("Копировать номер|X", RowAct::Numbers), ("Вставить|V", RowAct::Paste)],
];
pub(super) const FRAME_MENU: RowMenu =
    &[&[R_REMOVE], R_ORDER, R_ALL, &[("Копировать номер|X", RowAct::Numbers), ("Вставить индекс|V", RowAct::Paste)]];
pub(super) const ANCHOR_MENU: RowMenu = &[&[R_REMOVE], R_ORDER, R_ALL];

/// Меню второго списка: то, чего нет в `can`, серое.
pub(super) fn of_rows(ui: &mut Ui, menu: RowMenu, can: &[RowAct], asked: &mut Option<RowAct>) {
    ui.spacing_mut().item_spacing.y = 0.0;
    for (n, group) in menu.iter().enumerate() {
        if n > 0 {
            ui.separator();
        }
        for (title, act) in *group {
            let keys = ROW_KEYS.iter().find(|(_, a)| a == act).map_or("", |(keys, _)| keys);
            if super::legacy::menu_row(ui, title, keys, None, can.contains(act)).clicked() {
                *asked = Some(*act);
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
                Wish::List(List::Materials, ListAction::Remove) if self.legacy() => {
                    if self.selected_all(List::Materials).is_empty() {
                        continue;
                    }
                    let lost = t!("Связанные с ними вершины, полигоны и морфы тоже будут удалены.");
                    let question = format!("{}\n※ {lost}", t!("Удалить выбранные материалы?"));
                    self.confirm(question, ctx, |a, _| a.list_action(List::Materials, ListAction::Remove));
                }
                Wish::List(list, action) => self.list_action(list, action),
                Wish::Command(title) => drop(self.run_command(title, ctx)),
                Wish::Say(text) => self.result(text),
                Wish::EditMorph => self.edit_morph(),
                Wish::DraftMorph => self.sculpt_morph(None),
                Wish::Numbers(list) => {
                    let all = self.selected_all(list);
                    if !all.is_empty() {
                        ctx.copy_text(bridge::joined(&all));
                    }
                    self.form.copied = Some((list, all));
                }
                Wish::NewBone(how) => self.new_bone(how),
                Wish::NewMorph(kind) => self.new_morph(kind),
                Wish::AddAt(list, tail) => self.add_at(list, tail),
                Wish::NameByLinks(list) => self.name_by_links(list),
                Wish::SaveRows => self.save_rows(),
                Wish::LoadRows => self.load_rows_dialog(),
                Wish::Jump(tab, index) => self.jump(tab, index),
                Wish::MergeMaterials => self.merge_materials(),
                // Без выбора старый редактор и не спрашивал.
                Wish::DuplicateMaterials(_) if self.legacy() && self.selected_all(List::Materials).is_empty() => {}
                Wish::DuplicateMaterials(what) => {
                    let affects = match what {
                        Copy::Faces => t!("※Это затронет полигоны"),
                        Copy::Vertices => t!("※Это затронет: вершины и полигоны."),
                        Copy::Everything => t!("※Это затронет: вершины, полигоны, морф."),
                    };
                    let question = format!("{}\n{affects}", t!("Дублировать выбранные части материала?"));
                    self.confirm(question, ctx, move |a, _| a.duplicate_materials(what));
                }
                Wish::AskBoneType => self.ask_bone_type(),
                Wish::BonesEach(what) => self.bones_each(what, ctx),
                Wish::FillFrame(items) => {
                    let question = t!("Добавить всё, что есть в списке?");
                    self.confirm(question, ctx, move |a, _| a.fill_frame(&items));
                }
                Wish::Soft(ask) => self.soft_ask(ask, ctx),
                Wish::Stretch(by) => self.stretch_window(ctx, by, false),
                Wish::Unfold(by) => self.stretch_window(ctx, by, true),
                Wish::ShowVersion => {
                    let version = self.document().map_or(2.0, |d| d.pmx().required_version());
                    self.report(t!("При сохранении (при автовыборе) модель будет записана как PMX {}", format!("{version:.1}")));
                }
                Wish::FacesInCsv => self.faces_in_csv ^= true,
                Wish::TakeMaterial(parts) if self.legacy() => {
                    let Some(model) = &self.model else { continue };
                    let p = model.doc.pmx();
                    if let Some(m) = model.selection.material.first().and_then(|i| p.materials.get(i)) {
                        ctx.copy_text(material_text::write(p, m, &parts));
                    }
                }
                Wish::PutMaterial if self.legacy() => self.classic.ask_material(ctx),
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

    /// Нанести на выбранные материалы свойства из буфера обмена. `false` — вставляли не их.
    pub(super) fn material_from(&mut self, text: &str) -> bool {
        if !self.classic.takes_material() {
            return false;
        }
        if let Some(model) = &mut self.model
            && let Some(first) = model.selection.material.first()
            && material_text::is_material(text)
        {
            let to = model.selection.material.all();
            let sections = Sections::MATERIALS.union(Sections::TEXTURES);
            let before = model.doc.revision();
            model.doc.edit("Вставить свойства материала", sections, |p| material_text::paste(p, text, &to));
            if model.doc.revision() != before {
                model.doc.mark_rows(to);
            }
            // Старый редактор оставлял выбранным только первый.
            model.selection.material.set(Some(first));
        }
        true
    }

    /// Удалить выбранные материалы, как старый редактор: вместе с опустевшими морфами и не выбирая ничего взамен.
    /// Возвращает, сколько ушло морфов.
    pub(super) fn drop_materials(&mut self) -> usize {
        let Some(model) = &mut self.model else { return 0 };
        let chosen = model.selection.material.all();
        if chosen.is_empty() {
            return 0;
        }
        let what = if chosen.len() > 1 { t!("материалы") } else { t!("материал") };
        let sections = List::Materials.sections().union(List::Morphs.sections());
        let (map, morphs) = model.doc.edit(&t!("Удалить {}", what), sections, |p| material::remove_with_morphs(p, &chosen));
        map.apply(&mut model.hidden);
        let before = model.morph_weights.len();
        morphs.apply(&mut model.morph_weights);
        // Вместе со списком материалов перечитывались списки морфов и рамок.
        for list in [List::Materials, List::Morphs, List::Frames] {
            model.selection.of(list).set(None);
        }
        before - morphs.new_len()
    }

    fn merge_materials(&mut self) {
        let legacy = self.legacy();
        let Some(model) = &mut self.model else { return };
        let chosen = model.selection.material.all();
        if chosen.len() < 2 {
            self.say(t!("Выберите два материала или больше: Ctrl+щелчок добавляет к выбранным").to_owned());
            return;
        }
        if let Some(map) = model.doc.edit("Объединить материалы", Sections::ALL, |p| material::merge(p, &chosen, legacy))
        {
            map.apply(&mut model.hidden);
            // Старый редактор перечитывал список, и выбранным не оставалось ничего.
            model.selection.material.set(chosen.first().copied().filter(|_| !legacy));
            self.say(t!("Объединено материалов: {}", chosen.len()));
        }
    }

    fn duplicate_materials(&mut self, what: Copy) {
        let repeat = if self.legacy() { material::duplicate_to_end } else { material::duplicate };
        let Some(model) = &mut self.model else { return };
        let chosen = model.selection.material.all();
        let copies = model.doc.edit("Дублировать материалы", Sections::ALL, |p| repeat(p, &chosen, what));
        for &at in &copies {
            model.hidden.insert(at.min(model.hidden.len()), false);
        }
        if !copies.is_empty() {
            model.selection.material.set_many(copies, None);
        }
        let morphs = model.doc.pmx().morphs.len();
        model.morph_weights.resize(morphs, 0.0);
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
