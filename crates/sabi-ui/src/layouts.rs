//! Макеты: готовые и свои расположения панелей, их меню и окна с вопросами. Какие в программе
//! панели и как они стоят в готовых макетах, говорит сама программа ([`Kit`]).

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::marker::PhantomData;

use egui::{Button, Ui};
use serde::{Deserialize, Serialize};

use crate::dock::{self, Act, Dock, Side, Spot, State, Whereabouts};
use crate::icons::Icon;

/// Панели программы и её готовые макеты.
pub trait Kit: Clone + Debug + Default + PartialEq + 'static {
    /// Ключ и значок каждой панели. Ключ записан в настройках, его не меняют.
    const PANELS: &'static [(&'static str, Icon)];
    /// Кому достаётся свободное место, по старшинству.
    const MAIN: &'static [&'static str];
    /// Готовые макеты. Решётка отличает их от своих: в своих именах её в начале нет.
    const READY: &'static [&'static str];
    /// Надписи меню начинаются с большой буквы.
    const CAPITAL: bool;
    fn title(panel: &str) -> &'static str;
    fn layout_title(layout: &str) -> &'static str;
    fn build(layout: &str) -> Dock;
    /// Куда встаёт панель, открытая из списка.
    fn home(dock: &Dock, panel: &str) -> Spot;
    /// Размер своего окна панели.
    fn window(panel: &str) -> [f32; 2];
}

/// Свой макет, каким его сохранили.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Own {
    pub name: String,
    pub dock: Dock,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, bound = "K: Kit")]
pub struct Layouts<K: Kit> {
    pub current: String,
    pub own: Vec<Own>,
    /// Макеты, где панели с тех пор двигали: как они стоят сейчас.
    pub moved: BTreeMap<String, Dock>,
    /// Панели закреплены: их нельзя сдвинуть случайно.
    pub locked: bool,
    #[serde(skip)]
    kit: PhantomData<K>,
}

impl<K: Kit> Default for Layouts<K> {
    fn default() -> Self {
        Self { current: K::READY[0].into(), own: Vec::new(), moved: BTreeMap::new(), locked: false, kit: PhantomData }
    }
}

impl<K: Kit> Layouts<K> {
    /// Макеты из файла настроек; испорченные не должны утянуть за собой остальные настройки.
    pub fn read<'de, D: serde::Deserializer<'de>>(source: D) -> Result<Self, D::Error> {
        let mut read: Self = serde_json::from_value(serde_json::Value::deserialize(source)?).unwrap_or_default();
        let known: Vec<&str> = K::PANELS.iter().map(|p| p.0).collect();
        read.own.iter_mut().map(|o| &mut o.dock).chain(read.moved.values_mut()).for_each(|dock| dock.mend(&known));
        if !read.exists(&read.current) {
            read.current = K::READY[0].into();
        }
        Ok(read)
    }

    pub fn exists(&self, key: &str) -> bool {
        K::READY.contains(&key) || self.is_own(key)
    }

    pub fn is_own(&self, key: &str) -> bool {
        self.own.iter().any(|o| o.name == key)
    }

    pub fn title(&self, key: &str) -> String {
        if K::READY.contains(&key) { K::layout_title(key).into() } else { key.into() }
    }

    fn saved(&self, key: &str) -> Dock {
        self.own.iter().find(|o| o.name == key).map_or_else(|| K::build(key), |o| o.dock.clone())
    }

    /// Как панели стоят сейчас.
    pub fn now(&self) -> Dock {
        self.moved.get(&self.current).cloned().unwrap_or_else(|| self.saved(&self.current))
    }

    pub fn is_moved(&self) -> bool {
        self.moved.contains_key(&self.current)
    }

    pub fn set(&mut self, dock: Dock) {
        if dock == self.saved(&self.current) {
            self.moved.remove(&self.current);
        } else {
            self.moved.insert(self.current.clone(), dock);
        }
    }

    /// Вернуть макет к сохранённому.
    pub fn reset(&mut self) {
        self.moved.remove(&self.current);
    }

    /// Запомнить нынешнее расположение в своём макете.
    pub fn save(&mut self) {
        let dock = self.now();
        if let Some(own) = self.own.iter_mut().find(|o| o.name == self.current) {
            own.dock = dock;
            self.reset();
        }
    }

    /// Имя, под которым можно сохранить: без пробелов по краям и решётки в начале, непустое.
    pub fn clean(name: &str) -> Option<String> {
        let name: String = name.trim().trim_start_matches('#').trim().chars().take(40).collect();
        (!name.is_empty()).then_some(name)
    }

