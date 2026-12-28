//! Меню правой кнопки у списков: те же действия, что в PMX Editor.

use eframe::egui::Ui;
use pmx_doc::ops::material::{self, Copy, Part};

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
        let unnamed = Part::ALL.into_iter().filter(|p| !matches!(p, Part::Name | Part::NameEn));
        act(ui, t!("Копировать свойства без имени"), Wish::TakeMaterial(unnamed.collect()));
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
                Wish::Numbers(list) => {
                    if let Some(model) = &self.model {
                        ctx.copy_text(bridge::joined(model.selection.get(list).all()));
                    }
                }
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
