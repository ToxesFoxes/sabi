//! Макеты нового вида: готовые и свои расположения панелей.

use sabi_ui::dock::{Dock, Side, Spot, column, row, tabs};
use sabi_ui::icons::Icon;
use sabi_ui::layouts::Kit;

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

/// Панели и готовые макеты Sabi Dance.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dance;

pub type Layouts = sabi_ui::layouts::Layouts<Dance>;

impl Kit for Dance {
    const PANELS: &'static [(&'static str, Icon)] = &PANELS;
    const MAIN: &'static [&'static str] = &MAIN;
    const READY: &'static [&'static str] = &READY;
    const CAPITAL: bool = false;

    fn title(panel: &str) -> &'static str {
        title(panel)
    }

    fn layout_title(layout: &str) -> &'static str {
        match layout {
            "#pose" => t!("позы и лицо"),
            "#camera" => t!("камера и свет"),
            "#keys" => t!("ключи и кривые"),
            "#watch" => t!("просмотр"),
            _ => t!("обычный"),
        }
    }

    fn build(layout: &str) -> Dock {
        ready(layout)
    }

    /// Вкладкой к похожей панели, а без неё — к своему краю.
    fn home(dock: &Dock, panel: &str) -> Spot {
        const SIDE: [&str; 8] = ["properties", "bone", "face", "model", "camera", "light", "shadow", "accessory"];
        let (kin, side): (&[&str], _) = match panel {
            "scene" => (&[], Side::Left),
            "view" => (&[], Side::Right),
            "timeline" | "curve" | "playback" => (&[], Side::Bottom),
            _ => (&SIDE, Side::Right),
        };
        match kin.iter().find(|k| dock.has(k) && !dock.is_floating(k)) {
            Some(beside) => Spot::Tab { beside: (*beside).into(), index: usize::MAX },
            None => Spot::Edge(side),
        }
    }

    fn window(panel: &str) -> [f32; 2] {
        if panel == "view" { [960.0, 570.0] } else { [420.0, 480.0] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn layouts_live_in_the_settings_and_spoil_nothing() {
        sabi_ui::layouts::check::<Dance>();
        let read = |layouts: &str| serde_json::from_str::<Settings>(&format!(r#"{{"language":"ja","layouts":{layouts}}}"#)).unwrap();
        assert_eq!((read("5").language.as_str(), &read("5").layouts), ("ja", &Layouts::default()));
        let mut own = Settings::default();
        own.layouts.save_as("мой");
        let text = serde_json::to_string(&own).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), own);
    }
}
