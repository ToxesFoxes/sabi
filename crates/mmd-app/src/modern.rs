//! Новый вид: панели, которые стоят так, как их расставил человек.

use eframe::egui::{
    self, Align, Align2, Button, CollapsingHeader, Color32, ComboBox, DragValue, FontId, Frame, Layout, Margin, Panel as Bar, Rect,
    RichText, Sense, Slider, Stroke, Ui, vec2,
};
use mmd_scene::{BoneRef, Channel, Panel, Target};
use sabi_ui::dock::{self, Act, Dock, Host, Spot, Whereabouts};
use sabi_ui::icons::{self, Icon};

use crate::app::App;
use crate::command::Command as C;
use crate::curve;
use crate::dialogs::Dialog;
use crate::i18n::shown;
use crate::layouts;
use crate::theme::accent;
use crate::timeline::{self, Look};

pub fn show(app: &mut App, ui: &mut Ui) {
    let panel = ui.visuals().panel_fill;
    let tight = Frame::NONE.fill(panel).inner_margin(Margin::symmetric(8, 4));
    Bar::top("меню").frame(tight).show(ui, |ui| crate::legacy::menu(app, ui));
    Bar::top("инструменты").frame(tight).show(ui, |ui| toolbar(app, ui));
    Bar::bottom("строка состояния").frame(tight).show(ui, |ui| status(app, ui));
    egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| panels(app, ui));
}

// ─────────────── панели ───────────────

fn panels(app: &mut App, ui: &mut Ui) {
    let mut state = std::mem::take(&mut app.dock);
    let mut dock = app.settings.layouts.now();
    let options = dock::Options { main: &layouts::MAIN, locked: app.settings.layouts.locked, app: crate::app::APP_NAME };
    let changed = dock::show(ui, &mut dock, &mut state, &options, &mut Panels { app });
    if changed {
        app.settings.layouts.set(dock);
    }
    app.dock = state;
}

struct Panels<'a> {
    app: &'a mut App,
}

impl Host for Panels<'_> {
    fn title(&self, key: &str) -> String {
        layouts::title(key).into()
    }

    fn icon(&self, key: &str) -> Icon {
        layouts::PANELS.iter().find(|p| p.0 == key).map_or(Icon::Frame, |p| p.1)
    }

    fn margin(&self, key: &str) -> f32 {
        if key == "view" { 0.0 } else { 8.0 }
    }

    fn show(&mut self, ui: &mut Ui, key: &str) {
        let app = &mut *self.app;
        let on_model = matches!(app.studio.target, Target::Model(_));
        match key {
            "view" => {
                let area = ui.max_rect();
                ui.painter().rect_filled(area, 0.0, ui.visuals().extreme_bg_color);
                let picture = crate::view::fit(area.shrink(4.0), app.studio.project.settings.size);
                crate::view::show(app, ui, picture, 0);
            }
            "scene" => scene(app, ui),
            "timeline" => time(app, ui),
            "curve" => curves(app, ui),
            "playback" => transport(app, ui),
            "properties" => scrolled(ui, |ui| if on_model { model(app, ui) } else { stage(app, ui) }),
            "bone" | "face" | "model" if !on_model => {
                ui.weak(t!("Выберите модель в списке сцены."));
            }
            "bone" => scrolled(ui, |ui| bone(app, ui)),
            "face" => scrolled(ui, |ui| face(app, ui)),
            "model" => scrolled(ui, |ui| body(app, ui)),
            "camera" => scrolled(ui, |ui| camera(app, ui)),
            "light" => scrolled(ui, |ui| light(app, ui)),
            "shadow" => scrolled(ui, |ui| shadow(app, ui)),
            _ if app.studio.accessory.is_none() => {
                ui.weak(t!("Выберите аксессуар в списке сцены."));
            }
            _ => scrolled(ui, |ui| accessory(app, ui)),
        }
    }

    fn menu(&mut self, ui: &mut Ui, key: &str, place: &Whereabouts<'_>) -> Option<Act> {
        let mut act = None;
        ui.set_min_width(200.0);
        let locked = &mut self.app.settings.layouts.locked;
        if !place.floating {
            let text = if place.expanded { t!("вернуть размер") } else { t!("развернуть") };
            if ui.button(text).on_hover_text(t!("То же — двойной щелчок по вкладке.")).clicked() {
                act = Some(Act::Expand(key.into()));
            }
        }
        ui.add_enabled_ui(!*locked, |ui| {
            if place.floating {
                if ui.button(t!("вернуть в главное окно")).clicked() {
                    act = Some(Act::Put(key.into(), Spot::Edge(dock::Side::Right)));
                }
            } else if ui.button(t!("в отдельное окно")).clicked() {
                let size = if key == "view" { [960.0, 570.0] } else { [420.0, 480.0] };
                act = Some(Act::Put(key.into(), Spot::Window { place: None, size }));
            }
            ui.menu_button(t!("к краю окна"), |ui| {
                for (text, side) in [
                    (t!("слева"), dock::Side::Left),
                    (t!("справа"), dock::Side::Right),
                    (t!("сверху"), dock::Side::Top),
                    (t!("снизу"), dock::Side::Bottom),
                ] {
                    if ui.button(text).clicked() {
                        act = Some(Act::Put(key.into(), Spot::Edge(side)));
                    }
                }
            });
            ui.menu_button(t!("добавить вкладку"), |ui| {
                for (other, _) in layouts::PANELS.iter().filter(|p| p.0 != key) {
                    if ui.button(layouts::title(other)).clicked() {
                        act = Some(Act::Put((*other).into(), Spot::Tab { beside: key.into(), index: usize::MAX }));
                    }
                }
            });
            ui.separator();
            if ui.button(t!("закрыть панель")).clicked() {
                act = Some(Act::Close(key.into()));
            }
        });
        ui.separator();
        ui.checkbox(locked, t!("закрепить панели"));
        if act.is_some() {
            ui.close();
        }
        act
    }

    fn empty(&mut self, ui: &mut Ui) -> Option<Act> {
        ui.weak(t!("Все панели закрыты."));
        ui.add_space(6.0);
        layouts::PANELS
            .iter()
            .find(|(key, _)| ui.button(layouts::title(key)).clicked())
            .map(|(key, _)| Act::Put((*key).into(), Spot::Edge(dock::Side::Left)))
    }

    fn window(&mut self, ctx: &egui::Context) {
        crate::app::leave_buttons(ctx);
        self.app.pressed_outside |= ctx.input(|i| i.pointer.any_down());
        self.app.drops(ctx);
        self.app.keys(ctx);
    }
}