    /// Нынешнее расположение — новым своим макетом. Прежний возвращается к своему виду,
    /// макет с таким же именем заменяется.
    pub fn save_as(&mut self, name: &str) {
        let Some(name) = Self::clean(name) else { return };
        let dock = self.now();
        self.reset();
        match self.own.iter_mut().find(|o| o.name == name) {
            Some(own) => own.dock = dock,
            None => self.own.push(Own { name: name.clone(), dock }),
        }
        self.moved.remove(&name);
        self.current = name;
    }

    /// Занятое имя не берётся.
    pub fn rename(&mut self, old: &str, name: &str) {
        let Some(name) = Self::clean(name).filter(|n| !self.is_own(n)) else { return };
        let Some(own) = self.own.iter_mut().find(|o| o.name == old) else { return };
        own.name = name.clone();
        if let Some(dock) = self.moved.remove(old) {
            self.moved.insert(name.clone(), dock);
        }
        if self.current == old {
            self.current = name;
        }
    }

    pub fn delete(&mut self, name: &str) {
        self.own.retain(|o| o.name != name);
        self.moved.remove(name);
        if self.current == name {
            self.current = K::READY[0].into();
        }
    }

    /// Открыта ли панель хоть где-нибудь: в главном окне или в своём.
    pub fn has(&self, panel: &str) -> bool {
        self.now().has(panel)
    }

    /// Переставить панели.
    pub fn act(&mut self, act: &Act, state: &mut State, room: egui::Rect) {
        let mut dock = self.now();
        dock.apply(act, state, state.area().unwrap_or(room), K::MAIN);
        self.set(dock);
    }

    /// Показать панель, где бы она ни стояла, а закрытую — открыть на её обычном месте.
    pub fn open(&mut self, panel: &str, state: &mut State, room: egui::Rect) {
        let dock = self.now();
        let act = if dock.has(panel) { Act::Show(panel.into()) } else { Act::Put(panel.into(), K::home(&dock, panel)) };
        self.act(&act, state, room);
    }
}

// ─────────────── меню ───────────────

/// Надпись меню так, как принято в программе.
fn say<K: Kit>(text: &str) -> String {
    let mut letters = text.chars();
    match letters.next() {
        Some(first) if K::CAPITAL => first.to_uppercase().chain(letters).collect(),
        _ => text.to_owned(),
    }
}

/// Меню панели: правая кнопка на вкладке или точки в конце полоски.
pub fn panel_menu<K: Kit>(ui: &mut Ui, locked: &mut bool, key: &str, place: &Whereabouts<'_>) -> Option<Act> {
    let mut act = None;
    ui.set_min_width(200.0);
    if !place.floating {
        let text = if place.expanded { t!("вернуть размер") } else { t!("развернуть") };
        if ui.button(say::<K>(text)).on_hover_text(t!("То же — двойной щелчок по вкладке.")).clicked() {
            act = Some(Act::Expand(key.into()));
        }
    }
    ui.add_enabled_ui(!*locked, |ui| {
        if place.floating {
            if ui.button(say::<K>(t!("вернуть в главное окно"))).clicked() {
                act = Some(Act::Put(key.into(), Spot::Edge(Side::Right)));
            }
        } else if ui.button(say::<K>(t!("в отдельное окно"))).clicked() {
            act = Some(Act::Put(key.into(), Spot::Window { place: None, size: K::window(key) }));
        }
        ui.menu_button(say::<K>(t!("к краю окна")), |ui| {
            for (text, side) in
                [(t!("слева"), Side::Left), (t!("справа"), Side::Right), (t!("сверху"), Side::Top), (t!("снизу"), Side::Bottom)]
            {
                if ui.button(say::<K>(text)).clicked() {
                    act = Some(Act::Put(key.into(), Spot::Edge(side)));
                }
            }
        });
        ui.menu_button(say::<K>(t!("добавить вкладку")), |ui| {
            for (other, _) in K::PANELS.iter().filter(|p| p.0 != key) {
                if ui.button(K::title(other)).clicked() {
                    act = Some(Act::Put((*other).into(), Spot::Tab { beside: key.into(), index: usize::MAX }));
                }
            }
        });
        ui.separator();
        if ui.button(say::<K>(t!("закрыть панель"))).clicked() {
            act = Some(Act::Close(key.into()));
        }
    });
    ui.separator();
    ui.checkbox(locked, say::<K>(t!("закрепить панели")));
    if act.is_some() {
        ui.close();
    }
    act
}

