//! Новый вид: одна панель с разделами и списком, 3D с режимами поверх него,
//! инспектор выбранного и окно знакомства при первом запуске.

use std::sync::LazyLock;

use egui::{Align2, FontId, RichText, vec2};
use pmx_doc::names::Dictionary;
use pmx_doc::weights;

use super::customize::Scope;
use super::select::KINDS;
use super::*;
use crate::icons::{self, Icon};
use crate::panels::{Row, grouped};
use crate::props::section;
use crate::settings::{KeySet, Layout, NameView};
use crate::theme;

/// Режимы 3D-вида: вкладка, красит ли кисть веса, название и команда с её клавишами.
const MODES: [(Tab, bool, &str, &str, Icon); 7] = [
    (Tab::Info, false, "Обзор", "", Icon::Frame),
    (Tab::Vertices, false, "Вершины", "Работать с вершинами", Icon::Vertex),
    (Tab::Faces, false, "Грани", "Работать с гранями", Icon::Triangle),
    (Tab::Bones, false, "Кости", "Работать с костями", Icon::Bone),
    (Tab::Vertices, true, "Вес", "Кисть весов", Icon::Weight),
    (Tab::Bodies, false, "Тела", "Работать с телами", Icon::Body),
    (Tab::Joints, false, "Соединения", "Работать с соединениями", Icon::Joint),
];

/// Кнопки у левого края 3D-вида.
const SIDE_TOOLS: &[&str] = &[
    "Выбор щелчком",
    "Выбор рамкой",
    "Выбор обводкой",
    "Выбор кистью",
    "Выбор по граням",
    "Выбор кругом",
    "Мышь не выбирает",
    "",
    "Скрыть выбранное",
    "Показать только выбранное",
    "Показать всё скрытое",
];

/// Что показывать в 3D: справа налево, потому что панель прижата к правому краю.
const SHOWN: &[&str] = &[
    "Параметры отображения…",
    "Без перспективы",
    "",
    "Показывать манипулятор",
    "Показывать свою тень",
    "Показывать нормали",
    "Показывать рёбра",
    "Показывать соединения",
    "Показывать тела",
    "Показывать кости",
];

/// Клавиши набора «как в Blender».
pub(super) const BLENDER: &[(&str, &str, Scope)] = &[
    ("Манипулятор: двигать", "G", Scope::Any),
    ("Манипулятор: вращать", "R", Scope::Any),
    ("Манипулятор: растягивать", "S", Scope::Any),
    ("Показать выбранное", "Period", Scope::Any),
    ("Показать модель целиком", "Home", Scope::Any),
    ("Выбрать всё", "A", Scope::Any),
    ("Удалить выбранное", "X", Scope::Any),
    ("Скрыть выбранное", "H", Scope::Any),
    ("Показать всё скрытое", "Alt+H", Scope::Any),
    ("Показать только выбранное", "Shift+H", Scope::Any),
    ("Найти команду…", "F3", Scope::Any),
];

static DICTIONARY: LazyLock<Dictionary> = LazyLock::new(Dictionary::standard);

/// Имя и пояснение для строки списка — по тому, какие имена просили показывать.
/// Модель при этом не меняется.
pub(super) fn shown_name<'a>(view: NameView, name: &'a str, name_en: &'a str) -> (&'a str, String) {
    let english =
        || if name_en.is_empty() || name_en == name { DICTIONARY.translate(name).unwrap_or_default() } else { name_en.to_owned() };
    match view {
        NameView::Both => (name, english()),
        NameView::Original => (name, String::new()),
        NameView::English if name_en.is_empty() => (name, english()),
        NameView::English => (name_en, name.to_owned()),
    }
}

/// К чему ведёт строка «кто использует».
pub(super) enum Jump {
    Vertices(Vec<usize>),
    Objects(Tab, List, Vec<usize>),
}

