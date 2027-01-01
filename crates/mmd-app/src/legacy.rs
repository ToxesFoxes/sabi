//! Прежний вид: окно MMD с теми же местами кнопок. Числа сняты с окна MMD 9.31:
//! верх и левая часть отсчитываются от верхнего края, панели — от нижнего.

use eframe::egui::{self, Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use mmd_scene::{BoneRef, Channel, Panel, Target};

use crate::app::App;
use crate::colors::Colors;
use crate::command::{Command as C, EFFECTS, Item, MENUS};
use crate::curve;
use crate::dialogs::subject;
use crate::i18n::{own, shown};
use crate::theme;
use crate::timeline::{self, Look};
use crate::widgets::{Classic, classic, shade};

/// Высота полосы меню. У MMD она не входит в место окна, у нас — входит.
pub(crate) const MENU: f32 = 20.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    egui::Panel::top("меню")
        .frame(egui::Frame::NONE.fill(Color32::WHITE).inner_margin(egui::Margin { left: 3, right: 5, top: 0, bottom: 0 }))
        .exact_size(MENU)
        .show_separator_line(false)
        .show(ui, |ui| {
            ui.spacing_mut().interact_size.y = 18.0;
            ui.spacing_mut().button_padding = vec2(4.0, 0.0);
            menu_bar(app, ui);
        });
    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| window(app, ui));
}

/// Полоса меню Windows, как у MMD: буква под чертой, меню открывается и с Alt.
fn menu_bar(app: &mut App, ui: &mut Ui) {
    egui::MenuBar::new().ui(ui, |ui| {
        for menu in &MENUS {
            drop_down(app, ui, menu);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| drop_down(app, ui, &EFFECTS));
    });
}

fn drop_down(app: &mut App, ui: &mut Ui, menu: &crate::command::Menu) {
    let (name, key) = (sabi_ui::i18n::tr(menu.key), egui::Key::from_name(menu.letter));
    let shown = ui.menu_button(sabi_ui::menu::lettered(name, "", key, Color32::BLACK), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let height = ui.ctx().content_rect().height() - 40.0;
        egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height).show(ui, |ui| rows(app, ui, menu.items));
    });
    app.menu_open |= shown.inner.is_some();
    shown.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    if key.is_some_and(|k| ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, k))) {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&shown.response));
    }
}

/// Буква пункта. В японском меню MMD у двух пунктов она другая.
fn letter_of(command: C) -> &'static str {
    match command {
        C::Accessories if crate::i18n::japanese() => "S",
        C::About if crate::i18n::japanese() => "I",
        _ => command.letter(),
    }
}

fn rows(app: &mut App, ui: &mut Ui, list: &[Item]) {
    use sabi_ui::menu::{Row, SUBMENU, row};
    for item in list {
        match *item {
            Item::Line => drop(ui.separator()),
            Item::Sub(name, letter, list) => {
                let line = Row {
                    name: sabi_ui::i18n::tr(name),
                    key: egui::Key::from_name(letter),
                    keys: SUBMENU,
                    // Доработка модели закрыта, пока сцена движется, у камеры и у моделей PMX.
                    enabled: app.play.is_none() && app.export.is_none() && app.studio.model().is_some_and(|m| m.asset.is_pmd()),
                    ..Row::default()
                };
                let enabled = line.enabled;
                let response = row(ui, line);
                if !enabled {
                    continue;
                }
                egui::containers::menu::SubMenu::new().show(ui, &response, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    rows(app, ui, list);
                });
            }
            Item::Old(list) => rows(app, ui, list),
            Item::New(_) | Item::Languages | Item::Recent => {}
            Item::Do(command) => {
                let (own, letter) = crate::i18n::next_language(&app.settings);
                let (label, letter) = if command == C::Language { (own.as_str(), letter) } else { (command.label(), letter_of(command)) };
                let name = match command.written_key() {
                    Some(key) => format!("{label}({})", t!("клавиша {}", key)),
                    None if command == C::FullScreen => format!("{label}(Alt+Enter)"),
                    None => label.to_owned(),
                };
                let line = Row {
                    name: &name,
                    // Где клавиша уже написана, буквы в меню нет.
                    key: egui::Key::from_name(letter).filter(|_| command.written_key().is_none()),
                    keys: if command == C::EffectsOn { "Ctrl+Shift+E" } else { "" },
                    on: app.checked(command),
                    enabled: app.enabled(command),
                    gap: "",
                };
                if row(ui, line).clicked() {
                    ui.close();
                    app.run(command, &ui.ctx().clone());
                }
            }
        }
    }
}

/// Меню нового вида.
pub fn menu(app: &mut App, ui: &mut Ui) {
    egui::MenuBar::new().ui(ui, |ui| {
        for menu in &MENUS {
            let title = format!("{}({})", sabi_ui::i18n::tr(menu.key), menu.letter);
            ui.menu_button(title, |ui| {
                ui.set_min_width(220.0);
                egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height() - 60.0).show(ui, |ui| items(app, ui, menu.items));
            });
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.menu_button(EFFECTS.key, |ui| {
                ui.set_min_width(220.0);
                ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| items(app, ui, EFFECTS.items));
            });
        });
    });
}

fn items(app: &mut App, ui: &mut Ui, list: &[Item]) {
    for item in list {
        match *item {
            Item::Line => {
                ui.separator();
            }
            Item::Sub(key, letter, list) => {
                ui.menu_button(format!("{}({letter})", sabi_ui::i18n::tr(key)), |ui| items(app, ui, list));
            }
            Item::New(list) => items(app, ui, list),
            Item::Old(_) => {}
            Item::Languages => crate::dialogs::languages(app, ui),
            Item::Recent => {
                if !app.settings.recent.is_empty() {
                    ui.menu_button(t!("недавние проекты"), |ui| {
                        for path in app.settings.recent.clone() {
                            if ui.button(crate::files::name(&path)).on_hover_text(path.display().to_string()).clicked() {
                                app.ask_then(crate::dialogs::After::Open(path), &ui.ctx().clone());
                                ui.close();
                            }
                        }
                    });
                }
            }
            Item::Do(command) => {
                let letter = command.letter();
                let label = if letter.is_empty() { command.label().to_owned() } else { format!("{}({letter})", command.label()) };
                let mark = match app.checked(command) {
                    Some(true) => "✔ ",
                    _ => "    ",
                };
                let mut button = egui::Button::new(format!("{mark}{label}")).min_size(vec2(200.0, 0.0));
                if let Some(keys) = command.shortcut() {
                    button = button.shortcut_text(ui.ctx().format_shortcut(&keys));
                }
                if ui.add_enabled(app.enabled(command), button).clicked() {
                    app.run(command, &ui.ctx().clone());
                    ui.close();
                }
            }
        }
    }
}

/// Кнопка, за которой стоит команда.
fn press(app: &mut App, c: &mut Classic, rect: Rect, text: &str, command: C) {
    // Серыми эти кнопки бывают из-за выбранных костей, а клавиши MMD на это не смотрят.
    let able = match command {
        C::ToolRotate => crate::view::able(app).0,
        C::ToolMove => crate::view::able(app).1,
        _ => true,
    };
    let (on, enabled) = (app.checked(command) == Some(true), able && app.enabled(command));
    if c.button(rect, text, on, enabled).clicked() {
        app.press(command, &c.ui.ctx().clone());
    }
}

/// Левее этого разделитель не ставится.
const NARROWEST: f32 = 250.0;

/// Какую долю окна занимает левая часть. Прежние версии хранили её ширину в точках.
fn share(split: f32, w: f32) -> f32 {
    match split {
        _ if split <= 1.0 => split,
        // Столько стояло, пока разделитель не трогали.
        431.0 => crate::settings::Settings::default().split,
        _ => (split + 2.0) / w,
    }
}

fn colors(app: &App) -> Colors {
    Colors::from_list(if app.settings.colors.is_empty() { &app.colors } else { &app.settings.colors })
}