fn scrolled(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        // Полоса прокрутки не должна ложиться на поля.
        Frame::NONE.inner_margin(Margin { right: 10, ..Margin::ZERO }).show(ui, add);
    });
}

/// Куда встаёт панель, открытая из списка: вкладкой к похожей, а без неё — к своему краю.
fn home(dock: &Dock, key: &str) -> Spot {
    const SIDE: [&str; 8] = ["properties", "bone", "face", "model", "camera", "light", "shadow", "accessory"];
    let (kin, side): (&[&str], _) = match key {
        "scene" => (&[], dock::Side::Left),
        "view" => (&[], dock::Side::Right),
        "timeline" | "curve" | "playback" => (&[], dock::Side::Bottom),
        _ => (&SIDE, dock::Side::Right),
    };
    match kin.iter().find(|k| dock.has(k) && !dock.is_floating(k)) {
        Some(beside) => Spot::Tab { beside: (*beside).into(), index: usize::MAX },
        None => Spot::Edge(side),
    }
}

/// Список макетов и то, что с ними делают.
fn layout_menu(app: &mut App, ui: &mut Ui) {
    let own = &app.settings.layouts;
    let name = format!("{}{}", own.title(&own.current), if own.is_moved() { " *" } else { "" });
    let response = ui.menu_button(t!("макет: {}", name), |ui| {
        ui.set_min_width(230.0);
        let layouts = &mut app.settings.layouts;
        let mine: Vec<String> = layouts.own.iter().map(|o| o.name.clone()).collect();
        let mut pick = |ui: &mut Ui, key: &str| {
            if ui.selectable_label(layouts.current == key, layouts.title(key)).clicked() {
                layouts.current = key.into();
                app.dock.calm();
                ui.close();
            }
        };
        layouts::READY.iter().for_each(|key| pick(ui, key));
        if !mine.is_empty() {
            ui.separator();
            mine.iter().for_each(|key| pick(ui, key));
        }
        ui.separator();
        let (is_own, moved, current) = (layouts.is_own(&layouts.current), layouts.is_moved(), layouts.current.clone());
        if ui.button(t!("сохранить как…")).clicked() {
            app.dialogs.push(Dialog::LayoutName(String::new(), None));
        }
        if is_own {
            if ui.add_enabled(moved, Button::new(t!("сохранить изменения"))).clicked() {
                layouts.save();
            }
            if ui.button(t!("переименовать…")).clicked() {
                app.dialogs.push(Dialog::LayoutName(current.clone(), Some(current.clone())));
            }
            if ui.button(t!("удалить макет…")).clicked() {
                app.dialogs.push(Dialog::DeleteLayout(current));
            }
        }
        if ui.add_enabled(moved, Button::new(t!("вернуть как было"))).clicked() {
            layouts.reset();
        }
        ui.separator();
        ui.menu_button(t!("панели"), |ui| {
            let mut dock = layouts.now();
            let room = app.dock.area().unwrap_or(ui.ctx().content_rect());
            for (key, _) in layouts::PANELS {
                let mut on = dock.has(key);
                if ui.checkbox(&mut on, layouts::title(key)).changed() {
                    let act = if on { Act::Put(key.into(), home(&dock, key)) } else { Act::Close(key.into()) };
                    dock.apply(&act, &mut app.dock, room, &layouts::MAIN);
                    layouts.set(dock.clone());
                }
            }
        });
        ui.checkbox(&mut layouts.locked, t!("закрепить панели"));
    });
    response.response.on_hover_text(t!("Панели перетаскивают за вкладки: к краям других панелей, вкладкой к ним или мимо окна."));
}

// ─────────────── мелочи ───────────────

/// Кнопка-значок, за которой стоит команда.
fn tool(app: &mut App, ui: &mut Ui, icon: Icon, command: C) {
    let (on, enabled) = (app.checked(command) == Some(true), app.enabled(command));
    let label = command.label();
    let hint = command.shortcut().map_or_else(|| label.to_owned(), |keys| format!("{label}   {}", ui.ctx().format_shortcut(&keys)));
    if icons::named_button(ui, enabled, on, icon, label, &hint).clicked() {
        app.run(command, &ui.ctx().clone());
    }
}

/// Главная кнопка раздела: записать ключ.
fn register(ui: &mut Ui, enabled: bool) -> bool {
    let (fill, wide) = (accent(ui), ui.available_width().min(150.0));
    let text = RichText::new(t!("записать ключ")).color(Color32::WHITE);
    ui.add_enabled(enabled, Button::new(text).fill(fill).min_size(vec2(wide, 26.0))).clicked()
}

fn section(ui: &mut Ui, title: &str, open: bool, add: impl FnOnce(&mut Ui)) {
    CollapsingHeader::new(RichText::new(title).strong()).id_salt(title).default_open(open).show_unindented(ui, |ui| {
        ui.add_space(2.0);
        add(ui);
        ui.add_space(6.0);
    });
}