/// Кто ссылается на выбранный объект.
pub(super) struct Uses {
    key: (u64, List, usize),
    rows: Vec<(&'static str, Jump)>,
}

impl Uses {
    fn find(pmx: &Pmx, key: (u64, List, usize)) -> Self {
        fn numbers<T>(items: &[T], test: impl Fn(&T) -> bool) -> Vec<usize> {
            items.iter().enumerate().filter(|(_, item)| test(item)).map(|(i, _)| i).collect()
        }
        let me = key.2 as i32;
        let objects = |title, tab: Tab, found| (title, Jump::Objects(tab, tab.list().unwrap_or(List::Bones), found));
        let framed = |item: pmx::FrameItem| objects("рамки", Tab::Frames, numbers(&pmx.display_frames, |f| f.items.contains(&item)));
        let mut rows = match key.1 {
            List::Bones => vec![
                ("вершины с весом", Jump::Vertices(numbers(&pmx.vertices, |v| weights::weight_of(&v.skinning, me) > 0.0))),
                objects("кости-потомки", Tab::Bones, numbers(&pmx.bones, |b| b.parent == me)),
                objects("наследуют движение", Tab::Bones, numbers(&pmx.bones, |b| b.has_inherit() && b.inherit_parent == me)),
                objects(
                    "цепочки IK",
                    Tab::Bones,
                    numbers(&pmx.bones, |b| {
                        b.flags.contains(pmx::BoneFlags::IK) && (b.ik.target == me || b.ik.links.iter().any(|l| l.bone == me))
                    }),
                ),
                objects("тела", Tab::Bodies, numbers(&pmx.rigid_bodies, |b| b.bone == me)),
                objects(
                    "морфы",
                    Tab::Morphs,
                    numbers(&pmx.morphs, |m| matches!(&m.offsets, MorphOffsets::Bone(o) if o.iter().any(|o| o.bone == me))),
                ),
                framed(pmx::FrameItem::Bone(me)),
            ],
            List::Bodies => vec![objects("соединения", Tab::Joints, numbers(&pmx.joints, |j| j.body_a == me || j.body_b == me))],
            List::Materials => vec![objects(
                "морфы",
                Tab::Morphs,
                numbers(&pmx.morphs, |m| matches!(&m.offsets, MorphOffsets::Material(o) if o.iter().any(|o| o.material == me))),
            )],
            List::Textures => vec![objects(
                "материалы",
                Tab::Materials,
                numbers(&pmx.materials, |m| m.texture == me || m.sphere == me || m.toon == pmx::Toon::Texture(me)),
            )],
            List::Morphs => vec![
                objects(
                    "морфы-группы",
                    Tab::Morphs,
                    numbers(
                        &pmx.morphs,
                        |m| matches!(&m.offsets, MorphOffsets::Group(o) | MorphOffsets::Flip(o) if o.iter().any(|o| o.morph == me)),
                    ),
                ),
                framed(pmx::FrameItem::Morph(me)),
            ],
            _ => Vec::new(),
        };
        rows.retain(|(_, jump)| match jump {
            Jump::Vertices(found) | Jump::Objects(_, _, found) => !found.is_empty(),
        });
        Self { key, rows }
    }
}

/// Кто ссылается на объект. Возвращает строку, по которой щёлкнули.
pub(super) fn uses_block(ui: &mut egui::Ui, cache: &mut Option<Uses>, model: &OpenModel, list: List, index: usize) -> Option<Jump> {
    let key = (model.doc.revision(), list, index);
    if cache.as_ref().is_none_or(|u| u.key != key) {
        *cache = Some(Uses::find(model.doc.pmx(), key));
    }
    let uses = cache.as_ref().filter(|u| !u.rows.is_empty())?;
    section(ui, t!("Где используется"));
    let mut go = None;
    for (at, (title, jump)) in uses.rows.iter().enumerate() {
        let (Jump::Vertices(found) | Jump::Objects(_, _, found)) = jump;
        let title = crate::i18n::tr(title);
        let count = grouped(found.len());
        let row =
            Row {
                index: None, name: title, detail: &count, depth: 0, on: false, main: false, label: Some(t!("Используют: {}", title))
            };
        if row.show(ui).on_hover_text(t!("Выбрать их")).clicked() {
            go = Some(at);
        }
    }
    go.and_then(|at| cache.take().map(|mut uses| uses.rows.swap_remove(at).1))
}

/// Одна кнопка из ряда «или — или».
fn segment(ui: &mut egui::Ui, on: bool, icon: Option<Icon>, title: &str, name: &str) -> egui::Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(title.to_owned(), font, egui::Color32::PLACEHOLDER);
    let mark = if icon.is_some() { 16.0 } else { 0.0 };
    let gap = if icon.is_some() && !title.is_empty() { 6.0 } else { 0.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + mark + gap + 16.0, 26.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    let v = ui.visuals();
    let color = if on { egui::Color32::WHITE } else { v.text_color() };
    if on {
        ui.painter().rect_filled(rect, 6.0, theme::accent(ui));
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 6.0, v.widgets.hovered.bg_fill);
    }
    let left = rect.left() + 8.0;
    if let Some(icon) = icon {
        icons::paint(
            ui.painter(),
            egui::Rect::from_center_size(egui::pos2(left + mark * 0.5, rect.center().y), vec2(mark, mark)),
            icon,
            color,
        );
    }
    ui.painter().galley(egui::pos2(left + mark + gap, rect.center().y - galley.size().y * 0.5), galley, color);
    response
}