/// Отдельное окно: картинка со всеми своими полосами. Колесо работает над любым его местом, а правый двойной
/// щелчок — над любым, кроме кнопок и полей.
pub(crate) fn apart(app: &mut App, ui: &mut Ui) {
    let area = ui.max_rect();
    let mut c = classic(ui, area.min, colors(app));
    (c.mmd, c.middle, c.locked) = (true, true, app.play.is_some());
    scene(app, &mut c, 0.0, area.width(), area.height(), 1);
    let alive = c.alive;
    ui.expand_to_include_rect(area);
    if ui.rect_contains_pointer(area) && !crate::view::keeps_distance(app) {
        crate::view::zoom(app, ui);
    }
    if ui.rect_contains_pointer(area)
        && let Some(at) = double_right(ui, &alive)
    {
        crate::view::twice(app, &ui.ctx().clone(), at);
    }
}

/// Где только что дважды щёлкнули правой кнопкой. Кнопки и поля MMD — отдельные окна и щелчок забирают себе,
/// а серые пропускают его к главному окну.
fn double_right(ui: &Ui, alive: &[Rect]) -> Option<Pos2> {
    let at = ui.input(|i| i.pointer.latest_pos().filter(|_| i.pointer.button_double_clicked(egui::PointerButton::Secondary)))?;
    (!alive.iter().any(|r| r.contains(at))).then_some(at)
}