/// Строка из трёх чисел по осям. Возвращает, изменилось ли что-то.
fn axes(ui: &mut Ui, name: &str, values: &mut [f32; 3], speed: f32, digits: usize) -> bool {
    let colors = [Color32::from_rgb(232, 92, 92), Color32::from_rgb(92, 190, 92), Color32::from_rgb(98, 142, 250)];
    ui.label(name);
    ui.horizontal(|ui| {
        let wide = ((ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 3.0).max(40.0);
        let mut changed = false;
        for ((value, color), axis) in values.iter_mut().zip(colors).zip(["X", "Y", "Z"]) {
            let drag = DragValue::new(value).speed(speed).fixed_decimals(digits).prefix(format!("{axis} ")).update_while_editing(false);
            let response = ui.add_sized([wide, 22.0], drag);
            ui.painter().vline(response.rect.left() + 1.5, response.rect.shrink(4.0).y_range(), Stroke::new(2.0, color));
            changed |= response.on_hover_text(format!("{name} {axis}")).changed();
        }
        changed
    })
    .inner
}

fn choice(ui: &mut Ui, id: &str, names: &[String], chosen: Option<usize>, wide: f32) -> Option<usize> {
    let mut picked = None;
    let text = chosen.and_then(|i| names.get(i)).cloned().unwrap_or_default();
    let list = ComboBox::from_id_salt(id).selected_text(text).width(wide).truncate();
    let response = list.show_ui(ui, |ui| {
        for (i, name) in names.iter().enumerate() {
            if ui.selectable_label(chosen == Some(i), name).clicked() {
                picked = Some(i);
            }
        }
    });
    response.response.on_hover_text(id);
    picked
}

fn has_key(app: &App, channel: Channel) -> bool {
    app.studio.lane(channel).is_some_and(|lane| lane.has(app.studio.at()).is_some())
}

// ─────────────── верх и низ ───────────────

fn toolbar(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for (icon, command) in [(Icon::New, C::New), (Icon::Open, C::Open), (Icon::Save, C::Save)] {
            tool(app, ui, icon, command);
        }
        ui.separator();
        for (icon, command) in [(Icon::Undo, C::Undo), (Icon::Redo, C::Redo)] {
            tool(app, ui, icon, command);
        }
        ui.separator();
        for (icon, command) in [
            (Icon::Point, C::ToolSelect),
            (Icon::Select, C::ToolBox),
            (Icon::Rotate, C::ToolRotate),
            (Icon::Move, C::ToolMove),
            (Icon::Axes, C::LocalAxes),
        ] {
            tool(app, ui, icon, command);
        }
        ui.separator();
        for (icon, command) in [(Icon::Copy, C::CopyPose), (Icon::Paste, C::PastePose), (Icon::Mirror, C::PastePoseReversed)] {
            tool(app, ui, icon, command);
        }
        ui.separator();
        for (icon, command) in [
            (Icon::Quad, C::Axes),
            (Icon::Shadow, C::SelfShadow),
            (Icon::Wire, C::Wireframe),
            (Icon::Body, C::Bodies),
            (Icon::Params, C::Information),
        ] {
            tool(app, ui, icon, command);
        }
        ui.separator();
        ui.menu_button(t!("вид"), |ui| {
            for command in [C::ViewFront, C::ViewBack, C::ViewLeft, C::ViewRight, C::ViewTop, C::ViewBottom, C::ViewCamera, C::FullScreen] {
                let button = Button::new(command.label());
                let button = match command.shortcut() {
                    Some(keys) => button.shortcut_text(ui.ctx().format_shortcut(&keys)),
                    None => button,
                };
                if ui.add_enabled(app.enabled(command), button).clicked() {
                    app.run(command, &ui.ctx().clone());
                    ui.close();
                }
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            tool(app, ui, Icon::Film, C::ExportVideo);
            tool(app, ui, Icon::Texture, C::ExportPicture);
            ui.separator();
            if ui.button(t!("вид как в MMD")).clicked() {
                app.run(C::LegacyView, &ui.ctx().clone());
            }
            layout_menu(app, ui);
        });
    });
}

fn status(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        let busy = app.job.as_ref().map(|j| t!("загружается: {}", j.title));
        if busy.is_some() {
            ui.spinner();
        }
        let fresh = app.notice.as_ref().filter(|(_, at)| at.elapsed().as_secs_f32() < 6.0);
        match busy.or_else(|| fresh.map(|(text, _)| text.clone())) {
            Some(text) => {
                ui.label(text);
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
            }
            None => {
                ui.weak(crate::dialogs::subject(app));
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let frame = app.studio.frame();
            ui.weak(t!("{} с", format!("{:.2}", frame / crate::sound::FPS)));
            ui.separator();
            let modes = [C::PhysicsOnOff, C::PhysicsAlways, C::PhysicsTrace, C::PhysicsNever];
            if let Some(mode) = modes.into_iter().find(|c| app.checked(*c) == Some(true)) {
                ui.menu_button(mode.label(), |ui| {
                    for command in modes {
                        if ui.selectable_label(command == mode, command.label()).clicked() {
                            app.run(command, &ui.ctx().clone());
                            ui.close();
                        }
                    }
                });
            }
        });
    });
}

// ─────────────── сцена ───────────────

/// Строка списка во всю ширину с кнопками справа.
fn line(ui: &mut Ui, chosen: bool, icon: Icon, name: &str, buttons: impl FnOnce(&mut Ui)) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, name));
    let fill = match (chosen, response.hovered()) {
        (true, _) => ui.visuals().selection.bg_fill,
        (_, true) => ui.visuals().widgets.hovered.weak_bg_fill,
        _ => Color32::TRANSPARENT,
    };
    ui.painter().rect_filled(rect, 5.0, fill);
    let color = if chosen { ui.visuals().selection.stroke.color } else { ui.visuals().text_color() };
    icons::paint(ui.painter(), Rect::from_center_size(rect.left_center() + vec2(15.0, 0.0), vec2(15.0, 15.0)), icon, color);
    let mut right =
        ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(4.0, 1.0))).layout(Layout::right_to_left(Align::Center)));
    right.spacing_mut().item_spacing.x = 2.0;
    buttons(&mut right);
    let room = Rect::from_min_max(rect.min + vec2(28.0, 0.0), egui::pos2(right.min_rect().left() - 4.0, rect.bottom()));
    let text = egui::WidgetText::from(name).into_galley(ui, Some(egui::TextWrapMode::Truncate), room.width(), egui::TextStyle::Body);
    let at = room.left_center() - vec2(0.0, text.size().y * 0.5);
    ui.painter().galley(at, text, color);
    response.on_hover_text(name).clicked()
}