/// Что показать, когда закрыто всё: список панелей, любую можно открыть.
pub fn empty<K: Kit>(ui: &mut Ui) -> Option<Act> {
    ui.weak(t!("Все панели закрыты."));
    ui.add_space(6.0);
    let picked = K::PANELS.iter().find(|(key, _)| ui.button(K::title(key)).clicked());
    picked.map(|(key, _)| Act::Put((*key).into(), Spot::Edge(Side::Left)))
}

/// Вопрос о макете, на который должен ответить человек.
#[derive(Clone, Debug, PartialEq)]
pub enum Question {
    /// Набранное имя и макет, который переименовывают; без него сохраняют новый.
    Name(String, Option<String>),
    Delete(String),
}

/// Кнопка со списком макетов и тем, что с ними делают.
pub fn menu<K: Kit>(ui: &mut Ui, layouts: &mut Layouts<K>, state: &mut State) -> Option<Question> {
    let mut question = None;
    let name = format!("{}{}", layouts.title(&layouts.current), if layouts.is_moved() { " *" } else { "" });
    let response = ui.menu_button(say::<K>(&t!("макет: {}", name)), |ui| {
        ui.set_min_width(230.0);
        let mine: Vec<String> = layouts.own.iter().map(|o| o.name.clone()).collect();
        let mut pick = |ui: &mut Ui, key: &str| {
            if ui.selectable_label(layouts.current == key, layouts.title(key)).clicked() {
                layouts.current = key.into();
                state.calm();
                ui.close();
            }
        };
        K::READY.iter().for_each(|key| pick(ui, key));
        if !mine.is_empty() {
            ui.separator();
            mine.iter().for_each(|key| pick(ui, key));
        }
        ui.separator();
        let (is_own, moved, current) = (layouts.is_own(&layouts.current), layouts.is_moved(), layouts.current.clone());
        if ui.button(say::<K>(t!("сохранить как…"))).clicked() {
            question = Some(Question::Name(String::new(), None));
        }
        if is_own {
            if ui.add_enabled(moved, Button::new(say::<K>(t!("сохранить изменения")))).clicked() {
                layouts.save();
            }
            if ui.button(say::<K>(t!("переименовать…"))).clicked() {
                question = Some(Question::Name(current.clone(), Some(current.clone())));
            }
            if ui.button(say::<K>(t!("удалить макет…"))).clicked() {
                question = Some(Question::Delete(current));
            }
        }
        if ui.add_enabled(moved, Button::new(say::<K>(t!("вернуть как было")))).clicked() {
            layouts.reset();
        }
        ui.separator();
        ui.menu_button(say::<K>(t!("панели")), |ui| {
            let dock = layouts.now();
            for (key, _) in K::PANELS {
                let mut on = dock.has(key);
                if ui.checkbox(&mut on, K::title(key)).changed() {
                    let act = if on { Act::Put((*key).into(), K::home(&dock, key)) } else { Act::Close((*key).into()) };
                    layouts.act(&act, state, ui.ctx().content_rect());
                }
            }
        });
        ui.checkbox(&mut layouts.locked, say::<K>(t!("закрепить панели")));
    });
    response.response.on_hover_text(t!("Панели перетаскивают за вкладки: к краям других панелей, вкладкой к ним или мимо окна."));
    question
}

/// Заголовок окна с вопросом.
pub fn heading<K: Kit>(question: &Question) -> String {
    say::<K>(match question {
        Question::Name(_, None) => t!("новый макет"),
        Question::Name(_, Some(_)) => t!("переименовать макет"),
        Question::Delete(_) => t!("удалить макет"),
    })
}

/// Содержимое окна с вопросом. Возвращает, остаётся ли оно открытым.
pub fn ask<K: Kit>(ui: &mut Ui, layouts: &mut Layouts<K>, question: &mut Question) -> bool {
    let buttons = |ui: &mut Ui, labels: [&str; 2]| {
        ui.add_space(6.0);
        let row =
            ui.horizontal(|ui| labels.iter().position(|l| ui.add(Button::new(say::<K>(l)).min_size(egui::vec2(72.0, 0.0))).clicked()));
        row.inner
    };
    match question {
        Question::Name(name, old) => {
            ui.label(say::<K>(t!("название макета")));
            let field = ui.add(egui::TextEdit::singleline(name).desired_width(260.0).char_limit(40));
            field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, t!("название макета")));
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if !field.has_focus() && !entered {
                field.request_focus();
            }
            let taken = Layouts::<K>::clean(name).is_some_and(|n| layouts.is_own(&n) && old.as_ref() != Some(&n));
            if taken {
                ui.weak(if old.is_some() {
                    t!("Такой макет уже есть.")
                } else {
                    t!("Такой макет уже есть: он будет заменён.")
                });
            }
            match buttons(ui, [t!("сохранить"), t!("отмена")]) {
                None if !entered => return true,
                Some(1) => {}
                _ => match old {
                    _ if Layouts::<K>::clean(name).is_none() || taken && old.is_some() => return true,
                    Some(old) => layouts.rename(old, name),
                    None => layouts.save_as(name),
                },
            }
            false
        }
        Question::Delete(name) => {
            ui.label(t!("Удалить макет «{}»?", name));
            match buttons(ui, [t!("удалить"), t!("отмена")]) {
                Some(0) => layouts.delete(name),
                Some(_) => {}
                None => return true,
            }
            false
        }
    }
}