fn window(app: &mut App, ui: &mut Ui) {
    let area = ui.max_rect();
    let (w, h) = (area.width(), area.height());
    let colors = colors(app);
    // Картинка в отдельном окне: разделитель стоит у правого края, и тянуть его нельзя.
    let apart = app.view.separate;
    let l = if apart { w - 3.0 } else { (w * share(app.settings.split, w)).trunc().max(NARROWEST) } - 2.0;
    if !apart {
        app.timeline.wide = l as i32 + 2;
    }
    let mut c = classic(ui, area.min, colors);
    // Сверху фон ровный, книзу темнеет только полоса с панелями.
    let bottom = h - 160.0;
    c.ui.painter().rect_filled(area, 0.0, colors.background().0);
    shade(c.ui, c.at(0.0, bottom, w, h - bottom), colors.background());

    // Разделитель: левую часть можно расширить.
    let bar = c.at(l + 2.0, 0.0, 6.0, bottom);
    c.ui.painter().rect(bar, 0.0, Color32::from_gray(220), Stroke::new(1.0, Color32::BLACK), StrokeKind::Inside);
    app.timeline.count_presses(c.ui);
    if !apart {
        let response = c.ui.interact(bar, egui::Id::unique("разделитель"), Sense::drag()).on_hover_cursor(CursorIcon::ResizeHorizontal);
        if let Some(at) = response.interact_pointer_pos().filter(|_| response.dragged() && !app.timeline.twice) {
            // MMD ставит край разделителя прямо под указатель и помнит не точки, а долю ширины окна.
            app.settings.split = (at.x - area.left()).floor().max(NARROWEST).min(w - 5.0).max(1.0) / w;
        }
    }

    c.mmd = true;
    c.middle = true;
    c.locked = app.play.is_some();
    left(app, &mut c, l, h);
    if !apart {
        scene(app, &mut c, l + 11.0, w, bottom, 0);
    }

    curve_panel(app, &mut c, h);
    model_panel(app, &mut c, h);
    let start = c.origin;
    let x = if app.studio.target == Target::Stage {
        camera_panel(app, &mut c, h);
        light_panel(app, &mut c, h);
        c.locked = false;
        shadow_panel(app, &mut c, h);
        c.locked = app.play.is_some();
        accessory_panel(app, &mut c, h);
        1080.0
    } else {
        bone_panel(app, &mut c, h);
        face_panel(app, &mut c, h);
        834.0
    };
    c.locked = false;
    view_panel(app, &mut c, x, h);
    c.origin = start;

    pointer(app, c.ui, &c.alive, l + 2.0, h);

    // Строки состояния у MMD нет: пока что-то читается, ждёт указатель мыши.
    if app.busy().is_some() {
        c.ui.ctx().set_cursor_icon(CursorIcon::Wait);
        c.ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
}

/// Колесо справа от левого края разделителя приближает камеру над любой панелью, а слева листает строки
/// шкалы. Правый двойной щелчок по панелям снизу переводит от модели к камере, а выше них, хоть и над шкалой, —
/// от камеры к модели.
fn pointer(app: &mut App, ui: &Ui, alive: &[Rect], x: f32, h: f32) {
    let origin = ui.max_rect().min;
    let Some(at) = ui.input(|i| i.pointer.latest_pos()) else { return };
    let ctx = ui.ctx().clone();
    if ctx.layer_id_at(at).is_some_and(|l| l != ui.layer_id()) {
        return;
    }
    if at.x > origin.x + x {
        crate::view::wheel(app, ui);
    } else {
        app.timeline.wheel(ui);
    }
    let Some(at) = double_right(ui, alive) else { return };
    if at.y <= origin.y + h - 158.0 {
        // Место в главном окне MMD сверяет с картинкой, даже когда она в отдельном.
        crate::view::twice(app, &ctx, if app.view.separate { at - origin.to_vec2() } else { at });
    } else if app.studio.target != Target::Stage && app.play.is_none() {
        app.run(C::ToStage, &ctx);
    }
}

fn left(app: &mut App, c: &mut Classic, l: f32, h: f32) {
    let colors = c.colors;
    let centre = l / 2.0;
    c.panel(c.at(4.0, 4.0, l - 5.0, 43.0), colors.bone_frame(), "");
    let text = t!("правка костей и кадров");
    let font = crate::widgets::fit(c.ui, text, theme::classic(12.0), l - 30.0);
    c.ui.painter().text(c.origin + vec2(centre, 13.0), Align2::CENTER_CENTER, text, font, colors.text());
    press(app, c, c.at(centre - 79.0, 21.0, 70.0, 24.0), t!("отменить"), C::Undo);
    press(app, c, c.at(centre + 11.0, 21.0, 70.0, 24.0), t!("вернуть"), C::Redo);
    c.panel(c.at(4.0, 51.0, l - 5.0, h - 212.0), colors.frames(), t!("правка кадров"));

    for (x, text, command) in [
        (15.0, "|<", C::FirstFrame),
        (centre - 78.0, ".<", C::PreviousKey),
        (centre - 48.0, own!("кадр", "<"), C::PreviousFrame),
        (centre + 29.0, own!("кадр", ">"), C::NextFrame),
        (centre + 60.0, ">.", C::NextKey),
        (l - 28.0, ">|", C::LastFrame),
    ] {
        let tall = if matches!(command, C::PreviousFrame | C::NextFrame) { 24.0 } else { 22.0 };
        press(app, c, c.at(x, if tall > 23.0 { 67.0 } else { 69.0 }, 20.0, tall), text, command);
    }
    // Число кадра стоит у верхнего края поля.
    c.ui.painter().rect_filled(c.at(centre - 26.0, 66.0, 53.0, 24.0), 0.0, Color32::WHITE);
    let frame = c.integer(t!("кадр"), c.at(centre - 26.0, 66.0, 53.0, 20.0), app.studio.at() as i32);
    if let Some(frame) = frame {
        // На кадр встают заново, даже если число прежнее.
        app.go(frame.max(0) as f32);
    }

    // Белое поле с волной звука.
    let wave = c.at(6.0, 95.0, l - 8.0, 49.0);
    let cells = c.at(97.0, 161.0, l - 114.0, h - 248.0 - 161.0);
    let painter = c.ui.painter();
    painter.rect(wave, 0.0, Color32::WHITE, Stroke::new(1.0, Color32::BLACK), StrokeKind::Outside);
    timeline::wave(app, c.ui, wave, cells, cells.left() + timeline::CLASSIC_LINE, 13.0, Color32::from_rgb(0, 60, 200));
    c.ui.painter().hline(wave.x_range(), wave.center().y, Stroke::new(1.0, Color32::BLACK));

    let look = Look {
        cells: colors.cells(),
        cell_line: colors.cell_line(),
        names: colors.names(),
        name_line: colors.name_line(),
        chosen: colors.chosen(),
        every: colors.every(),
        fifth: colors.fifth(),
        current: colors.current(),
        name: colors.name(),
        chosen_name: colors.chosen_name(),
        header: colors.names()[0],
        number: colors.name(),
        keys: [Color32::from_rgb(230, 30, 60), Color32::WHITE, Color32::from_gray(128), Color32::from_rgb(160, 150, 0)],
        cell: vec2(13.0, 14.0),
        font: theme::names(12.0),
        gothic: true,
        modern: false,
    };
    let header = c.at(97.0, 146.0, l - 114.0, 14.0);
    let names = c.at(7.0, 161.0, 89.0, cells.height());
    c.ui.painter().rect_filled(cells.union(names).expand(1.0), 0.0, Color32::BLACK);
    timeline::show(app, c.ui, header, names, cells, &look);
    // Страница прокрутки MMD чуть короче видимого.
    let page = ((cells.height() - 3.0) / 14.0).floor();
    // Бегунок MMD доходит до того, что на месте первой едущей строки стоит последняя.
    let movable = app.timeline.movable as f32;
    let reach = (movable - 1.0).max(0.0) + page;
    if let Some(row) = c.scrollbar(t!("строки"), c.at(l - 17.0, 162.0, 16.0, h - 410.0), app.timeline.row, page, reach) {
        app.timeline.row = row.round();
    }
    // За последним ключом MMD оставляет ещё двадцать кадров, а нынешний кадр всегда можно поставить посередине.
    let span = ((cells.width() + 32.0) / 13.0).floor();
    let last =
        (app.timeline.first + span).max(app.studio.project.last_frame() as f32 + 20.0).max(app.studio.frame() + (span * 0.5).floor());
    if let Some(first) = c.scrollbar(t!("кадры"), c.at(97.0, h - 247.0, l - 114.0, 16.0), app.timeline.first, span, last) {
        app.timeline.first = first.floor();
    }
    if c.button(c.at(9.0, h - 246.0, 78.0, 17.0), t!("к кадру"), false, true).clicked() {
        let frame = app.studio.frame();
        app.timeline.follow(frame);
    }

    // Нижний ряд кнопок стоит посередине.
    let x = (centre - 118.5).max(4.0).round();
    let row = |c: &Classic, dx: f32, y: f32, w: f32| c.at(x + dx, h - y, w, 18.0);
    press(app, c, row(c, 0.0, 224.0, 40.0), t!("копир."), C::CopyKeys);
    press(app, c, row(c, 43.0, 224.0, 40.0), t!("встав."), C::PasteKeys);
    press(app, c, row(c, 86.0, 224.0, 40.0), t!("зерк."), C::PasteReversed);
    let kinds = timeline::range_kinds(&app.studio);
    let target = app.studio.target;
    let chosen = app.timeline.kind(target).min(kinds.len() - 1);
    if c.button(row(c, 134.0, 224.0, 50.0), t!("столбец"), false, true).clicked() {
        app.studio.select_columns();
    }
    press(app, c, row(c, 189.0, 224.0, 50.0), t!("удалить"), C::DeleteKeys);
    let names: Vec<String> = kinds.iter().map(|k| k.0.clone()).collect();
    if let Some(i) = c.combo(t!("что выбирать"), c.at(x + 1.0, h - 193.0, 100.0, 21.0), &names, Some(chosen), true) {
        app.timeline.set_kind(target, i);
    }
    let (from, to) = app.timeline.range;
    if let Some(v) = c.whole(t!("от кадра"), c.at(x + 116.0, h - 201.0, 50.0, 14.0), from) {
        app.timeline.range.0 = v;
    }
    c.text(x + 173.0, h - 203.0, "-");
    if let Some(v) = c.whole(t!("до кадра"), c.at(x + 188.0, h - 201.0, 50.0, 14.0), to) {
        app.timeline.range.1 = v;
    }
    if c.button(row(c, 115.0, 181.0, 60.0), t!("отрезок"), false, true).clicked() {
        // Пустое поле в MMD — ноль.
        app.studio.select_range(kinds[chosen].1, from.unwrap_or(0), to.unwrap_or(0), false);
    }
    press(app, c, row(c, 179.0, 181.0, 60.0), t!("растянуть"), C::Stretch);
}

/// От верха полосы до картинки. Сама полоса на точку ниже: между ними остаётся чёрная черта.
const HEAD: f32 = 25.0;

/// Картинка и полосы вокруг неё: от `x` до `w` и от верха до `h`. `slot` — номер её места, как у `view::show`.
fn scene(app: &mut App, c: &mut Classic, x: f32, w: f32, h: f32, slot: usize) {
    let place = c.at(x, 0.0, (w - x).max(10.0), h.max(80.0));
    c.ui.painter().rect_filled(place, 0.0, Color32::BLACK);
    let picture =
        crate::view::fit(place.with_min_y(place.top() + HEAD).with_max_y(place.bottom() - 32.0), app.studio.project.settings.size);
    // Полосы сверху и снизу держатся за картинку.
    let up = ((place.height() - picture.height() - HEAD - 32.0) * 0.5).max(0.0).round();
    let top = Rect::from_min_size(pos2(place.left(), place.top() + up), vec2(place.width(), 24.0));
    let picture = Rect::from_min_size(pos2(picture.left(), top.top() + HEAD), picture.size());
    let bottom = Rect::from_min_size(pos2(place.left(), picture.bottom()), vec2(place.width(), 32.0));
    let steel = (Color32::from_gray(150), Color32::from_gray(98));
    shade(c.ui, top, steel);
    shade(c.ui, bottom, (Color32::from_gray(125), Color32::from_gray(200)));
    crate::view::show(app, c.ui, picture, slot);

    let title = if app.play.is_some() { t!("проигрывается").to_owned() } else { subject(app) };
    let room = (top.width() - 460.0).max(40.0);
    let font = crate::widgets::fit(c.ui, &title, theme::title(&title, 20.0), room);
    let at = top.left_center() + vec2(9.0, 0.0);
    for (shift, color) in [(vec2(1.0, 1.0), Color32::from_gray(60)), (vec2(0.0, 0.0), Color32::WHITE)] {
        c.ui.painter().text(at + shift, Align2::LEFT_CENTER, &title, font.clone(), color);
    }
    let y = top.top() - c.origin.y + 2.0;
    let mark = app.view.mark;
    if app.play.is_none() && crate::view::is_led(app) {
        let shift = c.ui.painter().layout_no_wrap(title.clone(), font.clone(), Color32::WHITE).size().x + 20.0;
        let text = if app.view.refused_turn {
            t!("следит за костью камеры (отпустите «следить»)")
        } else {
            t!("следит за костью камеры")
        };
        let font = crate::widgets::fit(c.ui, text, theme::title(text, 16.0), (room - shift).max(40.0));
        // Верх у надписи тот же, что у заголовка, а буквы мельче. Упрёк написан красным поверх белого.
        let at = at + vec2(shift, -2.0);
        c.ui.painter().text(at, Align2::LEFT_CENTER, text, font.clone(), Color32::WHITE);
        if app.view.refused_turn {
            c.ui.painter().text(at - vec2(1.0, 1.0), Align2::LEFT_CENTER, text, font, Color32::from_rgb(255, 50, 50));
        }
    }
    let locked = std::mem::take(&mut c.locked);
    if c.button(c.at(w - 441.0, y, 36.0, 19.0), t!("метка"), false, true).clicked() {
        app.view.mark = app.studio.at();
    }
    if let Some(v) = c.whole(t!("метка кадра"), c.at(w - 398.0, y + 3.0, 34.0, 14.0), Some(mark)) {
        app.view.mark = v.unwrap_or(0);
    }
    if c.button(c.at(w - 360.0, y, 38.0, 19.0), t!("туда"), false, !locked).clicked() {
        app.go(mark as f32);
    }
    for (dx, text, command) in [
        (305.0, t!("чёткие"), C::FineShadow),
        (250.0, t!("сведения"), C::Information),
        (195.0, t!("беречь"), C::SaveCpu),
        (140.0, t!("оси"), C::Axes),
    ] {
        press(app, c, c.at(w - dx, y, 48.0, 19.0), text, command);
    }
    corner_tools(app, c, pos2(c.origin.x + w - 48.0, top.center().y));
    c.locked = locked;
    // Только эти числа MMD прижимает вправо.
    c.middle = false;
    fields(app, c, bottom);
    c.middle = true;
}

/// Значок по точкам, как растровые значки MMD: цвет точки по её месту от середины.
fn pixels(ui: &Ui, at: Pos2, color: fn(f32, f32) -> Option<Color32>) {
    let at = at.round();
    // Отдельный прямоугольник в одну точку egui не рисует.
    let mut mesh = egui::Mesh::default();
    for y in -10..=11 {
        for x in -10..=11 {
            if let Some(color) = color(x as f32, y as f32) {
                mesh.add_colored_rect(Rect::from_min_size(at + vec2(x as f32, y as f32), vec2(1.0, 1.0)), color);
            }
        }
    }
    ui.painter().add(mesh);
}

fn glass(x: f32, y: f32) -> Option<Color32> {
    let (r, along, across) = ((x * x + y * y).sqrt(), (x + y) * 0.5, (x - y).abs());
    Some(match r {
        r if r < 6.2 && r > 4.0 && along > 2.6 && across < 5.0 => Color32::WHITE,
        r if r < 6.2 => Color32::from_rgb(150, 216, 236),
        r if r < 8.3 => Color32::from_rgb(252, 236, 0),
        _ if (5.5..9.2).contains(&along) && across < 2.0 => Color32::from_rgb(252, 236, 0),
        r if r < 9.2 => Color32::from_rgb(110, 100, 30),
        _ if (5.5..10.0).contains(&along) && across < 3.5 => Color32::from_rgb(110, 100, 30),
        _ => return None,
    })
}

fn arrows(x: f32, y: f32) -> Option<Color32> {
    let (long, side) = (x.abs().max(y.abs()), x.abs().min(y.abs()));
    let inside = |grow: f32| side <= 1.0 + grow && long <= 8.0 || (5.0 - grow..=9.0).contains(&long) && side <= 9.0 - long + 0.5 + grow;
    match (inside(0.0), inside(1.0)) {
        (true, _) => Some(Color32::from_rgb(0, 236, 0)),
        (_, true) => Some(Color32::from_rgb(20, 90, 20)),
        _ => None,
    }
}

/// Лупа и стрелки справа вверху: потянуть — приблизить или сдвинуть камеру.
fn corner_tools(app: &mut App, c: &mut Classic, at: Pos2) {
    let m = at + vec2(28.0, 0.0);
    pixels(c.ui, at, glass);
    pixels(c.ui, m, arrows);
    let units =
        app.view.last.map_or(0.05, |(rect, lens)| lens.units_per_pixel(app.stage.camera_target(&app.studio.project), rect.height()));
    for (i, centre) in [at, m].into_iter().enumerate() {
        let id = egui::Id::unique(("значок камеры", i));
        let response =
            c.ui.interact(Rect::from_center_size(centre, vec2(22.0, 22.0)), id, Sense::drag()).on_hover_cursor(CursorIcon::PointingHand);
        if response.contains_pointer() && c.ui.input(|i| i.pointer.primary_pressed()) {
            crate::view::touch_camera(app);
        }
        let keys = c.ui.input(|i| i.modifiers);
        let back = back_at_hand(app, keys);
        if response.dragged() && (back.is_some() || !crate::view::refuses(app)) {
            let delta = c.ui.input(|i| i.pointer.delta());
            let delta = crate::view::tow(app, &response, delta);
            let pace = crate::view::pace(keys);
            let stage = app.studio.target == Target::Stage;
            if let Some((film, size)) = back {
                drag_back(app, film, size, i == 0, delta);
            } else if i == 0 {
                let camera = &mut app.studio.project.camera_now;
                // Медленно, с Ctrl, приближается только следящая камера.
                let pace = if stage && camera.follow.is_some() { pace } else { pace.max(1.0) };
                camera.distance -= delta.y * 0.1 * pace;
            } else {
                // Значком камера двигается вдвое быстрее, чем средней кнопкой.
                crate::view::slide(app, delta, if stage { 0.1 } else { 0.05 }, pace, units);
            }
        }
    }
}

/// Какой фон тянут лупа и стрелки вместо камеры: с Shift — загруженное видео, с Ctrl — картинку. `true` — видео.
fn back_at_hand(app: &App, keys: egui::Modifiers) -> Option<(bool, [u32; 2])> {
    let [film, picture] = app.backs.sizes();
    let film = film.filter(|_| keys.shift).map(|size| (true, size));
    film.or_else(|| picture.filter(|_| keys.command).map(|size| (false, size)))
}

/// Растянуть фон лупой, оставив его середину на месте, или сдвинуть стрелками. Скорости и отброшенные дроби —
/// как в MMD: картинка едет тем быстрее, чем шире кадр на экране.
fn drag_back(app: &mut App, film: bool, size: [u32; 2], glass: bool, by: Vec2) {
    if by == Vec2::ZERO {
        return;
    }
    let k = if film { 1.0 } else { app.picture().map_or(1.0, crate::view::unit) };
    let [w, h] = size.map(|v| v.max(1) as f32);
    let set = &mut app.studio.project.settings;
    let back = if film { &mut set.video } else { &mut set.picture };
    let shift = if glass {
        let grow = by.y * if film { 0.01 } else { 10.0 * k / w };
        back.scale -= grow;
        vec2(w, h) * grow * 0.5
    } else {
        by * 5.0 * k
    };
    // Малая прибавка не даёт целому числу превратиться в предыдущее.
    let whole = |v: f32| (v + 0.001_f32.copysign(v)) as i32;
    back.x = back.x.saturating_add(whole(shift.x));
    back.y = back.y.saturating_add(whole(shift.y));
    app.studio.touch();
}

/// Полоса с числами под картинкой.
fn fields(app: &mut App, c: &mut Classic, bar: Rect) {
    let stage = app.studio.target == Target::Stage;
    let (x, y) = (bar.left() - c.origin.x, bar.top() - c.origin.y);
    // Моделей нет — кнопка предлагает загрузить первую.
    let command = match stage {
        true if app.studio.project.models.is_empty() => C::LoadModel,
        true => C::NextTarget,
        false => C::ToStage,
    };
    press(app, c, c.at(x + 5.0, y + 3.0, 55.0, 27.0), if stage { t!("к модели") } else { t!("к сцене") }, command);
    let colors = [Color32::from_rgb(150, 0, 0), Color32::from_rgb(0, 100, 0), Color32::from_rgb(0, 0, 150)];
    let word = |c: &Classic, at: f32, width: f32, text: &str| {
        let size = crate::widgets::fit(c.ui, text, theme::bold_font(text, 14.0), width - text.chars().count() as f32).size;
        let size = size.max(11.0);
        theme::bold(c.ui.painter(), bar.left_top() + vec2(at, 16.0), Align2::RIGHT_CENTER, text, size, Color32::BLACK);
    };
    let bone = app.studio.model().and_then(|m| m.now.bones.get(m.active).copied());
    let (mut place, mut angles) = match bone.filter(|_| !stage) {
        Some(b) => (b.position.to_array(), mmd_scene::rotation_to_angles(b.rotation)),
        None if !stage => ([0.0; 3], [0.0; 3]),
        None => (app.studio.project.camera_now.place(), app.studio.project.camera_now.angles()),
    };
    word(c, 137.0, 72.0, if stage { own!("место", "камера") } else { t!("место кости") });
    word(c, 397.0, 42.0, t!("угол"));
    let mut changed = false;
    // Без активной кости в полях прочерк, а набранное и кнопки ничего не меняют.
    let empty = !stage && bone.is_none();
    for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        let i_f = i as f32;
        for (dx, width, values, digits, kind) in
            [(140.0 + 73.0 * i_f, 53.0, &mut place, 2, t!("место")), (400.0 + 58.0 * i_f, 38.0, &mut angles, 1, t!("угол"))]
        {
            let name = format!("{kind} {axis}");
            // Кнопка с буквой обнуляет число.
            if c.lettered(&name, c.at(x + dx - 1.0, y + 6.0, 15.0, 17.0), axis, colors[i], true).clicked() {
                values[i] = 0.0;
                changed = true;
            }
            let place = c.at(x + dx + 17.0, y + 11.0, width, 14.0);
            if empty {
                c.field(&name, place, "-----", true);
            } else if let Some(v) = c.number(&name, place, values[i], digits, true) {
                values[i] = v;
                changed = true;
            }
        }
    }
    if stage {
        // У следящей камеры расстояние — это Z: поле показывает ноль и набранного не держит.
        let free = app.studio.project.camera_now.follow.is_none();
        let zero = c.lettered(t!("расстояние"), c.at(x + 579.0, y + 5.0, 36.0, 21.0), t!("даль"), Color32::BLACK, true).clicked();
        let distance = if free { -app.studio.project.camera_now.distance } else { 0.0 };
        let typed = c.number(t!("расстояние"), c.at(x + 616.0, y + 11.0, 53.0, 14.0), distance, 2, true);
        let wanted = if zero { Some(0.0) } else { typed };
        if let Some(v) = wanted.filter(|_| free) {
            app.studio.project.camera_now.distance = -v;
        }
        if changed || wanted.is_some() {
            crate::view::touch_camera(app);
        }
    }
    if changed && stage {
        app.studio.project.camera_now.set_place(place);
        app.studio.project.camera_now.set_angles(angles);
    } else if changed && bone.is_some() {
        let value = (place.into(), mmd_scene::angles_to_rotation(angles));
        app.studio.edit(|s| {
            let active = s.model().map_or(0, |m| m.active);
            if let Some(m) = s.model_mut() {
                (m.now.bones[active].position, m.now.bones[active].rotation) = value;
                m.now.changed[active] = true;
            }
        });
    }
}