fn title(app: &mut App, ui: &mut Ui, text: &str, add: C) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(text).strong());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| tool(app, ui, Icon::Add, add));
    });
}

fn scene(app: &mut App, ui: &mut Ui) {
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let on_stage = app.studio.target == Target::Stage;
        if line(ui, on_stage && app.timeline.stage_row < 4, Icon::Camera, t!("камера, свет, тени"), |_| {}) {
            app.studio.set_target(Target::Stage);
            app.timeline.home();
            app.timeline.stage_row = 0;
        }
        ui.add_space(8.0);
        title(app, ui, t!("модели"), C::LoadModel);
        let models: Vec<_> =
            app.studio.project.models.iter().map(|m| (m.id, shown(&m.name, &m.name_en).to_owned(), m.now.show.visible)).collect();
        if models.is_empty() {
            ui.weak(t!("Перетащите сюда файл .pmx или нажмите плюс."));
        }
        for (id, name, visible) in models {
            let target = Target::Model(id);
            let mut toggle = false;
            let clicked = line(ui, app.studio.target == target, Icon::Pose, &name, |ui| {
                let (icon, hint) = if visible { (Icon::Show, t!("скрыть")) } else { (Icon::Hide, t!("показать")) };
                toggle = icons::named_button(ui, true, false, icon, &format!("{hint}: {name}"), hint).clicked();
            });
            if toggle {
                app.studio.edit(|s| {
                    if let Some(m) = s.project.model_mut(id) {
                        m.now.show.visible = !visible;
                    }
                });
            } else if clicked && app.play.is_none() {
                app.studio.set_target(target);
                app.timeline.home();
            }
        }
        ui.add_space(8.0);
        title(app, ui, t!("аксессуары"), C::LoadAccessory);
        let list: Vec<_> = app.studio.project.accessories.iter().map(|a| (a.id, a.name.clone())).collect();
        for (id, name) in list {
            let chosen = on_stage && app.timeline.stage_row == 4 && app.studio.accessory == Some(id);
            if line(ui, chosen, Icon::Cube, &name, |_| {}) {
                app.studio.set_target(Target::Stage);
                app.studio.accessory = Some(id);
                app.timeline.home();
                app.timeline.stage_row = 4;
            }
        }
        ui.add_space(8.0);
        ui.label(RichText::new(t!("фон и звук")).strong());
        let set = &app.studio.project.settings;
        let rows = [
            (Icon::Texture, C::LoadBackPicture, set.picture.path.clone()),
            (Icon::Film, C::LoadBackVideo, set.video.path.clone()),
            (Icon::Sound, C::LoadSound, set.sound.clone()),
        ];
        for (icon, command, path) in rows {
            let name = path.map_or_else(|| format!("{}…", command.label()), |p| crate::files::name(&p));
            if line(ui, false, icon, &name, |_| {}) {
                app.run(command, &ui.ctx().clone());
            }
        }
    });
}

// ─────────────── свойства модели ───────────────

fn model(app: &mut App, ui: &mut Ui) {
    let Some(m) = app.studio.model() else { return };
    let name = shown(&m.name, &m.name_en).to_owned();
    ui.horizontal(|ui| {
        ui.add(egui::Label::new(RichText::new(name).heading()).truncate());
    });
    ui.add_space(4.0);
    section(ui, t!("кость"), true, |ui| bone(app, ui));
    section(ui, t!("лицо"), true, |ui| face(app, ui));
    section(ui, t!("модель"), true, |ui| body(app, ui));
}

fn bone(app: &mut App, ui: &mut Ui) {
    let Some(m) = app.studio.model() else { return };
    let (Some(now), Some(source)) = (m.now.bones.get(m.active).copied(), m.asset.pmx.bones.get(m.active)) else {
        ui.weak(t!("костей нет"));
        return;
    };
    let (active, count) = (m.active, m.selected_bones().count());
    let name = shown(&source.name, &source.name_en).to_owned();
    let (led, fresh) = (m.asset.physical[active], m.now.changed[active]);
    ui.horizontal(|ui| {
        let changed = if fresh { " •" } else { "" };
        ui.label(RichText::new(format!("{name}{changed}")).strong());
        if count > 1 {
            ui.weak(t!("выбрано: {}", count));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            tool(app, ui, Icon::Down, C::NextBone);
            tool(app, ui, Icon::Up, C::PreviousBone);
        });
    });
    let (mut place, mut angles) = (now.position.to_array(), mmd_scene::rotation_to_angles(now.rotation));
    let moved = axes(ui, t!("место"), &mut place, 0.05, 3);
    let turned = axes(ui, t!("угол"), &mut angles, 0.5, 1);
    if moved || turned {
        app.studio.edit_along(1, |s| {
            if let Some(m) = s.model_mut() {
                m.now.bones[active].position = place.into();
                if turned {
                    m.now.bones[active].rotation = mmd_scene::angles_to_rotation(angles);
                }
                m.now.changed[active] = true;
            }
        });
    }
    if led {
        let mut on = !now.physics_off;
        if ui.checkbox(&mut on, t!("кость ведёт физика")).changed() {
            app.studio.edit(|s| {
                if let Some(m) = s.model_mut() {
                    m.now.bones[active].physics_off = !on;
                    m.now.changed[active] = true;
                }
            });
            app.jump = true;
        }
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if register(ui, app.enabled(C::Register)) {
            app.run(C::Register, &ui.ctx().clone());
        }
        if ui.button(t!("сбросить")).clicked() {
            app.run(C::ResetBones, &ui.ctx().clone());
        }
    });
    ui.horizontal(|ui| {
        for (text, command) in [(t!("все кости"), C::SelectAllBones), (t!("незаписанные"), C::SelectChanged)] {
            if ui.button(text).on_hover_text(command.label()).clicked() {
                app.run(command, &ui.ctx().clone());
            }
        }
    });
}

