//! Макеты нового вида: готовые и свои расположения панелей.

use std::collections::BTreeMap;

use sabi_ui::dock::{Dock, column, row, tabs};
use sabi_ui::icons::Icon;
use serde::{Deserialize, Serialize};

/// Все панели: ключ, название и значок. Ключ записан в настройках, его не меняют.
pub const PANELS: [(&str, Icon); 13] = [
    ("scene", Icon::Tree),
    ("view", Icon::Film),
    ("properties", Icon::Params),
    ("timeline", Icon::Keys),
    ("curve", Icon::Knife),
    ("playback", Icon::Play),
    ("bone", Icon::Bone),
    ("face", Icon::Face),
    ("model", Icon::Pose),
    ("camera", Icon::Camera),
    ("light", Icon::Sun),
    ("shadow", Icon::Shadow),
    ("accessory", Icon::Cube),
];

/// Кому достаётся свободное место: сначала картинке, без неё — шкале.
pub const MAIN: [&str; 2] = ["view", "timeline"];

pub fn title(key: &str) -> &'static str {
    match key {
        "scene" => t!("сцена"),
        "view" => t!("картинка"),
        "properties" => t!("свойства"),
        "timeline" => t!("шкала кадров"),
        "curve" => t!("кривые"),
        "playback" => t!("воспроизведение"),
        "bone" => t!("кость"),
        "face" => t!("лицо"),
        "model" => t!("модель"),
        "camera" => t!("камера"),
        "light" => t!("свет"),
        "shadow" => t!("тени"),
        _ => t!("аксессуар"),
    }
}

/// Готовые макеты. Решётка отличает их от своих: в своих именах её в начале нет.
pub const READY: [&str; 5] = ["#main", "#pose", "#camera", "#keys", "#watch"];

fn ready(key: &str) -> Dock {
    let time = |wide| row([(1000.0, tabs(["timeline"])), (wide, tabs(["curve"]))]);
    Dock::new(match key {
        "#pose" => column([
            (
                600.0,
                row([
                    (230.0, tabs(["scene", "model"])),
                    (900.0, tabs(["view"])),
                    (320.0, column([(230.0, tabs(["bone"])), (400.0, tabs(["face"]))])),
                ]),
            ),
            (240.0, time(200.0)),
        ]),
        "#camera" => column([
            (
                600.0,
                row([
                    (230.0, tabs(["scene", "accessory"])),
                    (900.0, tabs(["view"])),
                    (320.0, column([(320.0, tabs(["camera"])), (220.0, tabs(["light", "shadow"]))])),
                ]),
            ),
            (240.0, time(200.0)),
        ]),
        "#keys" => column([(420.0, row([(900.0, tabs(["view"])), (320.0, tabs(["properties", "scene"]))])), (430.0, time(370.0))]),
        "#watch" => column([(800.0, tabs(["view"])), (70.0, tabs(["playback"]))]),
        _ => {
            column([(600.0, row([(230.0, tabs(["scene"])), (900.0, tabs(["view"])), (320.0, tabs(["properties"]))])), (290.0, time(200.0))])
        }
    })
}

/// Свой макет, каким его сохранили.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Own {
    pub name: String,
    pub dock: Dock,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layouts {
    pub current: String,
    pub own: Vec<Own>,
    /// Макеты, где панели с тех пор двигали: как они стоят сейчас.
    pub moved: BTreeMap<String, Dock>,
    /// Панели закреплены: их нельзя сдвинуть случайно.
    pub locked: bool,
}

impl Default for Layouts {
    fn default() -> Self {
        Self { current: READY[0].into(), own: Vec::new(), moved: BTreeMap::new(), locked: false }
    }
}

impl Layouts {
    /// Макеты из файла настроек; испорченные не должны утянуть за собой остальные настройки.
    pub fn read<'de, D: serde::Deserializer<'de>>(source: D) -> Result<Self, D::Error> {
        let mut read: Self = serde_json::from_value(serde_json::Value::deserialize(source)?).unwrap_or_default();
        let known = PANELS.map(|p| p.0);
        read.own.iter_mut().map(|o| &mut o.dock).chain(read.moved.values_mut()).for_each(|dock| dock.mend(&known));
        if !read.exists(&read.current) {
            read.current = READY[0].into();
        }
        Ok(read)
    }

    pub fn exists(&self, key: &str) -> bool {
        READY.contains(&key) || self.is_own(key)
    }

    pub fn is_own(&self, key: &str) -> bool {
        self.own.iter().any(|o| o.name == key)
    }

    pub fn title(&self, key: &str) -> String {
        match key {
            "#main" => t!("обычный").into(),
            "#pose" => t!("позы и лицо").into(),
            "#camera" => t!("камера и свет").into(),
            "#keys" => t!("ключи и кривые").into(),
            "#watch" => t!("просмотр").into(),
            own => own.into(),
        }
    }

    fn saved(&self, key: &str) -> Dock {
        self.own.iter().find(|o| o.name == key).map_or_else(|| ready(key), |o| o.dock.clone())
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
            self.current = READY[0].into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn ready_layouts_hold_known_panels_only() {
        for key in READY {
            let mut dock = ready(key);
            let before = dock.clone();
            dock.mend(&PANELS.map(|p| p.0));
            assert_eq!(dock, before, "{key}");
            assert!(dock.has("view"), "{key}");
        }
    }

    #[test]
    fn own_layouts_are_saved_renamed_and_deleted() {
        let mut l = Layouts::default();
        let mut dock = l.now();
        dock.close("curve");
        l.set(dock.clone());
        assert!(l.is_moved());
        l.save_as("  #мой ");
        assert_eq!((l.current.as_str(), l.is_moved(), l.now() == dock), ("мой", false, true));
        l.current = "#main".into();
        assert!(l.now().has("curve"), "готовый макет вернулся к своему виду");
        l.current = "мой".into();
        dock.close("scene");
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
    fn spoiled_layouts_leave_the_other_settings_alone() {
        let read = |layouts: &str| serde_json::from_str::<Settings>(&format!(r#"{{"language":"ja","layouts":{layouts}}}"#)).unwrap();
        for bad in ["5", r#"{"own":[{"name":7}]}"#, r##"{"current":"нет такого"}"##] {
            let got = read(bad);
            assert_eq!((got.language.as_str(), &got.layouts), ("ja", &Layouts::default()), "{bad}");
        }
        let mut own = Settings::default();
        own.layouts.save_as("мой");
        let text = serde_json::to_string(&own).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), own);
    }
}