// ─────────────── нижние панели ───────────────

fn curve_panel(app: &mut App, c: &mut Classic, h: f32) {
    c.panel(c.at(4.0, h - 156.0, 211.0, 153.0), c.colors.curve(), t!("кривая сглаживания"));
    let canvas = c.at(8.0, h - 135.0, 128.0, 128.0);
    curve::canvas(
        app,
        c.ui,
        canvas,
        curve::Style { back: Color32::WHITE, line: Color32::BLACK, knob: Color32::from_rgb(255, 0, 0), legacy: true },
    );
    let names: Vec<String> = curve::rows(app).iter().map(|r| r.0.to_owned()).collect();
    if let Some(i) =
        c.combo(t!("какая кривая"), c.at(144.0, h - 135.0, 63.0, 21.0), &names, Some(app.curves.row).filter(|i| *i < names.len()), true)
    {
        app.curves.row = i;
    }
    // «auto» MMD при проигрывании не запирает.
    let locked = std::mem::take(&mut c.locked);
    if c.check(144.0, h - 105.0, 68.0, t!("авто"), app.settings.auto_curve, true) {
        app.run(C::AutoCurve, &c.ui.ctx().clone());
    }
    c.locked = locked;
    // «Копировать» серая, пока кривые выбранных ключей разные, а ещё сразу после запуска.
    let chosen = !app.studio.selected_curves().is_empty();
    let fresh = app.studio.target == Target::Stage && app.studio.revision() == 0 && !chosen;
    if c.button(c.at(144.0, h - 78.0, 63.0, 18.0), t!("копир."), false, curve::alike(app) && !fresh).clicked() {
        curve::copy(app);
    }
    if c.button(c.at(144.0, h - 52.0, 63.0, 18.0), own!("кривая", "встав."), false, chosen && app.curves.copied.is_some()).clicked()
    {
        curve::paste(app);
    }
    if c.button(c.at(144.0, h - 26.0, 63.0, 18.0), t!("прямая"), false, chosen).clicked() {
        curve::set(app, mmd_scene::LINEAR, true);
    }
}