fn face(app: &mut App, ui: &mut Ui) {
    let id = egui::Id::unique("поиск морфа");
    let mut wanted: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    ui.horizontal(|ui| {
        let field = egui::TextEdit::singleline(&mut wanted).hint_text(t!("найти морф")).desired_width(ui.available_width() - 110.0);
        if ui.add(field).changed() {
            ui.data_mut(|d| d.insert_temp(id, wanted.clone()));
        }
        if ui.button(t!("записать всё")).on_hover_text(C::RegisterMorphs.label()).clicked() {
            app.run(C::RegisterMorphs, &ui.ctx().clone());
        }
    });
    let wanted = wanted.to_lowercase();
    let mark = accent(ui);
    for (panel, title) in [(Panel::Eye, t!("глаза")), (Panel::Mouth, t!("рот")), (Panel::Brow, t!("брови")), (Panel::Other, t!("прочее"))]
    {
        let Some(m) = app.studio.model() else { return };
        let morphs = &m.asset.pmx.morphs;
        let list: Vec<(usize, String, f32)> = m.asset.panels[panel as usize]
            .iter()
            .filter(|i| wanted.is_empty() || [&morphs[**i].name, &morphs[**i].name_en].iter().any(|n| n.to_lowercase().contains(&wanted)))
            .map(|i| (*i, shown(&morphs[*i].name, &morphs[*i].name_en).to_owned(), m.now.morphs[*i]))
            .collect();
        if list.is_empty() {
            continue;
        }
        let head = CollapsingHeader::new(format!("{title}  {}", list.len())).id_salt(("морфы", panel as usize));
        head.default_open(panel == Panel::Eye).open((!wanted.is_empty()).then_some(true)).show_unindented(ui, |ui| {
            for (i, name, mut value) in list {
                let own = has_key(app, Channel::Morph(i));
                let rect = ui
                    .horizontal(|ui| {
                        let icon = icons::named_button(ui, true, own, Icon::Key, &format!("{}: {name}", t!("записать")), t!("записать"));
                        if icon.clicked() {
                            app.studio.edit(|s| s.register_morph(i));
                        }
                        let wide = ui.available_width();
                        let (rect, response) = ui.allocate_exact_size(vec2(wide * 0.36, 20.0), Sense::hover());
                        let wrap = Some(egui::TextWrapMode::Truncate);
                        let text = egui::WidgetText::from(&name).into_galley(ui, wrap, rect.width(), egui::TextStyle::Body);
                        ui.painter().galley(rect.left_center() - vec2(0.0, text.size().y * 0.5), text, ui.visuals().text_color());
                        response.on_hover_text(&name);
                        ui.spacing_mut().slider_width = (wide * 0.64 - 66.0).max(40.0);
                        if ui.add(Slider::new(&mut value, 0.0..=1.0).fixed_decimals(2)).changed() {
                            app.studio.edit_along(100 + i as u64, |s| {
                                if let Some(m) = s.model_mut() {
                                    m.now.morphs[i] = value;
                                    m.panel_morphs[panel as usize] = Some(i);
                                }
                            });
                        }
                    })
                    .response
                    .rect;
                if value > 0.0 {
                    ui.painter().vline(rect.left() - 3.0, rect.shrink(4.0).y_range(), Stroke::new(2.0, mark));
                }
            }
        });
    }
}

fn body(app: &mut App, ui: &mut Ui) {
    let Some(m) = app.studio.model() else { return };
    let (mut visible, mut shadow, mut additive) = (m.now.show.visible, m.self_shadow, m.additive);
    let ik: Vec<(String, bool)> = m
        .asset
        .ik
        .iter()
        .zip(&m.now.show.ik)
        .map(|(b, on)| (shown(&m.asset.pmx.bones[*b].name, &m.asset.pmx.bones[*b].name_en).to_owned(), *on))
        .collect();
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        changed |= ui.checkbox(&mut visible, t!("видно")).changed();
        changed |= ui.checkbox(&mut shadow, t!("тени на модели")).changed();
        changed |= ui.checkbox(&mut additive, t!("сложение цветов")).changed();
    });
    if changed {
        app.studio.edit(|s| {
            if let Some(m) = s.model_mut() {
                (m.now.show.visible, m.self_shadow, m.additive) = (visible, shadow, additive);
            }
        });
    }
    if !ik.is_empty() {
        CollapsingHeader::new(format!("IK  {}", ik.len())).id_salt("IK").show_unindented(ui, |ui| {
            for (i, (name, mut on)) in ik.into_iter().enumerate() {
                if ui.checkbox(&mut on, name).changed() {
                    app.studio.edit(|s| {
                        if let Some(m) = s.model_mut() {
                            m.now.show.ik[i] = on;
                        }
                    });
                }
            }
        });
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if register(ui, app.play.is_none()) {
            app.studio.edit(|s| s.register_show());
        }
        if ui.button(t!("привязки…")).on_hover_text(C::OutsideParent.label()).clicked() {
            app.run(C::OutsideParent, &ui.ctx().clone());
        }
    });
    ui.horizontal(|ui| {
        for (text, command) in [(t!("контур…"), C::EdgeWidth), (t!("физика…"), C::PhysicsModel), (t!("удалить модель"), C::DeleteModel)]
        {
            if ui.button(text).on_hover_text(command.label()).clicked() {
                app.run(command, &ui.ctx().clone());
            }
        }
    });
}

// ─────────────── свойства сцены ───────────────

fn stage(app: &mut App, ui: &mut Ui) {
    if app.studio.accessory.is_some() {
        let first = app.timeline.stage_row == 4;
        if first {
            section(ui, t!("аксессуар"), true, |ui| accessory(app, ui));
        }
        section(ui, t!("камера"), true, |ui| camera(app, ui));
        section(ui, t!("свет"), !first, |ui| light(app, ui));
        section(ui, t!("тени"), !first, |ui| shadow(app, ui));
        if !first {
            section(ui, t!("аксессуар"), false, |ui| accessory(app, ui));
        }
    } else {
        section(ui, t!("камера"), true, |ui| camera(app, ui));
        section(ui, t!("свет"), true, |ui| light(app, ui));
        section(ui, t!("тени"), true, |ui| shadow(app, ui));
    }
    section(ui, t!("притяжение"), true, |ui| {
        if ui.button(format!("{}…", C::Gravity.label())).clicked() {
            app.run(C::Gravity, &ui.ctx().clone());
        }
    });
}