/// Полоса инструментов поверх 3D-вида вдоль верхнего края `area`: слева или справа.
fn strip(ui: &mut egui::Ui, area: egui::Rect, right: bool, add: impl FnOnce(&mut egui::Ui)) {
    let row = area.with_max_y(area.top() + 34.0);
    let layout = if right { egui::Layout::right_to_left(egui::Align::Center) } else { egui::Layout::left_to_right(egui::Align::Center) };
    ui.scope_builder(egui::UiBuilder::new().max_rect(row).layout(layout), |ui| {
        theme::overlay(ui).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            add(ui);
        });
    });
}

/// Крупная надпись, которая не повторяет для программ чтения с экрана то, что рядом уже сказано.
fn big_name(ui: &mut egui::Ui, text: &str, size: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(size), ui.visuals().text_color());
    job.wrap = egui::text::TextWrapping::truncate_at_width(ui.available_width());
    let galley = ui.painter().layout_job(job);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y), egui::Sense::hover());
    ui.painter().galley(rect.min, galley, ui.visuals().text_color());
}

impl App {
    /// Цвет раздела: одинаковый у строки слева и у заголовка справа.
    fn tab_color(tab: Tab) -> Color32 {
        let [r, g, b] = match tab {
            Tab::Info | Tab::Check => [139, 148, 158],
            Tab::Materials => [198, 120, 221],
            Tab::Textures => [209, 154, 102],
            Tab::Vertices | Tab::Faces => [86, 182, 194],
            Tab::Bones => [240, 160, 75],
            Tab::Morphs => [224, 108, 117],
            Tab::Frames => [152, 195, 121],
            Tab::Bodies => [87, 171, 90],
            Tab::Joints => [97, 175, 239],
            Tab::SoftBodies => [190, 150, 230],
        };
        Color32::from_rgb(r, g, b)
    }