fn model_panel(app: &mut App, c: &mut Classic, h: f32) {
    c.panel(c.at(219.0, h - 156.0, 139.0, 153.0), c.colors.model(), t!("модели"));
    // Первая строка списка — камера, за ней модели.
    let mut names = vec![t!("камера, свет, аксессуары").to_owned()];
    names.extend(app.studio.project.models.iter().map(|m| shown(&m.name, &m.name_en).to_owned()));
    let chosen = match app.studio.target {
        Target::Stage => 0,
        Target::Model(id) => app.studio.project.models.iter().position(|m| m.id == id).map_or(0, |i| i + 1),
    };
    let free = app.play.is_none() && crate::rig::Rig::opened(app).is_none();
    if let Some(i) = c.combo(t!("что править"), c.at(225.0, h - 138.0, 125.0, 21.0), &names, Some(chosen), free) {
        let id = i.checked_sub(1).and_then(|i| app.studio.project.models.get(i)).map(|m| m.id);
        app.studio.set_target(id.map_or(Target::Stage, Target::Model));
        app.timeline.home();
    }
    press(app, c, c.at(225.0, h - 112.0, 60.0, 21.0), t!("загрузить"), C::LoadModel);
    press(app, c, c.at(291.0, h - 112.0, 60.0, 21.0), t!("удалить"), C::DeleteModel);
    let model = app.studio.model().filter(|_| app.studio.target != Target::Stage);
    let able = model.is_some();
    let (visible, own_shadow, additive) = model.map_or((false, false, false), |m| (m.now.show.visible, m.self_shadow, m.additive));
    let ik: Vec<(String, bool)> = model
        .map(|m| {
            m.asset
                .ik
                .iter()
                .zip(&m.now.show.ik)
                .map(|(b, on)| (shown(&m.asset.pmx.bones[*b].name, &m.asset.pmx.bones[*b].name_en).to_owned(), *on))
                .collect()
        })
        .unwrap_or_default();
    if c.check(225.0, h - 84.0, 41.0, t!("вид."), visible, able) {
        app.studio.edit(|s| {
            if let Some(m) = s.model_mut() {
                m.now.show.visible = !visible
            }
        });
    }
    if c.button(c.at(267.0, h - 86.0, 40.0, 18.0), t!("затен."), own_shadow, able).clicked() {
        app.studio.edit(|s| {
            if let Some(m) = s.model_mut() {
                m.self_shadow = !own_shadow
            }
        });
    }
    if c.button(c.at(310.0, h - 86.0, 41.0, 18.0), t!("слож."), additive, able).clicked() {
        app.studio.edit(|s| {
            if let Some(m) = s.model_mut() {
                m.additive = !additive
            }
        });
    }
    let index = app.ik.min(ik.len().saturating_sub(1));
    let names: Vec<String> = ik.iter().map(|i| i.0.clone()).collect();
    if let Some(i) = c.combo("IK", c.at(225.0, h - 61.0, 100.0, 21.0), &names, (!ik.is_empty()).then_some(index), !ik.is_empty()) {
        app.ik = i;
    }
    press(app, c, c.at(328.0, h - 62.0, 22.0, 22.0), own!("модель", "OP"), C::OutsideParent);
    let on = ik.get(index).is_none_or(|i| i.1);
    for (y, text, value) in [(36.0, t!("вкл"), true), (19.0, t!("выкл"), false)] {
        if c.radio(227.0, h - y, 60.0, text, on == value, !ik.is_empty()) && on != value {
            app.studio.edit(|s| {
                if let Some(m) = s.model_mut() {
                    m.now.show.ik[index] = value
                }
            });
        }
    }
    if c.button(c.at(291.0, h - 35.0, 60.0, 28.0), t!("записать"), false, able).clicked() {
        app.studio.edit(|s| s.register_show());
    }
}

/// Нижняя панель, которую кнопка «−» сворачивает в узкую полосу с надписью столбиком.
struct Side {
    x: f32,
    width: f32,
    /// Где кнопка «−».
    sign: f32,
    bit: u8,
    /// Ширина полосы.
    narrow: f32,
    /// Насколько всё правее едет влево.
    shift: f32,
}