fn camera(app: &mut App, ui: &mut Ui) {
    let mut now = app.studio.project.camera_now;
    let before = now;
    let (mut place, mut angles, mut distance) = (now.place(), now.angles(), -now.distance);
    if axes(ui, t!("место"), &mut place, 0.05, 2) {
        now.set_place(place);
    }
    if axes(ui, t!("угол"), &mut angles, 0.5, 1) {
        now.set_angles(angles);
    }
    egui::Grid::new("камера").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
        ui.label(t!("расстояние"));
        if ui.add(DragValue::new(&mut distance).speed(0.1).fixed_decimals(2).update_while_editing(false)).changed() {
            now.distance = -distance;
        }
        ui.end_row();
        ui.label(t!("угол обзора"));
        ui.add(Slider::new(&mut now.fov, 1.0..=125.0).fixed_decimals(0));
        ui.end_row();
    });
    let mut deep = !now.flat;
    if ui.checkbox(&mut deep, t!("перспектива")).changed() {
        now.flat = !deep;
    }
    ui.label(t!("за какой костью"));
    let to = holder(app, ui, "камера", t!("нет"), now.follow);
    if to != now.follow {
        now = app.held_camera(now, to);
    }
    if now != before {
        app.studio.edit_along(2, |s| s.project.camera_now = now);
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if register(ui, app.play.is_none()) {
            // Кривые панели относятся к камере, только когда она и выбрана.
            let curves = if app.studio.target == Target::Stage { app.curves_for_key() } else { None };
            app.studio.edit(|s| s.register_camera(curves));
        }
        if ui.button(t!("сбросить")).clicked() {
            app.studio.edit(|s| s.project.camera_now = Default::default());
        }
    });
}

/// Два списка: модель и её кость.
fn holder(app: &App, ui: &mut Ui, id: &str, none: &str, now: Option<BoneRef>) -> Option<BoneRef> {
    let models = &app.studio.project.models;
    let mut names = vec![none.to_owned()];
    names.extend(models.iter().map(|m| shown(&m.name, &m.name_en).to_owned()));
    let chosen = now.and_then(|n| models.iter().position(|m| m.id == n.model)).map_or(0, |i| i + 1);
    let mut next = now;
    ui.horizontal(|ui| {
        let wide = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5 - 8.0;
        if let Some(i) = choice(ui, &format!("{id}: {}", t!("модель")), &names, Some(chosen), wide) {
            next = i.checked_sub(1).map(|i| BoneRef { model: models[i].id, bone: models[i].asset.bone("センター").unwrap_or(0) });
        }
        if let Some((held, m)) = now.and_then(|n| Some((n, app.studio.project.model(n.model)?))) {
            let bones: Vec<String> = m.asset.pmx.bones.iter().map(|b| shown(&b.name, &b.name_en).to_owned()).collect();
            if let Some(bone) = choice(ui, &format!("{id}: {}", t!("кость")), &bones, Some(held.bone), wide) {
                next = Some(BoneRef { bone, ..held });
            }
        }
    });
    next
}

fn light(app: &mut App, ui: &mut Ui) {
    let mut now = app.studio.project.light_now;
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(t!("цвет"));
        // В проекте цвет записан долями от 256.
        let mut color = [0, 1, 2].map(|i| (now.color[i] * 256.0).round().clamp(0.0, 255.0) as u8);
        if ui.color_edit_button_srgb(&mut color).changed() {
            color.iter().enumerate().for_each(|(i, c)| now.color[i] = f32::from(*c) / 256.0);
            changed = true;
        }
        for (i, name) in ["R", "G", "B"].into_iter().enumerate() {
            let mut value = (now.color[i] * 256.0).round();
            if ui.add(DragValue::new(&mut value).range(0.0..=255.0).fixed_decimals(0).prefix(format!("{name} "))).changed() {
                now.color[i] = value / 256.0;
                changed = true;
            }
        }
    });
    let mut direction = [0, 1, 2].map(|i| now.direction[i]);
    if axes(ui, t!("направление"), &mut direction, 0.01, 2) {
        (0..3).for_each(|i| now.direction[i] = direction[i].clamp(-1.0, 1.0));
        changed = true;
    }
    if changed {
        app.studio.edit_along(3, |s| s.project.light_now = now);
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if register(ui, app.play.is_none()) {
            app.studio.edit(|s| s.register_light());
        }
        if ui.button(t!("сбросить")).clicked() {
            app.studio.edit(|s| s.project.light_now = Default::default());
        }
    });
}

fn shadow(app: &mut App, ui: &mut Ui) {
    let mut now = app.studio.project.shadow_now;
    let before = now;
    ui.horizontal(|ui| {
        for (i, text) in [t!("без"), t!("способ 1"), t!("способ 2")].into_iter().enumerate() {
            ui.selectable_value(&mut now.mode, i as u8, text);
        }
    });
    let mut range = now.range();
    if ui.add(Slider::new(&mut range, 0.0..=9999.0).fixed_decimals(0).text(t!("дальность"))).changed() {
        now.set_range(range);
    }
    if now != before {
        app.studio.edit_along(4, |s| s.project.shadow_now = now);
    }
    ui.add_space(4.0);
    if register(ui, app.play.is_none()) {
        app.studio.edit(|s| s.register_shadow());
    }
}