    /// Разделы модели: цветная метка, название и сколько в разделе объектов.
    pub(super) fn sections(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing.y = 1.0;
        for (tab, title) in Tab::ALL {
            if tab == Tab::SoftBodies && !self.settings.has(crate::settings::Module::Physics) {
                continue;
            }
            let title = crate::i18n::tr(title);
            let count = self.model.as_ref().and_then(|m| Self::count_of(tab, m));
            let on = self.tab == tab;
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), egui::Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, title));
            let v = ui.visuals();
            let painter = ui.painter();
            if on {
                painter.rect_filled(rect, 5.0, v.selection.bg_fill);
                painter.rect_filled(egui::Rect::from_min_size(rect.min, vec2(2.0, rect.height())), 1.0, theme::accent(ui));
            } else if response.hovered() {
                painter.rect_filled(rect, 5.0, v.faint_bg_color);
            }
            let text = if on { v.selection.stroke.color } else { v.text_color() };
            let mark = egui::Rect::from_center_size(rect.left_center() + vec2(13.0, 0.0), vec2(7.0, 7.0));
            painter.rect_filled(mark, 2.0, Self::tab_color(tab));
            painter.text(rect.left_center() + vec2(24.0, 0.0), Align2::LEFT_CENTER, title, FontId::proportional(13.5), text);
            if let Some(count) = count {
                let color = match (tab, count) {
                    (Tab::Check, _) => WARNING_COLOR,
                    (_, 0) => v.weak_text_color().gamma_multiply(0.6),
                    _ => text.gamma_multiply(0.85),
                };
                let place = rect.right_center() - vec2(8.0, 0.0);
                painter.text(place, Align2::RIGHT_CENTER, grouped(count), FontId::monospace(12.0), color);
            }
            if response.clicked() && !on {
                self.tab = tab;
                self.filter.clear();
            }
        }
        ui.add_space(4.0);
    }

    fn count_of(tab: Tab, model: &OpenModel) -> Option<usize> {
        let p = model.doc.pmx();
        match tab {
            Tab::Info => None,
            Tab::Vertices => Some(p.vertices.len()),
            Tab::Faces => Some(p.triangle_count()),
            Tab::Check => {
                Some(model.issues.iter().filter(|i| i.severity > Severity::Info).count() + model.notes().count()).filter(|n| *n > 0)
            }
            tab => tab.list().map(|list| list.len(p)),
        }
    }

    /// Под разделами: список раздела, а у вершин, граней и сведений — то, что
    /// помогает с ними работать; сами настройки стоят в инспекторе.
    pub(super) fn section_list(&mut self, ui: &mut egui::Ui) {
        let Some(model) = self.model.as_mut() else {
            ui.add_space(8.0);
            ui.weak(t!("Откройте модель через меню «Файл» или перетащите файл .pmx в окно."));
            return;
        };
        match self.tab {
            Tab::Info => {
                ui.add_space(6.0);
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| panels::summary(ui, model));
            }
            Tab::Vertices => {
                ui.add_space(6.0);
                ui.label(theme::caption(t!("Чей вес показан")));
                let view = self.settings.names;
                let bones = &model.doc.pmx().bones;
                let parents: Vec<i32> = bones.iter().map(|b| b.parent).collect();
                let mut pick = None;
                let rows = panels::tree(&parents);
                let height = ui.spacing().interact_size.y;
                egui::ScrollArea::vertical().id_salt("кости весов").auto_shrink(false).show_rows(ui, height, rows.len(), |ui, range| {
                    for &(i, depth) in &rows[range] {
                        let (name, detail) = shown_name(view, &bones[i].name, &bones[i].name_en);
                        let on = self.vertex_tools.bone == i as i32;
                        let row =
                            Row {
                                index: Some(i), name, detail: &detail, depth, on, main: false, label: Some(t!("Вес кости {}", name))
                            };
                        if row.show(ui).clicked() {
                            pick = Some(i as i32);
                        }
                    }
                });
                if let Some(bone) = pick {
                    self.vertex_tools.bone = bone;
                }
            }
            Tab::Faces => {
                ui.add_space(6.0);
                ui.label(theme::caption(t!("Материалы на виду")));
                let (clip, mut asked) = (model.material_clip.is_some(), Vec::new());
                panels::materials_tab(ui, model, &mut self.filter, false, &mut |ui| {
                    super::menus::of_list(ui, List::Materials, clip, &mut asked)
                });
                let ctx = ui.ctx().clone();
                self.grant(asked, &ctx);
            }
            _ => self.side_panel(ui),
        }
    }

    /// Инспектор: чем бы ни занимались, свойства всегда в одном месте.
    pub(super) fn inspector(&mut self, ui: &mut egui::Ui) {
        if self.model.is_none() {
            ui.weak(t!("Модель не открыта"));
            return;
        }
        {
            self.check_card(ui);
            ui.add_space(6.0);
            if self.is_posing() && self.tab == Tab::Bones && self.selected(List::Bones).is_some() {
                self.pose_form(ui);
                return;
            }
            let Some(model) = self.model.as_mut() else { return };
            let mut message = None;
            match self.tab {
                Tab::Info => {
                    ui.label(theme::caption(t!("Модель")));
                    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| props::info(ui, &mut model.doc));
                }
                Tab::Vertices => message = vertices::panel(ui, model, &mut self.vertex_tools),
                Tab::Faces => message = faces::panel(ui, model),
                tab if tab.list().is_some_and(|list| model.selection.get(list).primary().is_some()) => self.properties_body(ui),
                _ => {
                    ui.weak(t!("Выберите объект в списке или щелчком в 3D-виде — здесь появятся его свойства."));
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| panels::summary(ui, model));
                }
            }
            if let Some(message) = message {
                self.say(message);
            }
        }
    }

    /// Заголовок инспектора: вид и номер объекта, крупно имя, ниже — другое его имя.
    pub(super) fn object_title(&self, ui: &mut egui::Ui, kind: &str, list: List, index: usize) {
        let Some(pmx) = self.document().map(Document::pmx) else { return };
        use pmx_doc::names::{Language, names};
        let name = |language| names(pmx, list, language).get(index).cloned().unwrap_or_default();
        let (own, english) = if list == List::Textures {
            (pmx.textures[index].clone(), String::new())
        } else {
            (name(Language::Japanese), name(Language::English))
        };
        ui.horizontal(|ui| {
            let (mark, _) = ui.allocate_exact_size(vec2(7.0, 14.0), egui::Sense::hover());
            ui.painter().rect_filled(egui::Rect::from_center_size(mark.center(), vec2(7.0, 7.0)), 2.0, Self::tab_color(self.tab));
            ui.label(RichText::new(format!("{kind} №{index}")).small().weak());
        });
        big_name(ui, if own.is_empty() { t!("(без имени)") } else { &own }, 18.0);
        let (_, second) = shown_name(NameView::Both, &own, &english);
        if !second.is_empty() && list != List::Textures {
            ui.scope(|ui| {
                ui.visuals_mut().override_text_color = Some(ui.visuals().weak_text_color());
                big_name(ui, &second, 12.5);
            });
        }
    }

    /// Выбрать тех, кто ссылается на объект `index` списка `list`, и перейти к ним.
    pub(super) fn follow(&mut self, jump: Jump, list: List, index: usize) {
        match jump {
            Jump::Vertices(found) => {
                if list == List::Bones {
                    self.vertex_tools.bone = index as i32;
                }
                self.choose_vertices(|_| found);
                self.go_to(Tab::Vertices);
            }
            Jump::Objects(tab, list, found) => {
                self.select_many(list, &found);
                self.go_to(tab);
            }
        }
    }

    /// Несколько первых замечаний к модели внизу инспектора.
    fn check_card(&mut self, ui: &mut egui::Ui) {
        if self.tab == Tab::Check {
            return;
        }
        let Some(model) = &self.model else { return };
        let mut lines: Vec<String> =
            model.issues.iter().filter(|i| i.severity > Severity::Info).map(|i| crate::i18n::dynamic(&i.message)).collect();
        lines.extend(model.notes().map(|n| crate::i18n::dynamic(n)));
        if lines.is_empty() {
            return;
        }
        let mut open = false;
        egui::Panel::bottom("замечания").show(ui, |ui| {
            ui.add_space(6.0);
            let back = WARNING_COLOR.gamma_multiply(if ui.visuals().dark_mode { 0.12 } else { 0.25 });
            egui::Frame::new().fill(back).corner_radius(8.0).inner_margin(8.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let color = if ui.visuals().dark_mode { WARNING_COLOR } else { ui.visuals().text_color() };
                    ui.label(RichText::new(t!("Замечаний: {}", lines.len())).strong().color(color));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        open = ui.link(t!("Открыть проверку")).clicked();
                    });
                });
                for line in lines.iter().take(3) {
                    ui.add(egui::Label::new(RichText::new(line).size(12.0)).truncate()).on_hover_text(line);
                }
            });
            ui.add_space(6.0);
        });
        if open {
            self.go_to(Tab::Check);
        }
    }

    // ───────────────────────────── поверх 3D-вида ─────────────────────────────

    /// Всё, что лежит поверх 3D-вида: режимы, инструменты, что показано, кисть.
    pub(super) fn overlays(&mut self, ui: &mut egui::Ui, whole: egui::Rect) {
        self.corner_notes(ui, whole);
        if !self.settings.show_view_tools || whole.width() < 260.0 {
            return;
        }
        let area = whole.shrink(10.0);
        // Подписи режимов прячутся, когда вместе с правой полосой не влезают: остаётся подпись включённого.
        let font = egui::TextStyle::Button.resolve(ui.style());
        let text: f32 =
            MODES.iter().map(|m| ui.painter().layout_no_wrap(crate::i18n::tr(m.2).to_owned(), font.clone(), Color32::WHITE).size().x).sum();
        // Не хватает места на всё — уходят значки, потом и подписи.
        let room = area.width() - SHOWN.len() as f32 * 30.0 - 30.0 - MODES.len() as f32 * 18.0 - text;
        let (titles, marks) = (room > 0.0, !(0.0..MODES.len() as f32 * 22.0).contains(&room));
        let mut wish = None;
        strip(ui, area, false, |ui| {
            for (tab, brush, title, command, icon) in MODES {
                let name = crate::i18n::tr(title);
                let on = match tab {
                    Tab::Info => !KINDS.contains(&self.tab),
                    tab => self.tab == tab && (tab != Tab::Vertices || self.vertex_tools.brush == brush),
                };
                let keys = self.keys.of(command);
                let hint = if keys.is_empty() { name.to_owned() } else { format!("{name}   {keys}") };
                let shown = if titles || on { name } else { "" };
                if segment(ui, on, marks.then_some(icon), shown, &t!("Режим: {}", name)).on_hover_text(hint).clicked() {
                    wish = Some((tab, brush));
                }
            }
        });
        if let Some((tab, brush)) = wish {
            self.vertex_tools.brush = brush;
            if brush {
                self.brush_bone();
            }
            self.go_to(tab);
        }
        strip(ui, area, true, |ui| {
            let shown = if area.width() > 560.0 { SHOWN } else { &SHOWN[..2] };
            self.command_buttons(ui, shown.iter().copied());
        });
        if self.vertex_tools.brush && self.tab == Tab::Vertices {
            strip(ui, area.with_min_y(area.top() + 42.0), false, |ui| self.brush_bar(ui));
        }
        let place = egui::Rect::from_min_max(area.min + vec2(0.0, 84.0), area.max);
        if place.height() > 380.0 && KINDS.contains(&self.tab) {
            ui.scope_builder(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
                theme::overlay(ui).show(ui, |ui| {
                    ui.set_width(28.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    self.command_buttons(ui, SIDE_TOOLS.iter().copied());
                });
            });
        }
    }

    /// Кисть включили: поверхность закрашивается, а красит она кость, с которой только что работали.
    pub(super) fn brush_bone(&mut self) {
        self.vertex_tools.heat = true;
        if let Some(bone) = self.selected(List::Bones).filter(|_| self.tab == Tab::Bones || self.vertex_tools.bone < 0) {
            self.vertex_tools.bone = bone as i32;
        }
    }

    /// Полоса кисти весов: чья это кость, что делает кисть, какого она размера.
    fn brush_bar(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = 6.0;
        let bone = usize::try_from(self.vertex_tools.bone).ok();
        let name = bone.and_then(|i| self.document()?.pmx().bones.get(i)).map(|b| b.name.clone());
        match name {
            Some(name) => ui.label(RichText::new(t!("Вес: {}", name)).strong()),
            None => ui.colored_label(WARNING_COLOR, t!("Выберите кость в списке слева")),
        };
        ui.separator();
        let tools = &mut self.vertex_tools;
        for (mode, title) in [
            (BrushMode::Add, t!("Прибавлять")),
            (BrushMode::Subtract, t!("Убавлять")),
            (BrushMode::Blend, t!("Доводить")),
            (BrushMode::Smooth, t!("Сглаживать")),
        ] {
            if segment(ui, tools.brush_mode == mode, None, title, &t!("Кисть: {}", title)).clicked() {
                tools.brush_mode = mode;
            }
        }
        ui.separator();
        ui.add(egui::DragValue::new(&mut tools.brush_radius).range(4.0..=300.0).speed(1.0).fixed_decimals(0).prefix(t!("Радиус ")));
        ui.add(egui::DragValue::new(&mut tools.brush_strength).range(0.01..=1.0).speed(0.01).fixed_decimals(2).prefix(t!("Нажим ")));
        if tools.brush_mode == BrushMode::Blend {
            ui.add(egui::DragValue::new(&mut tools.weight).range(0.0..=1.0).speed(0.01).fixed_decimals(2).prefix(t!("До веса ")));
        }
    }

    /// Подписи в нижних углах и всплывающее сообщение. Мышь сквозь них проходит.
    fn corner_notes(&self, ui: &egui::Ui, whole: egui::Rect) {
        let Some(model) = &self.model else { return };
        let (text, weak) = (ui.visuals().text_color(), ui.visuals().weak_text_color());
        let painter = ui.painter().with_clip_rect(whole);
        let frame = theme::overlay(ui);
        let plate = |rect: egui::Rect| {
            painter.rect(rect, 8.0, frame.fill, frame.stroke, egui::StrokeKind::Inside);
        };

        let hint = painter.layout(self.mouse_hint().to_owned(), FontId::proportional(11.5), weak, (whole.width() * 0.62).max(200.0));
        let chosen = self.chosen_text(model);
        let title = (!chosen.is_empty()).then(|| painter.layout_no_wrap(chosen, FontId::proportional(13.5), text));
        let title_size = title.as_ref().map_or(vec2(0.0, 0.0), |g| g.size() + vec2(0.0, 3.0));
        let size = vec2(hint.size().x.max(title_size.x), hint.size().y + title_size.y) + vec2(20.0, 12.0);
        let rect = egui::Rect::from_min_size(whole.left_bottom() + vec2(10.0, -10.0 - size.y), size);
        plate(rect);
        if let Some(title) = title {
            painter.galley(rect.min + vec2(10.0, 6.0), title, text);
        }
        painter.galley(rect.min + vec2(10.0, 6.0 + title_size.y), hint, weak);

        let pose = match &self.playback {
            Some(p) if p.manual => t!("Поза").to_owned(),
            Some(p) => t!("Кадр {}", p.frame.round() as i64),
            None => t!("Исходная поза").to_owned(),
        };
        let camera = if self.camera.is_flat() { t!("без перспективы") } else { t!("перспектива") };
        let note = painter.layout_no_wrap(format!("{pose} · {camera}"), FontId::proportional(11.5), weak);
        let size = note.size() + vec2(20.0, 12.0);
        let corner = egui::Rect::from_min_size(whole.right_bottom() - vec2(10.0, 10.0) - size, size);
        if corner.left() > rect.right() + 6.0 {
            plate(corner);
            painter.galley(corner.min + vec2(10.0, 6.0), note, weak);
        }

        if let Some((notice, _)) = &self.notice {
            let galley = painter.layout(crate::i18n::dynamic(notice), FontId::proportional(13.5), text, whole.width() * 0.7);
            let size = galley.size() + vec2(28.0, 18.0);
            let toast = egui::Rect::from_center_size(egui::pos2(whole.center().x, rect.top() - 16.0 - size.y * 0.5), size);
            painter.rect(toast, 8.0, frame.fill.to_opaque(), egui::Stroke::new(1.0, theme::accent(ui)), egui::StrokeKind::Inside);
            painter.galley(toast.min + vec2(14.0, 9.0), galley, text);
        }
    }

    /// Что сейчас выбрано, одной строкой.
    fn chosen_text(&self, model: &OpenModel) -> String {
        if matches!(self.tab, Tab::Vertices | Tab::Faces | Tab::Info) {
            let count = model.vertex_selection.iter().filter(|v| **v).count();
            return if count == 0 { String::new() } else { t!("Выбрано вершин: {}", grouped(count)) };
        }
        let Some(list) = self.tab.list() else { return String::new() };
        let picked = model.selection.get(list);
        let Some(index) = picked.primary() else { return String::new() };
        let name = if list == List::Textures {
            model.doc.pmx().textures.get(index).cloned()
        } else {
            pmx_doc::names::names(model.doc.pmx(), list, pmx_doc::names::Language::Japanese).get(index).cloned()
        };
        let name = format!("{} · №{index}", name.unwrap_or_default());
        if picked.len() > 1 { t!("{} и ещё {}", name, picked.len() - 1) } else { name }
    }

    /// Строка состояния: файл, формат, размер модели, шаги отмены.
    pub(super) fn model_status(&mut self, ui: &mut egui::Ui) {
        let Some(model) = &self.model else { return };
        let p = model.doc.pmx();
        let triangles = grouped(p.triangle_count());
        let steps = egui::Button::new(egui::RichText::new(t!("Отмен: {}", self.undo_count())).weak()).frame(false);
        let history = ui.add(steps).on_hover_text(t!("Открыть историю изменений")).clicked();
        ui.separator();
        ui.weak(t!("{} верш. · {} тр.", grouped(p.vertices.len()), triangles));
        ui.separator();
        ui.weak(format!("PMX {:.1}", p.header.version));
        ui.separator();
        ui.weak(model.display_name());
        if history {
            self.show_timeline();
        }
    }

    // ───────────────────────────── знакомство ─────────────────────────────

    /// Окно первого запуска: вид, клавиши, имена и куда делось привычное.
    pub(super) fn welcome_ui(&mut self, ctx: &egui::Context) {
        if !self.windows.welcome {
            return;
        }
        let mut next = self.settings.clone();
        let (mut open, mut done) = (true, false);
        egui::Window::new(t!("Знакомство"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .fixed_size(vec2(820.0, 470.0))
            .show(ctx, |ui| {
                ui.heading(t!("Работали в PMX Editor? Оставим руки там, где они привыкли."));
                ui.weak(t!("Всё это потом меняется в меню «Вид» → «Настройка интерфейса»."));
                ui.add_space(10.0);
                ui.columns(2, |columns| {
                    let ui = &mut columns[0];
                    ui.strong(t!("Расположение"));
                    ui.horizontal(|ui| {
                        for (layout, title, name) in [
                            (Layout::Legacy, t!("Как в PMX Editor"), t!("Выбрать прежний вид")),
                            (Layout::New, t!("Новое"), t!("Выбрать новый вид")),
                        ] {
                            if layout_card(ui, next.layout == layout, layout, title, name).clicked() {
                                next.layout = layout;
                            }
                        }
                    });
                    ui.weak(match next.layout {
                        Layout::Legacy => t!("Вкладки сверху, те же меню и кнопки «В П К С З», что и раньше."),
                        Layout::New => t!("Разделы слева, 3D-вид в середине с режимами поверх, свойства справа."),
                    });
                    ui.add_space(8.0);
                    key_sets(ui, &mut next);
                    ui.add_space(8.0);
                    name_views(ui, &mut next);
                    ui.add_space(8.0);
                    ui.strong(t!("Язык"));
                    ui.horizontal_wrapped(|ui| {
                        for (code, name) in crate::i18n::languages() {
                            ui.selectable_value(&mut next.language, code, name);
                        }
                    });

                    let ui = &mut columns[1];
                    ui.strong(t!("Где теперь привычное"));
                    ui.add_space(2.0);
                    let old = next.layout == Layout::Legacy;
                    let key = |title| match self.keys.of(title) {
                        "" => t!("Ctrl+P и название команды").to_owned(),
                        keys => t!("Клавиша {}", keys),
                    };
                    let (brush, masking) = (key("Кисть весов"), key("Маскировка…"));
                    let faint = ui.visuals().weak_text_color();
                    for (was, what, now) in [
                        (
                            "TransformView",
                            t!("отдельное окно позы"),
                            if old { t!("Кнопка «Режим позы» над 3D-видом") } else { t!("Меню «Поза» → «Режим позы»") },
                        ),
                        (
                            t!("Проверка PMX"),
                            t!("проверка модели"),
                            if old { t!("Файл → Проверка PMX") } else { t!("Раздел «Проверка» и карточка справа внизу") },
                        ),
                        (t!("Кисть весов"), t!("рисование весов"), if old { &brush } else { t!("Режим «Вес» над 3D-видом") }),
                        (t!("Маскировка"), t!("скрыть лишнее"), if old { &masking } else { t!("Кнопки с глазом слева в 3D-виде") }),
                        (t!("Плагины"), t!("дополнения"), t!("Меню «Плагины»: сценарии Rhai")),
                        ("CSV", t!("правка таблицей"), t!("Ctrl+C и Ctrl+V на строках списка")),
                    ] {
                        ui.horizontal_top(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(150.0);
                                ui.spacing_mut().item_spacing.y = 0.0;
                                ui.label(was);
                                ui.label(RichText::new(what).size(11.5).color(faint));
                            });
                            ui.label(RichText::new("→").color(theme::accent(ui)));
                            ui.add(egui::Label::new(now).wrap());
                        });
                        ui.add_space(2.0);
                    }
                    ui.add_space(4.0);
                    ui.weak(t!("Не нашли команду? Ctrl+P ищет её по новому и по старому названию, а заодно находит кости, морфы и материалы по имени."));
                });
                ui.add_space(10.0);
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(t!("Папка MMD с toon-текстурами…")).clicked()
                        && let Some(folder) = sabi_ui::files::FileDialog::new().pick_folder()
                    {
                        next.toon_folder = Some(folder);
                    }
                    if next.toon_folder.is_some() {
                        ui.weak(t!("папка указана"));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let start = egui::Button::new(RichText::new(t!("Начать работу")).strong().color(Color32::WHITE)).fill(theme::accent(ui));
                        done = ui.add(start.min_size(vec2(130.0, 30.0))).clicked();
                    });
                });
            });
        if done || !open {
            self.windows.welcome = false;
            next.welcomed = true;
        }
        if next != self.settings {
            self.change_settings(next, ctx);
        }
    }
}