impl Side {
    /// `true` — панель свёрнута: всё правее неё сдвинуто влево.
    fn show(&self, app: &mut App, c: &mut Classic, h: f32, colors: sabi_ui::classic::Shade, title: &str, short: &str) -> bool {
        let hidden = app.folded & (1 << self.bit) != 0;
        c.panel(c.at(self.x, h - 156.0, if hidden { self.narrow } else { self.width }, 153.0), colors, if hidden { "" } else { title });
        let locked = std::mem::take(&mut c.locked);
        if c.button(c.at(self.sign, h - 155.0, 14.0, 14.0), if hidden { own!("панель", "+") } else { own!("панель", "-") }, false, true)
            .clicked()
        {
            app.folded ^= 1 << self.bit;
        }
        c.locked = locked;
        if !hidden {
            return false;
        }
        let count = short.chars().count();
        let space = if count <= 6 { 20.0 } else { 13.0_f32.min(116.0 / count as f32) };
        let mut y = h - 123.0;
        for letter in short.chars() {
            let letter = letter.to_string();
            let font = theme::classic(12.0);
            c.ui.painter().text(c.origin + vec2(self.x + 7.0, y), Align2::CENTER_CENTER, &letter, font, c.colors.text());
            y += if letter == " " { space - 5.0 } else { space };
        }
        c.origin.x -= self.shift;
        true
    }
}

fn bone_panel(app: &mut App, c: &mut Classic, h: f32) {
    let side = Side { x: 362.0, width: 196.0, sign: 363.0, bit: 0, narrow: 17.0, shift: 179.0 };
    if side.show(app, c, h, c.colors.camera(), t!("правка костей"), own!("полоса", "кость")) {
        return;
    }
    let grid = [
        [(t!("выбор"), C::ToolSelect), (t!("вращать"), C::ToolRotate), (t!("сдвиг"), C::ToolMove)],
        [(t!("рамкой"), C::ToolBox), (t!("все"), C::SelectAllBones), (t!("незапис."), C::SelectChanged)],
        [(t!("копир."), C::CopyPose), (own!("кость", "встав."), C::PastePose), (own!("кость", "зерк."), C::PastePoseReversed)],
    ];
    for (row, (y, tall)) in grid.iter().zip([(140.0, 28.0), (105.0, 24.0), (70.0, 24.0)]) {
        for (i, (text, command)) in row.iter().enumerate() {
            press(app, c, c.at(366.0 + 64.0 * i as f32, h - y, 60.0, tall), text, *command);
        }
    }
    press(app, c, c.at(366.0, h - 36.0, 60.0, 28.0), t!("записать"), C::Register);
    press(app, c, c.at(430.0, h - 32.0, 60.0, 24.0), t!("сбросить"), C::ResetBones);
    // Какими запишутся ключи костей с физикой: сама кнопка ничего не меняет.
    let button = app.studio.physics_button;
    if c.button(c.at(500.0, h - 36.0, 48.0, 28.0), t!("физика"), button, true).clicked() {
        app.studio.physics_button = !button;
    }
}

/// Деление ползунка, у которого сотня на единицу: дробная часть отбрасывается.
pub fn hundredths(value: f32) -> i32 {
    (value * 100.0 + 0.001_f32.copysign(value)) as i32
}

fn face_panel(app: &mut App, c: &mut Classic, h: f32) {
    let side = Side { x: 562.0, width: 268.0, sign: 563.0, bit: 1, narrow: 17.0, shift: 251.0 };
    if side.show(app, c, h, c.colors.light(), t!("правка лица"), own!("полоса", "мимика")) {
        return;
    }
    for (panel, title, x, y) in [
        (Panel::Eye, t!("глаза"), 567.0, 138.0),
        (Panel::Mouth, t!("рот"), 698.0, 138.0),
        (Panel::Brow, t!("брови"), 567.0, 68.0),
        (Panel::Other, t!("прочее"), 698.0, 68.0),
    ] {
        let Some((names, list, chosen)) = app.studio.model().map(|m| {
            let list = m.asset.panels[panel as usize].clone();
            let names: Vec<String> =
                list.iter().map(|i| shown(&m.asset.pmx.morphs[*i].name, &m.asset.pmx.morphs[*i].name_en).to_owned()).collect();
            let chosen = m.panel_morphs[panel as usize].and_then(|c| list.iter().position(|i| *i == c));
            (names, list, chosen)
        }) else {
            return;
        };
        let able = chosen.is_some();
        c.text_in(x + 2.0, h - y, 38.0, title);
        let morph = chosen.map(|i| list[i]);
        let weight = morph.and_then(|i| Some(app.studio.model()?.now.morphs[i])).unwrap_or(0.0);
        let put = |app: &mut App, value: f32| {
            if let (Some(i), Some(m)) = (morph, app.studio.model_mut()) {
                m.now.morphs[i] = value;
            }
        };
        if let Some(v) = c.number(title, c.at(x + 40.0, h - y, 28.0, 14.0), weight, 4, able) {
            app.studio.checkpoint();
            put(app, v);
        }
        if c.button(c.at(x + 74.0, h - y - 3.0, 49.0, 18.0), own!("мимика", "записать"), false, true).clicked()
            && let Some(i) = morph
        {
            app.studio.edit(|s| s.register_morph(i));
        }
        let last = list.len().saturating_sub(1);
        let step = |app: &mut App, to: Option<usize>| {
            // Стрелки меняют морф на панели, но строку на шкале не подсвечивают.
            if let (Some(i), Some(m)) = (to.and_then(|i| list.get(i)), app.studio.model_mut()) {
                m.panel_morphs[panel as usize] = Some(*i);
            }
        };
        if c.button(c.at(x, h - y + 17.0, 15.0, 21.0), "<<", false, true).clicked() {
            step(app, chosen.map(|i| (i + last) % list.len()));
        }
        if let Some(i) = c.combo(&format!("{title}…"), c.at(x + 16.0, h - y + 18.0, 91.0, 21.0), &names, chosen, true) {
            step(app, Some(i));
            app.studio.light_morph(list[i]);
        }
        if c.button(c.at(x + 108.0, h - y + 17.0, 15.0, 21.0), ">>", false, true).clicked() {
            step(app, chosen.map(|i| (i + 1) % list.len()));
        }
        let bar = c.at(x - 4.0, h - y + 38.0, 132.0, 25.0);
        if let Some(v) = c.trackbar(&format!("{title}: {}", t!("сила")), bar, hundredths(weight), (0, 100), 2, able) {
            if c.begun {
                app.studio.checkpoint();
            }
            put(app, v as f32 / 100.0);
        }
    }
}

/// Кости списка «за какой костью» и «на какой кости», их имена и выбранная строка: скрытых костей в списке нет.
fn bone_list(app: &App, at: Option<BoneRef>) -> (Vec<usize>, Vec<String>, Option<usize>) {
    let Some((at, model)) = at.and_then(|at| Some((at, app.studio.project.model(at.model)?))) else { return Default::default() };
    let bones = model.asset.listed();
    let names = bones.iter().map(|b| &model.asset.pmx.bones[*b]).map(|b| shown(&b.name, &b.name_en).to_owned()).collect();
    // Только что выбранная модель начинается со своей первой кости, а список — с первой видимой.
    let chosen = bones.iter().position(|b| *b == at.bone).unwrap_or(0);
    (bones, names, Some(chosen))
}