/// Готовые макеты состоят только из известных панелей и не ломаются при чтении. Для тестов программ.
pub fn check<K: Kit>() {
    let known: Vec<&str> = K::PANELS.iter().map(|p| p.0).collect();
    for key in K::READY {
        let mut dock = K::build(key);
        let before = dock.clone();
        dock.mend(&known);
        assert_eq!(dock, before, "{key}");
        assert!(dock.has(K::MAIN[0]), "{key}");
    }
}

/// Одиночная группа — чтобы макеты читались короче.
pub fn one(key: &str) -> dock::Node {
    dock::tabs([key])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock::{row, tabs};

    #[derive(Clone, Debug, Default, PartialEq)]
    struct Sample;

    impl Kit for Sample {
        const PANELS: &'static [(&'static str, Icon)] = &[("view", Icon::Cube), ("list", Icon::Tree), ("curve", Icon::Knife)];
        const MAIN: &'static [&'static str] = &["view"];
        const READY: &'static [&'static str] = &["#main", "#watch"];
        const CAPITAL: bool = true;
        fn title(_: &str) -> &'static str {
            "панель"
        }
        fn layout_title(_: &str) -> &'static str {
            "макет"
        }
        fn build(layout: &str) -> Dock {
            Dock::new(if layout == "#watch" { one("view") } else { row([(200.0, tabs(["list", "curve"])), (600.0, one("view"))]) })
        }
        fn home(_: &Dock, _: &str) -> Spot {
            Spot::Edge(Side::Left)
        }
        fn window(_: &str) -> [f32; 2] {
            [400.0, 300.0]
        }
    }

    #[test]
    fn own_layouts_are_saved_renamed_and_deleted() {
        check::<Sample>();
        let mut l = Layouts::<Sample>::default();
        let mut dock = l.now();
        dock.close("curve");
        l.set(dock.clone());
        assert!(l.is_moved());
        l.save_as("  #мой ");
        assert_eq!((l.current.as_str(), l.is_moved(), l.now() == dock), ("мой", false, true));
        l.current = "#main".into();
        assert!(l.now().has("curve"), "готовый макет вернулся к своему виду");
        l.current = "мой".into();
        dock.close("list");
        l.set(dock.clone());
        l.rename("мой", "другой");
        assert_eq!((l.current.as_str(), l.is_moved(), l.now() == dock), ("другой", true, true));
        l.save();
        assert!(!l.is_moved() && l.now() == dock);
        l.set(dock);
        assert!(!l.is_moved(), "то же расположение правкой не считается");
        l.delete("другой");
        assert_eq!(l, Layouts::default());
    }

    #[test]
    fn a_closed_panel_opens_at_home_and_an_open_one_comes_forward() {
        let (mut l, mut state, room) =
            (Layouts::<Sample>::default(), State::default(), egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0)));
        l.open("curve", &mut state, room);
        let shown = |l: &Layouts<Sample>| serde_json::to_string(&l.now()).unwrap();
        assert!(shown(&l).contains(r#""active":1"#), "{}", shown(&l));
        l.current = "#watch".into();
        assert!(!l.has("list"));
        l.open("list", &mut state, room);
        assert!(l.has("list") && l.is_moved());
    }

    #[test]
    fn spoiled_layouts_become_usual() {
        #[derive(Deserialize)]
        struct Holder {
            #[serde(deserialize_with = "Layouts::<Sample>::read")]
            layouts: Layouts<Sample>,
        }
        for bad in ["5", r#"{"own":[{"name":7}]}"#, r##"{"current":"нет такого"}"##] {
            let got: Holder = serde_json::from_str(&format!(r#"{{"layouts":{bad}}}"#)).unwrap();
            assert_eq!(got.layouts, Layouts::default(), "{bad}");
        }
    }

    #[test]
    fn menus_speak_as_the_program_does() {
        assert_eq!(say::<Sample>("ёлка: №1"), "Ёлка: №1");
    }
}