fn accessory(app: &mut App, ui: &mut Ui) {
    let Some(own) = app.studio.accessory.and_then(|id| app.studio.project.accessory(id)) else { return };
    let (id, name, mut now, mut additive) = (own.id, own.name.clone(), own.now, own.additive);
    let before = (now, additive);
    ui.label(RichText::new(name).strong());
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut now.visible, t!("видно"));
        ui.checkbox(&mut now.shadow, t!("тень"));
        ui.checkbox(&mut additive, t!("сложение цветов"));
    });
    let (mut place, mut angles) = (now.position.to_array(), now.rotation.to_array().map(f32::to_degrees));
    if axes(ui, t!("место"), &mut place, 0.05, 3) {
        now.position = place.into();
    }
    if axes(ui, t!("поворот"), &mut angles, 0.5, 1) {
        now.rotation = angles.map(f32::to_radians).into();
    }
    egui::Grid::new("аксессуар").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
        ui.label(t!("размер"));
        ui.add(DragValue::new(&mut now.scale).speed(0.02).fixed_decimals(3).update_while_editing(false));
        ui.end_row();
        ui.label(t!("непрозрачность"));
        ui.add(Slider::new(&mut now.opacity, 0.0..=1.0).fixed_decimals(2));
        ui.end_row();
    });
    ui.label(t!("на какой кости"));
    now.parent = holder(app, ui, "аксессуар", t!("земля"), now.parent);
    if (now, additive) != before {
        app.studio.edit_along(5, |s| {
            if let Some(a) = s.project.accessory_mut(id) {
                (a.now, a.additive) = (now, additive);
            }
        });
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if register(ui, app.play.is_none()) {
            app.studio.edit(|s| s.register_accessory());
        }
        if ui.button(t!("удалить")).clicked() {
            app.run(C::DeleteAccessory, &ui.ctx().clone());
        }
    });
}

// ─────────────── шкала ───────────────

fn time(app: &mut App, ui: &mut Ui) {
    // Своя панель воспроизведения заменяет строку над шкалой.
    if !app.settings.layouts.now().has("playback") {
        transport(app, ui);
        ui.add_space(4.0);
    }
    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, Sense::hover());
    if area.width() > 60.0 && area.height() > 60.0 {
        lanes(app, ui, area);
    }
}

fn transport(app: &mut App, ui: &mut Ui) {
    // В узкой панели кнопки переходят на следующую строку.
    if ui.available_width() < 900.0 {
        ui.horizontal_wrapped(|ui| {
            buttons(app, ui);
            volume(app, ui);
        });
    } else {
        ui.horizontal(|ui| {
            buttons(app, ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| volume(app, ui));
        });
    }
}

fn buttons(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().item_spacing.x = 3.0;
    for (icon, command) in [(Icon::First, C::FirstFrame), (Icon::PreviousKey, C::PreviousKey), (Icon::Previous, C::PreviousFrame)] {
        tool(app, ui, icon, command);
    }
    let playing = app.play.is_some();
    let name = if playing { t!("стоп") } else { t!("играть") };
    let icon = if playing { Icon::Stop } else { Icon::Play };
    if icons::named_button(ui, true, playing, icon, name, C::Play.label()).clicked() {
        app.run(C::Play, &ui.ctx().clone());
    }
    for (icon, command) in [(Icon::Next, C::NextFrame), (Icon::NextKey, C::NextKey), (Icon::Last, C::LastFrame)] {
        tool(app, ui, icon, command);
    }
    let mut frame = app.studio.at();
    let field = DragValue::new(&mut frame).speed(0.2).update_while_editing(false);
    if ui.add_sized([64.0, 24.0], field).on_hover_text(t!("кадр")).changed() {
        app.go(frame as f32);
    }
    ui.separator();
    let set = &mut app.studio.project.settings;
    if icons::named_button(ui, true, set.repeat, Icon::Loop, t!("по кругу"), t!("по кругу")).clicked() {
        set.repeat = !set.repeat;
    }
    ui.label(t!("с"));
    ui.add(DragValue::new(&mut set.from).speed(0.5)).on_hover_text(t!("играть с кадра"));
    ui.label(t!("по"));
    ui.add(DragValue::new(&mut set.to).speed(0.5).custom_formatter(|v, _| if v == 0.0 { "—".into() } else { format!("{v}") }))
        .on_hover_text(t!("играть до кадра"));
    ui.checkbox(&mut set.start_here, t!("отсюда"));
    ui.checkbox(&mut set.stop_here, t!("там и стоп"));
    ui.separator();
    tool(app, ui, Icon::Key, C::Register);
    for (icon, command) in
        [(Icon::Copy, C::CopyKeys), (Icon::Paste, C::PasteKeys), (Icon::Mirror, C::PasteReversed), (Icon::Delete, C::DeleteKeys)]
    {
        tool(app, ui, icon, command);
    }
}

fn volume(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().slider_width = 90.0;
    if ui.add(Slider::new(&mut app.settings.volume, 0.0..=1.0).show_value(false)).on_hover_text(t!("громкость")).changed()
        && let Some(player) = &app.player
    {
        player.set_volume(app.settings.volume);
    }
    let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
    icons::paint(ui.painter(), rect, Icon::Sound, ui.visuals().weak_text_color());
    tool(app, ui, Icon::Off, C::SoundOff);
}

