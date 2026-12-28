//! Панели нового вида: стоят так, как их расставил человек.

use sabi_ui::dock::{self, Act, Host, Side, Spot, Whereabouts};
use sabi_ui::layouts::{self as shared, Kit};

use super::*;
use crate::icons::Icon;
use crate::layouts::Editor;
use crate::settings::Module;

struct Panels<'a> {
    app: &'a mut App,
}

impl Host for Panels<'_> {
    fn title(&self, key: &str) -> String {
        Editor::title(key).into()
    }

    fn icon(&self, key: &str) -> Icon {
        Editor::PANELS.iter().find(|p| p.0 == key).map_or(Icon::Frame, |p| p.1)
    }

    fn margin(&self, key: &str) -> f32 {
        if key == "view" { 0.0 } else { 8.0 }
    }

    fn show(&mut self, ui: &mut egui::Ui, key: &str) {
        let app = &mut *self.app;
        match key {
            "view" => {
                app.settle(ui.ctx());
                app.viewport_ui(ui);
            }
            // Разделы и свои списки длиннее низкой панели: они прокручиваются.
            "sections" => {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| app.sections(ui));
            }
            "list" => app.section_list(ui),
            "properties" => app.inspector(ui),
            "uv" => match &mut app.model {
                Some(model) => crate::uv_editor::contents(ui, model, &mut app.uv),
                None => drop(ui.weak(t!("Модель не открыта"))),
            },
            "history" if app.model.is_some() => app.timeline_body(ui),
            "history" => drop(ui.weak(t!("Модель не открыта"))),
            key => match Tab::from_arg(key) {
                Some(Tab::SoftBodies) if !app.settings.has(Module::Physics) => {
                    drop(ui.weak(t!("Эта часть программы выключена в настройках.")))
                }
                Some(tab) => app.pinned(ui, tab),
                None => {}
            },
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui, key: &str, place: &Whereabouts<'_>) -> Option<Act> {
        shared::panel_menu::<Editor>(ui, &mut self.app.settings.layouts.locked, key, place)
    }

    fn empty(&mut self, ui: &mut egui::Ui) -> Option<Act> {
        shared::empty::<Editor>(ui)
    }

    fn window(&mut self, ctx: &egui::Context) {
        self.app.take_input(ctx);
        // Отмена могла укоротить списки.
        if let Some(model) = &mut self.app.model {
            model.reconcile();
        }
    }
}

impl App {
    /// Показаны панели, а не прежний вид и не один 3D-вид.
    pub(super) fn docked(&self) -> bool {
        !self.legacy() && !self.bare
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub(super) fn panels(&mut self, ui: &mut egui::Ui) {
        let mut state = std::mem::take(&mut self.dock);
        let mut dock = self.settings.layouts.now();
        let options = dock::Options { main: Editor::MAIN, locked: self.settings.layouts.locked, app: APP_NAME };
        if dock::show(ui, &mut dock, &mut state, &options, &mut Panels { app: self }) {
            self.settings.layouts.set(dock);
        }
        self.dock = state;
    }

    /// Список со своей панелью: стоит открытым, каким бы разделом ни занимались. Щелчок в нём делает его главным.
    fn pinned(&mut self, ui: &mut egui::Ui, tab: Tab) {
        let here = ui.rect_contains_pointer(ui.max_rect()) && ui.input(|i| i.pointer.primary_pressed());
        if here {
            let list = tab.list().filter(|_| self.tab != tab);
            self.entered = list.zip(self.model.as_ref()).map(|(list, m)| (tab, m.selection.get(list).clone()));
            if self.tab != tab && self.model.is_some() {
                self.go_to(tab);
            }
        }
        let current = std::mem::replace(&mut self.tab, tab);
        let own = self.pinned_filters.remove(&tab).unwrap_or_default();
        let filter = std::mem::replace(&mut self.filter, own);
        // Прокрутить к выбранному и выбрать всё просят тот список, которым заняты.
        let asked = (current != tab).then(|| (std::mem::take(&mut self.reveal), std::mem::take(&mut self.select_all)));
        self.side_panel(ui);
        // Щелчок по уже выбранной строке соседнего списка — переход в него, а не снятие выбора.
        if let (Some((entered, before)), Some(list), Some(model)) = (&self.entered, tab.list(), &mut self.model)
            && *entered == tab
            && before.primary().is_some()
            && model.selection.get(list).primary().is_none()
        {
            *model.selection.of(list) = before.clone();
        }
        if !ui.input(|i| i.pointer.any_down()) {
            self.entered = None;
        }
        if let Some((reveal, all)) = asked {
            self.reveal |= reveal;
            self.select_all |= all;
        }
        self.pinned_filters.insert(tab, std::mem::replace(&mut self.filter, filter));
        // Замечание могло увести к объекту: тогда раздел уже другой.
        if self.tab == tab {
            self.tab = current;
        }
    }

    /// Открыта ли панель в новом виде.
    pub(super) fn has_panel(&self, key: &str) -> bool {
        self.docked() && self.settings.layouts.has(key)
    }

    /// Вывести открытую панель вперёд. `false` — такой панели сейчас нет, и содержимому нужно своё окно.
    pub(super) fn show_panel(&mut self, key: &str) -> bool {
        let has = self.has_panel(key);
        if has {
            self.settings.layouts.open(key, &mut self.dock, self.view_area);
        }
        has
    }

    /// Вынести 3D-вид в своё окно или вернуть его в главное.
    pub(super) fn view_apart(&mut self, apart: bool) {
        let layouts = &mut self.settings.layouts;
        let spot = if apart { Spot::Window { place: None, size: Editor::window("view") } } else { Spot::Edge(Side::Right) };
        layouts.act(&Act::Put("view".into(), spot), &mut self.dock, self.view_area);
    }

    pub(super) fn layout_menu(&mut self, ui: &mut egui::Ui) {
        if let Some(question) = shared::menu(ui, &mut self.settings.layouts, &mut self.dock) {
            self.layout_question = Some(question);
        }
    }

    /// Имя макета или вопрос о его удалении.
    pub(super) fn layout_window(&mut self, ctx: &egui::Context) {
        let Some(mut question) = self.layout_question.take() else { return };
        let mut open = true;
        let window = egui::Window::new(shared::heading::<Editor>(&question)).id(egui::Id::unique("вопрос о макете"));
        let shown =
            window.open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                shared::ask(ui, &mut self.settings.layouts, &mut question) && !ui.input(|i| i.key_pressed(egui::Key::Escape))
            });
        if open && shown.and_then(|s| s.inner).unwrap_or(false) {
            self.layout_question = Some(question);
        }
    }

    /// Записать макеты, когда их перестали двигать.
    pub(super) fn keep_layouts(&mut self, ctx: &egui::Context) {
        if self.settings.layouts != self.written_layouts && !ctx.input(|i| i.pointer.any_down()) {
            self.written_layouts = self.settings.layouts.clone();
            self.store_settings();
        }
    }
}
