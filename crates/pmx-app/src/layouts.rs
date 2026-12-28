//! Панели нового вида и готовые макеты из них.

use sabi_ui::dock::{Dock, Side, Spot, column, row, tabs};
use sabi_ui::icons::Icon;
use sabi_ui::layouts::{Kit, one};

/// Панели и готовые макеты редактора.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Editor;

pub type Layouts = sabi_ui::layouts::Layouts<Editor>;

/// Списки, которые можно держать открытыми рядом: у каждого своя панель.
pub const LISTS: [&str; 12] =
    ["info", "materials", "textures", "vertices", "faces", "bones", "morphs", "frames", "bodies", "joints", "soft", "check"];

impl Kit for Editor {
    const PANELS: &'static [(&'static str, Icon)] = &[
        ("sections", Icon::Tree),
        ("list", Icon::Sets),
        ("view", Icon::Cube),
        ("properties", Icon::Params),
        ("uv", Icon::Unwrap),
        ("history", Icon::History),
        ("info", Icon::Text),
        ("materials", Icon::Brush),
        ("textures", Icon::Texture),
        ("vertices", Icon::Vertex),
        ("faces", Icon::Triangle),
        ("bones", Icon::Bone),
        ("morphs", Icon::Face),
        ("frames", Icon::Quad),
        ("bodies", Icon::Body),
        ("joints", Icon::Joint),
        ("soft", Icon::Wire),
        ("check", Icon::Check),
    ];
    const MAIN: &'static [&'static str] = &["view", "uv"];
    const READY: &'static [&'static str] = &["#main", "#bones", "#mesh", "#morphs", "#watch"];
    const CAPITAL: bool = true;

    fn title(panel: &str) -> &'static str {
        match panel {
            "sections" => t!("Разделы"),
            "list" => t!("Список раздела"),
            "view" => t!("3D-вид"),
            "properties" => t!("Свойства"),
            "uv" => t!("Развёртка UV"),
            "history" => t!("История изменений"),
            "info" => t!("О модели"),
            "materials" => t!("Все материалы"),
            "textures" => t!("Все текстуры"),
            "vertices" => t!("Работа с вершинами"),
            "faces" => t!("Работа с гранями"),
            "bones" => t!("Все кости"),
            "morphs" => t!("Все морфы"),
            "frames" => t!("Все рамки"),
            "bodies" => t!("Все тела"),
            "joints" => t!("Все соединения"),
            "soft" => t!("Все мягкие тела"),
            _ => t!("Замечания"),
        }
    }

    fn layout_title(layout: &str) -> &'static str {
        match layout {
            "#bones" => t!("Кости и физика"),
            "#mesh" => t!("Сетка и развёртка"),
            "#morphs" => t!("Морфы и материалы"),
            "#watch" => t!("Просмотр"),
            _ => t!("Обычный"),
        }
    }

    fn build(layout: &str) -> Dock {
        Dock::new(match layout {
            "#bones" => row([
                (300.0, column([(460.0, one("bones")), (330.0, tabs(["bodies", "joints", "frames"]))])),
                (870.0, one("view")),
                (340.0, tabs(["properties", "check"])),
            ]),
            "#mesh" => row([
                (300.0, column([(420.0, tabs(["vertices", "faces"])), (370.0, one("materials"))])),
                (600.0, one("view")),
                (600.0, one("uv")),
            ]),
            "#morphs" => row([
                (300.0, column([(460.0, one("morphs")), (330.0, tabs(["materials", "textures"]))])),
                (870.0, one("view")),
                (340.0, one("properties")),
            ]),
            "#watch" => one("view"),
            _ => row([(300.0, column([(338.0, one("sections")), (450.0, one("list"))])), (870.0, one("view")), (340.0, one("properties"))]),
        })
    }

    /// Списки встают вкладками к спискам, остальное — к свойствам, а без них — к своему краю.
    fn home(dock: &Dock, panel: &str) -> Spot {
        let side: Vec<&str> = ["list"].into_iter().chain(LISTS).collect();
        let (kin, edge): (&[&str], _) = match panel {
            "uv" if dock.has("view") && !dock.is_floating("view") => {
                return Spot::Beside { beside: "view".into(), side: Side::Right };
            }
            "view" | "uv" => (&[], Side::Right),
            "sections" => (&[], Side::Left),
            "properties" | "history" => (&["properties", "history"], Side::Right),
            _ => (&side, Side::Left),
        };
        match kin.iter().find(|k| dock.has(k) && !dock.is_floating(k)) {
            Some(beside) => Spot::Tab { beside: (*beside).into(), index: usize::MAX },
            None => Spot::Edge(edge),
        }
    }

    fn window(panel: &str) -> [f32; 2] {
        match panel {
            "view" => [960.0, 720.0],
            "uv" => [660.0, 680.0],
            _ => [360.0, 560.0],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn layouts_live_in_the_settings_and_spoil_nothing() {
        sabi_ui::layouts::check::<Editor>();
        let read = |layouts: &str| serde_json::from_str::<Settings>(&format!(r#"{{"language":"ja","layouts":{layouts}}}"#)).unwrap();
        assert_eq!((read("5").language.as_str(), &read("5").layouts), ("ja", &Layouts::default()));
        let mut own = Settings::default();
        own.layouts.save_as("мой");
        assert_eq!(serde_json::from_str::<Settings>(&serde_json::to_string(&own).unwrap()).unwrap(), own);
    }
}