fn camera_panel(app: &mut App, c: &mut Classic, h: f32) {
    let side = Side { x: 362.0, width: 152.0, sign: 363.0, bit: 2, narrow: 17.0, shift: 135.0 };
    if side.show(app, c, h, c.colors.camera(), own!("полоса", "камера"), own!("полоса", "камера")) {
        return;
    }
    // Всё, кроме «записать», подсвечивает строку камеры.
    let mut touched = false;
    if c.button(c.at(368.0, h - 139.0, 70.0, 23.0), t!("сбросить"), false, true).clicked() {
        // Слежение, угол обзора и перспектива остаются; следящая камера встаёт на саму кость.
        app.studio.edit(|s| {
            let (now, fresh) = (&mut s.project.camera_now, mmd_scene::CameraValue::default());
            now.rotation = fresh.rotation;
            (now.target, now.distance) = if now.follow.is_some() { (Default::default(), 0.0) } else { (fresh.target, fresh.distance) };
        });
        touched = true;
    }
    let flat = app.studio.project.camera_now.flat;
    if c.button(c.at(443.0, h - 139.0, 65.0, 23.0), t!("перспект."), !flat, true).clicked() {
        app.studio.project.camera_now.flat = !flat;
        touched = true;
    }
    c.text_in(368.0, h - 110.0, 100.0, t!("угол обзора"));
    let fov = app.studio.project.camera_now.fov;
    if let Some(v) = c.integer(t!("угол обзора"), c.at(477.0, h - 111.0, 30.0, 14.0), fov as i32) {
        // Набрать MMD даёт любой угол, в пределах держится только ползунок.
        app.studio.project.camera_now.fov = v as f32;
        touched = true;
    }
    let bar = c.at(362.0, h - 98.0, 151.0, 20.0);
    if let Some(v) = c.trackbar(t!("угол обзора, ползунок"), bar, fov as i32, (1, 125), 2, true) {
        app.studio.project.camera_now.fov = v as f32;
        touched = true;
    }
    c.text_in(368.0, h - 69.0, 138.0, t!("за какой костью"));
    let follow = app.studio.project.camera_now.follow;
    let models = &app.studio.project.models;
    let mut names = vec![t!("нет").to_owned()];
    names.extend(models.iter().map(|m| shown(&m.name, &m.name_en).to_owned()));
    let chosen = follow.and_then(|f| models.iter().position(|m| m.id == f.model)).map_or(0, |i| i + 1);
    if let Some(i) = c.combo(t!("за какой моделью"), c.at(368.0, h - 53.0, 90.0, 21.0), &names, Some(chosen), true) {
        let to = i.checked_sub(1).map(|i| BoneRef { model: app.studio.project.models[i].id, bone: 0 });
        match to {
            Some(_) => app.hold_camera(to),
            None => app.release_camera(),
        }
        touched = true;
    }
    let (bones, names, chosen) = bone_list(app, follow);
    if let Some(i) = c.combo(t!("за какой костью"), c.at(368.0, h - 28.0, 90.0, 21.0), &names, chosen, true)
        && let Some(f) = &mut app.studio.project.camera_now.follow
    {
        f.bone = bones[i];
        touched = true;
    }
    if touched {
        crate::view::touch_camera(app);
    }
    if c.button(c.at(463.0, h - 40.0, 45.0, 33.0), t!("записать"), false, app.play.is_none()).clicked() {
        // Пишется одна камера, какие бы строки ни были подсвечены: их пишет Enter.
        app.studio.edit(|s| s.register_camera(None));
    }
}

/// Буквы осей у света и аксессуаров: в японском окне MMD они широкие.
fn axes() -> [&'static str; 3] {
    [own!("свет", "X"), own!("свет", "Y"), own!("свет", "Z")]
}

fn light_panel(app: &mut App, c: &mut Classic, h: f32) {
    let side = Side { x: 518.0, width: 179.0, sign: 519.0, bit: 3, narrow: 17.0, shift: 162.0 };
    if side.show(app, c, h, c.colors.light(), t!("правка света"), own!("полоса", "свет")) {
        return;
    }
    let mut touched = false;
    for (i, name) in ["R", "G", "B"].into_iter().enumerate() {
        let y = h - 140.0 + 18.0 * i as f32;
        c.text(520.0, y + 2.0, [own!("свет", "R"), own!("свет", "G"), own!("свет", "B")][i]);
        // В окне MMD цвет — числа до 255, а в проекте — доли от 256.
        let value = app.studio.project.light_now.color[i] * 256.0;
        let value = (value + 0.001).floor() as i32;
        let moved = c.trackbar(&t!("свет {}, ползунок", name), c.at(530.0, y - 2.0, 136.0, 18.0), value, (0, 255), 0, true);
        // В поле можно набрать и больше 255, и меньше нуля.
        if let Some(v) = c.integer(&t!("свет {}", name), c.at(668.0, y, 24.0, 14.0), value).or(moved) {
            app.studio.project.light_now.color[i] = v as f32 / 256.0;
            touched = true;
        }
    }
    for (i, name) in ["X", "Y", "Z"].into_iter().enumerate() {
        let y = h - 84.0 + 18.0 * i as f32;
        c.text(520.0, y + 2.0, axes()[i]);
        let value = app.studio.project.light_now.direction[i];
        let bar = c.at(530.0, y - 2.0, 132.0, 20.0);
        let moved = c.trackbar(&t!("направление света {}, ползунок", name), bar, hundredths(value), (-100, 100), 2, true);
        let typed = c.signed(&t!("направление света {}", name), c.at(664.0, y, 28.0, 14.0), value);
        if let Some(v) = typed.or(moved.map(|v| v as f32 / 100.0)) {
            app.studio.project.light_now.direction[i] = v;
            touched = true;
        }
    }
    let reset = c.button(c.at(542.0, h - 26.0, 50.0, 20.0), t!("сбросить"), false, true).clicked();
    if reset {
        app.studio.edit(|s| s.project.light_now = Default::default());
    }
    if reset || touched {
        app.studio.touch_row(Channel::Light);
    }
    if c.button(c.at(608.0, h - 26.0, 75.0, 20.0), own!("свет", "записать"), false, app.play.is_none()).clicked() {
        app.studio.edit(|s| s.register_light());
    }
}

fn shadow_panel(app: &mut App, c: &mut Classic, h: f32) {
    let side = Side { x: 701.0, width: 176.0, sign: 702.0, bit: 4, narrow: 18.0, shift: 160.0 };
    if side.show(app, c, h, c.colors.shadow(), t!("собственные тени"), own!("полоса", "тени")) {
        return;
    }
    let shadow = app.studio.project.shadow_now;
    for (i, (x, text)) in [(706.0, t!("без")), (763.0, t!("способ 1")), (820.0, t!("способ 2"))].into_iter().enumerate() {
        if c.button(c.at(x, h - 135.0, 54.0, 22.0), text, usize::from(shadow.mode) == i, true).clicked() {
            app.studio.project.shadow_now.mode = i as u8;
            app.studio.touch_row(Channel::Shadow);
        }
    }
    c.text_in(708.0, h - 97.0, 120.0, t!("дальность теней"));
    if let Some(v) = c.number(t!("дальность теней"), c.at(836.0, h - 100.0, 32.0, 14.0), shadow.range(), 0, true) {
        app.studio.project.shadow_now.set_range(v);
        app.studio.touch_row(Channel::Shadow);
    }
    let bar = c.at(704.0, h - 80.0, 170.0, 25.0);
    if let Some(v) = c.trackbar(t!("дальность теней, ползунок"), bar, (shadow.range() + 0.01) as i32, (0, 9999), 11, true)
    {
        app.studio.project.shadow_now.set_range(v as f32);
        app.studio.touch_row(Channel::Shadow);
    }
    c.text_in(708.0, h - 55.0, 60.0, t!("подробно"));
    c.ui.painter().text(c.origin + vec2(872.0, h - 48.0), Align2::RIGHT_CENTER, t!("далеко"), theme::classic(12.0), c.colors.text());
    if c.button(c.at(763.0, h - 36.0, 54.0, 30.0), t!("записать"), false, true).clicked() {
        app.studio.edit(|s| s.register_shadow());
    }
}