/// Выбор набора клавиш.
pub(super) fn key_sets(ui: &mut egui::Ui, next: &mut Settings) {
    ui.strong(t!("Набор клавиш"));
    ui.horizontal_wrapped(|ui| {
        for (set, title) in [
            (KeySet::ByLayout, t!("по расположению")),
            (KeySet::PmxEditor, "PMX Editor"),
            (KeySet::New, t!("новые")),
            (KeySet::Blender, "Blender"),
        ] {
            if ui.selectable_label(next.key_set == set, title).clicked() {
                // Средняя кнопка в Blender вращает: набор клавиш без неё был бы половинчатым.
                next.mouse.swap = set == KeySet::Blender || (next.mouse.swap && next.key_set != KeySet::Blender);
                next.key_set = set;
            }
        }
    });
}

/// Какие имена показывать в списках.
pub(super) fn name_views(ui: &mut egui::Ui, next: &mut Settings) {
    ui.strong(t!("Имена в списках"));
    ui.horizontal_wrapped(|ui| {
        for (view, title) in
            [(NameView::Both, t!("имя и перевод")), (NameView::Original, t!("только имя")), (NameView::English, t!("английские"))]
        {
            ui.selectable_value(&mut next.names, view, title);
        }
    });
    ui.weak(t!("Файл не меняется: это только показ."));
}