fn lanes(app: &mut App, ui: &mut Ui, area: Rect) {
    let v = ui.visuals().clone();
    let (mark, dark) = (accent(ui), v.dark_mode);
    let text = v.text_color();
    let faint = text.gamma_multiply(if dark { 0.06 } else { 0.10 });
    // Ctrl с колесом меняет крупность, как в редакторах видео.
    let zoom = if ui.rect_contains_pointer(area) { ui.input(|i| i.zoom_delta()) } else { 1.0 };
    app.timeline.zoom = (app.timeline.zoom * zoom).clamp(2.0, 28.0);
    let look = Look {
        cells: [v.extreme_bg_color, v.faint_bg_color],
        cell_line: Color32::TRANSPARENT,
        names: [v.panel_fill, v.faint_bg_color],
        name_line: Color32::TRANSPARENT,
        chosen: [v.selection.bg_fill.gamma_multiply(0.55); 2],
        every: faint,
        fifth: faint.gamma_multiply(2.4),
        current: mark,
        name: text,
        chosen_name: v.hyperlink_color,
        header: v.panel_fill,
        number: v.weak_text_color(),
        keys: [
            Color32::from_rgb(255, 176, 32),
            if dark { Color32::from_gray(214) } else { Color32::from_gray(90) },
            Color32::from_gray(130),
            v.extreme_bg_color,
        ],
        cell: vec2(app.timeline.zoom, 20.0),
        font: FontId::proportional(12.5),
        gothic: false,
        modern: true,
    };
    let names_wide = (area.width() * 0.4).min(150.0);
    let bar = 12.0;
    let header = Rect::from_min_max(egui::pos2(area.left() + names_wide, area.top()), egui::pos2(area.right() - bar, area.top() + 18.0));
    let mut top = header.bottom();
    if app.player.is_some() {
        let wave = Rect::from_min_max(header.left_bottom(), egui::pos2(header.right(), top + 26.0));
        ui.painter().rect_filled(wave, 0.0, v.extreme_bg_color);
        timeline::wave(app, ui, wave, wave, look.cell.x, mark.gamma_multiply(0.8));
        ui.painter().text(
            egui::pos2(area.left() + 14.0, wave.center().y),
            Align2::LEFT_CENTER,
            t!("звук"),
            look.font.clone(),
            v.weak_text_color(),
        );
        top = wave.bottom() + 1.0;
    }
    // Строки не режутся пополам.
    let rows = ((area.bottom() - bar - top) / look.cell.y).floor().max(1.0);
    let cells = Rect::from_min_max(egui::pos2(header.left(), top), egui::pos2(header.right(), top + rows * look.cell.y));
    let names = Rect::from_min_max(egui::pos2(area.left(), top), cells.left_bottom());
    let total = timeline::show(app, ui, header, names, cells, &look) as f32;

    let fits = app.timeline.rows_shown as f32;
    let track = Rect::from_min_max(cells.right_top() + vec2(3.0, 0.0), egui::pos2(area.right(), cells.bottom()));
    if let Some(row) = scroll(ui, t!("строки"), track, app.timeline.row, fits, total) {
        app.timeline.row = row.round();
    }
    let span = cells.width() / look.cell.x;
    let last = (app.studio.project.last_frame() as f32 + span * 0.5).max(app.timeline.first + span).max(300.0);
    let track = Rect::from_min_max(cells.left_bottom() + vec2(0.0, 3.0), egui::pos2(cells.right(), cells.bottom() + bar));
    if let Some(first) = scroll(ui, t!("кадры"), track, app.timeline.first, span, last) {
        app.timeline.first = first.floor();
    }
}

/// Полоса прокрутки вдоль длинной стороны.
fn scroll(ui: &mut Ui, name: &str, track: Rect, value: f32, fits: f32, total: f32) -> Option<f32> {
    let most = total - fits;
    if most <= 0.0 {
        return None;
    }
    let along = usize::from(track.height() > track.width());
    let length = track.size()[along];
    let knob = (length * fits / total).clamp(24.0, length);
    let start = track.min[along] + (length - knob) * (value / most).clamp(0.0, 1.0);
    let mut handle = track;
    (handle.min[along], handle.max[along]) = (start, start + knob);
    let response = ui.interact(track, egui::Id::unique(("прокрутка", name)), Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ScrollBar, true, name));
    let fill =
        if response.hovered() || response.dragged() { ui.visuals().widgets.hovered.bg_fill } else { ui.visuals().widgets.inactive.bg_fill };
    ui.painter().rect_filled(handle.shrink(1.0), 4.0, fill);
    if response.dragged() {
        let by = response.drag_delta()[along] / (length - knob).max(1.0) * most;
        // Остаток меньше шага копится, иначе медленное движение терялось бы.
        let id = response.id.with("остаток");
        let kept: f32 = if response.drag_started() { value } else { ui.data(|d| d.get_temp(id)).unwrap_or(value) };
        let next = (kept + by).clamp(0.0, most);
        ui.data_mut(|d| d.insert_temp(id, next));
        return Some(next);
    }
    let at = response.interact_pointer_pos().filter(|_| response.clicked())?;
    Some((value + if at[along] < start { -fits } else { fits }).clamp(0.0, most))
}

fn curves(app: &mut App, ui: &mut Ui) {
    let names: Vec<String> = curve::rows(app).iter().map(|r| r.0.to_owned()).collect();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let wide = (ui.available_width() - 3.0 * 31.0 - 26.0).max(40.0);
        if let Some(i) = choice(ui, t!("какая кривая"), &names, Some(app.curves.row.min(names.len() - 1)), wide) {
            app.curves.row = i;
        }
        if icons::small_button(ui, true, Icon::Copy, t!("копировать кривую")).clicked() {
            app.curves.copied = Some(curve::now(app));
        }
        let copied = app.curves.copied;
        if icons::small_button(ui, copied.is_some(), Icon::Paste, t!("вставить кривую")).clicked()
            && let Some(copied) = copied
        {
            curve::set(app, copied, true);
        }
        if icons::small_button(ui, true, Icon::Knife, t!("прямая")).clicked() {
            curve::set(app, mmd_scene::LINEAR, true);
        }
    });
    let room = ui.available_rect_before_wrap();
    let side = room.width().min(room.height() - 30.0).max(40.0) - 12.0;
    let canvas = Rect::from_min_size(egui::pos2(room.center().x - side * 0.5, room.top() + 6.0), vec2(side, side));
    let style = curve::Style { back: ui.visuals().extreme_bg_color, line: ui.visuals().text_color(), knob: accent(ui), legacy: false };
    curve::canvas(app, ui, canvas, style);
    ui.allocate_rect(canvas.expand2(vec2(0.0, 6.0)), Sense::hover());
    let mut auto = app.settings.auto_curve;
    if ui.checkbox(&mut auto, t!("в новые ключи")).on_hover_text(C::AutoCurve.label()).changed() {
        app.run(C::AutoCurve, &ui.ctx().clone());
    }
}