fn accessory_panel(app: &mut App, c: &mut Classic, h: f32) {
    let side = Side { x: 881.0, width: 195.0, sign: 882.0, bit: 5, narrow: 18.0, shift: 176.0 };
    if side.show(app, c, h, c.colors.accessory(), t!("аксессуары"), own!("полоса", "аксесс.")) {
        return;
    }
    let list = &app.studio.project.accessories;
    let names: Vec<String> = list.iter().map(|a| a.name.clone()).collect();
    let index = app.studio.accessory.and_then(|id| list.iter().position(|a| a.id == id));
    let ids: Vec<_> = list.iter().map(|a| a.id).collect();
    if let Some(i) = c.combo(t!("аксессуар"), c.at(886.0, h - 140.0, 125.0, 21.0), &names, index, true) {
        app.studio.accessory = Some(ids[i]);
        app.studio.stage_rows = vec![Channel::Accessory(ids[i])];
    }
    press(app, c, c.at(886.0, h - 116.0, 60.0, 18.0), t!("загрузить"), C::LoadAccessory);
    press(app, c, c.at(952.0, h - 116.0, 60.0, 18.0), t!("удалить"), C::DeleteAccessory);
    let id = app.studio.accessory;
    let own = id.and_then(|id| app.studio.project.accessory(id));
    let able = own.is_some();
    let (mut now, additive) = own.map_or((mmd_scene::PlaceValue::default(), false), |a| (a.now, a.additive));
    let before = now;
    if c.check(1018.0, h - 142.0, 58.0, t!("видно"), able && now.visible, true) {
        now.visible = !now.visible;
    }
    if c.check(1018.0, h - 127.0, 58.0, t!("тень"), able && now.shadow, true) {
        now.shadow = !now.shadow;
    }
    if c.button(c.at(1017.0, h - 113.0, 53.0, 17.0), own!("аксессуар", "слож."), additive, true).clicked()
        && let Some(id) = id
        && let Some(a) = app.studio.project.accessory_mut(id)
    {
        a.additive = !additive;
        app.studio.touch_row(Channel::Accessory(id));
    }
    let mut freed = false;
    let models = &app.studio.project.models;
    let mut names = vec![t!("земля").to_owned()];
    names.extend(models.iter().map(|m| shown(&m.name, &m.name_en).to_owned()));
    let chosen = now.parent.and_then(|p| models.iter().position(|m| m.id == p.model)).map_or(0, |i| i + 1);
    if let Some(i) =
        c.combo(t!("на какой модели"), c.at(886.0, h - 95.0, 90.0, 21.0), if able { &names } else { &[] }, able.then_some(chosen), true)
    {
        now.parent = i.checked_sub(1).map(|i| BoneRef { model: models[i].id, bone: 0 });
        // Отвязанный от модели аксессуар MMD на шкале не подсвечивает.
        freed = now.parent.is_none();
    }
    let (bones, names, chosen) = bone_list(app, now.parent);
    if let Some(i) = c.combo(t!("на какой кости"), c.at(980.0, h - 95.0, 90.0, 21.0), &names, chosen, true)
        && let Some(p) = &mut now.parent
    {
        p.bone = bones[i];
    }
    // Кнопка записи сперва применяет все поля, даже если из них ушли, щёлкнув по ней.
    let record = c.button(c.at(1013.0, h - 32.0, 58.0, 26.0), own!("свет", "записать"), false, app.play.is_none()).clicked() && able;
    // Без аксессуара поля в MMD пустые.
    let mut typed = false;
    let mut field = |c: &mut Classic, name: &str, rect: Rect, value: f32, digits: usize| {
        let mut new = if able { c.number(name, rect, value, digits, true) } else { c.field(name, rect, "", true).and(None) };
        if record {
            new = new.or_else(|| c.left_number(name)).or_else(|| format!("{value:.digits$}").parse().ok());
        }
        typed |= new.is_some();
        new
    };
    let mut rotation = now.rotation.to_array().map(f32::to_degrees);
    for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        let x = [895.0, 958.0, 1021.0][i];
        c.text(x - 13.0, h - 71.0, axes()[i]);
        if let Some(v) = field(c, &t!("аксессуар {}", axis), c.at(x, h - 70.0, 48.0, 14.0), now.position[i], 4) {
            now.position[i] = v;
        }
        c.text(x - 15.0, h - 51.0, &format!("R{}", axis.to_lowercase()));
        if let Some(v) = field(c, &t!("поворот аксессуара {}", axis), c.at(x, h - 50.0, 48.0, 14.0), rotation[i], 4) {
            rotation[i] = v;
            now.rotation[i] = v.to_radians();
        }
    }
    c.text(882.0, h - 31.0, "Si");
    if let Some(v) = field(c, t!("размер аксессуара"), c.at(895.0, h - 30.0, 48.0, 14.0), now.scale, 4) {
        now.scale = v;
    }
    c.text(944.0, h - 31.0, "Tr");
    if let Some(v) = field(c, t!("прозрачность аксессуара"), c.at(958.0, h - 30.0, 48.0, 14.0), now.opacity, 2) {
        now.opacity = v.clamp(0.0, 1.0);
    }
    if let Some(id) = id.filter(|_| able && typed) {
        app.studio.touch_row(Channel::Accessory(id));
    }
    if record {
        app.studio.edit(|s| {
            if let Some(a) = s.accessory.and_then(|id| s.project.accessory_mut(id)) {
                a.now = now;
            }
            s.register_accessory();
        });
    } else if now != before
        && let Some(id) = id.filter(|_| able)
    {
        if !freed {
            app.studio.touch_row(Channel::Accessory(id));
        }
        app.studio.edit(|s| {
            if let Some(a) = s.accessory.and_then(|id| s.project.accessory_mut(id)) {
                a.now = now;
            }
        });
    }
}

fn view_panel(app: &mut App, c: &mut Classic, x: f32, h: f32) {
    let stage = app.studio.target == Target::Stage;
    c.panel(c.at(x, h - 156.0, 160.0, 74.0), c.colors.view(), own!("панель", "вид"));
    let last = if stage { (t!("снизу"), C::ViewBottom) } else { (t!("камера"), C::ViewCamera) };
    let rows = [
        [(t!("перед"), C::ViewFront), (t!("зад"), C::ViewBack), (t!("сверху"), C::ViewTop)],
        [(t!("слева"), C::ViewLeft), (t!("справа"), C::ViewRight), last],
    ];
    for (row, y) in rows.iter().zip([141.0, 121.0]) {
        for (i, (text, command)) in row.iter().enumerate() {
            press(app, c, c.at(x + 4.0 + 38.5 * i as f32, h - y, 38.0, 17.0), text, *command);
        }
    }
    let on = |app: &App, command| app.checked(command) == Some(true);
    let (tracking, aim_model, aim_bone) = (on(app, C::Tracking), on(app, C::FollowModel), on(app, C::FollowBone));
    if c.button(c.at(x + 120.0, h - 141.0, 35.0, 37.0), t!("следить"), tracking, true).clicked() {
        app.run(C::Tracking, &c.ui.ctx().clone());
    }
    if c.check(x + 20.0, h - 99.0, 66.0, t!("модель"), aim_model, true) {
        app.run(C::FollowModel, &c.ui.ctx().clone());
    }
    if c.check(x + 89.0, h - 99.0, 66.0, t!("кость"), aim_bone, true) {
        app.run(C::FollowBone, &c.ui.ctx().clone());
    }

    c.panel(c.at(x, h - 78.0, 129.0, 75.0), c.colors.play(), t!("проигрывание"));
    if c.button(c.at(x + 5.0, h - 63.0, 50.0, 24.0), t!("играть"), app.play.is_some(), true).clicked() {
        app.run(C::Play, &c.ui.ctx().clone());
    }
    let set = app.studio.project.settings.clone();
    if c.check(x + 70.0, h - 58.0, 60.0, t!("по кругу"), set.repeat, true) {
        app.studio.project.settings.repeat = !set.repeat;
    }
    if let Some(v) = c.whole(t!("играть с кадра"), c.at(x + 6.0, h - 36.0, 50.0, 14.0), Some(set.from).filter(|v| *v > 0)) {
        app.studio.project.settings.from = v.unwrap_or(0);
    }
    c.text(x + 60.0, h - 37.0, "-");
    if let Some(v) = c.whole(t!("играть до кадра"), c.at(x + 70.0, h - 36.0, 50.0, 14.0), Some(set.to).filter(|v| *v > 0)) {
        app.studio.project.settings.to = v.unwrap_or(0);
    }
    if c.check(x + 6.0, h - 19.0, 63.0, t!("отсюда"), set.start_here, true) {
        app.studio.project.settings.start_here = !set.start_here;
    }
    if c.check(x + 70.0, h - 19.0, 60.0, t!("там и стоп"), set.stop_here, true) {
        app.studio.project.settings.stop_here = !set.stop_here;
    }
    c.panel(c.at(x + 133.0, h - 78.0, 27.0, 75.0), c.colors.play(), t!("звук"));
    c.ui.painter().rect_filled(c.at(x + 135.0, h - 65.0, 22.0, 59.0), 0.0, Color32::from_gray(54));
    let volume = app.settings.volume;
    let bar = c.at(x + 135.0, h - 64.0, 22.0, 58.0);
    if let Some(v) = c.trackbar(t!("громкость"), bar, hundredths(volume), (0, 100), 2, true) {
        app.settings.volume = v as f32 / 100.0;
    }
}