/// Карточка с рисунком расположения.
fn layout_card(ui: &mut egui::Ui, on: bool, layout: Layout, title: &str, name: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(188.0, 128.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
    let v = ui.visuals();
    let stroke = if on { egui::Stroke::new(2.0, theme::accent(ui)) } else { egui::Stroke::new(1.0, v.widgets.hovered.bg_fill) };
    let painter = ui.painter();
    painter.rect(rect, 8.0, v.extreme_bg_color, stroke, egui::StrokeKind::Inside);
    let sheet = egui::Rect::from_min_max(rect.min + vec2(10.0, 10.0), rect.max - vec2(10.0, 30.0));
    let block = |x0: f32, y0: f32, x1: f32, y1: f32, color: Color32| {
        let at = |x: f32, y: f32| sheet.min + vec2(sheet.width() * x, sheet.height() * y);
        painter.rect_filled(egui::Rect::from_min_max(at(x0, y0), at(x1, y1)).shrink(1.0), 2.0, color);
    };
    let (panel, strong, scene) = (v.widgets.inactive.bg_fill, v.widgets.hovered.bg_fill, v.faint_bg_color);
    match layout {
        Layout::Legacy => {
            block(0.0, 0.0, 1.0, 0.12, panel);
            (0..7).for_each(|i| block(i as f32 * 0.075, 0.14, (i + 1) as f32 * 0.075, 0.26, strong));
            block(0.0, 0.28, 0.24, 1.0, panel);
            block(0.24, 0.28, 0.53, 1.0, panel);
            block(0.55, 0.14, 1.0, 0.84, scene);
            block(0.55, 0.86, 1.0, 1.0, strong);
        }
        Layout::New => {
            block(0.0, 0.0, 1.0, 0.12, panel);
            block(0.0, 0.14, 0.22, 0.52, strong);
            block(0.0, 0.54, 0.22, 1.0, panel);
            block(0.24, 0.14, 0.74, 1.0, scene);
            block(0.27, 0.19, 0.55, 0.3, theme::accent(ui));
            block(0.27, 0.36, 0.31, 0.8, strong);
            block(0.76, 0.14, 1.0, 1.0, panel);
        }
    }
    painter.text(rect.center_bottom() - vec2(0.0, 15.0), Align2::CENTER_CENTER, title, FontId::proportional(13.5), v.text_color());
    response
}
