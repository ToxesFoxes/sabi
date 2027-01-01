//! Окна программы: те же, что в MMD, общие для обоих видов.

use std::path::PathBuf;

use eframe::egui::{self, Align2, DragValue, Ui, vec2};
use mmd_scene::{BoneRef, Id, Outer, Places, Resolution, ShowValue, Target};
use pmx_render::glam::Vec3;

use sabi_ui::layouts;

use crate::app::App;
use crate::command::Command;
use crate::files::{self, Question};
use crate::i18n::{own, shown};
use crate::mapping::Mapping;
use crate::settings::Look;

/// Что сделать после вопроса о несохранённом проекте.
#[derive(Clone, Debug)]
pub enum After {
    New,
    /// Спросить, какой проект открыть.
    Ask,
    Open(PathBuf),
    Exit,
}

/// Куда привязать кость и как она потом стоит.
#[derive(Clone)]
pub struct Outside {
    /// Чья это таблица.
    pub model: Id,
    /// Строка таблицы: ноль — «root», дальше кости по `Asset::parentable`.
    pub row: usize,
    /// Таблица внешних родителей, пока её не записали, — только копия.
    pub show: ShowValue,
    /// Где всё стояло, когда окно открылось.
    pub places: Places,
    /// Что-то записали: закрываясь, окно вернёт позу по ключам.
    pub written: bool,
}

impl Outside {
    fn new(app: &App) -> Option<Self> {
        let m = app.studio.model()?;
        let row = m.asset.slot(m.active).map_or(usize::from(!m.asset.parentable.is_empty()), |slot| slot + 1);
        Some(Self { model: m.id, row, show: m.now.show.clone(), places: app.stage.places(), written: false })
    }

    pub fn outer(&self) -> Outer {
        self.row.checked_sub(1).map_or(self.show.root, |slot| self.show.parents.get(slot).copied().unwrap_or_default())
    }

    pub fn set_outer(&mut self, outer: Outer) {
        let place = self.row.checked_sub(1).map_or(Some(&mut self.show.root), |slot| self.show.parents.get_mut(slot));
        place.into_iter().for_each(|p| *p = outer);
    }
}

#[derive(Clone)]
pub struct Stretch {
    pub from: u32,
    pub to: u32,
    pub by: f32,
    pub kinds: [bool; 3],
}

#[allow(clippy::large_enum_variant)] // окон открыто одно-два, коробка тут ничего не бережёт
pub enum Dialog {
    Message(String),
    /// Окно сообщения прежнего вида: `ask` — с кнопкой «отмена».
    Box {
        title: String,
        text: String,
        ask: Option<crate::ask::Ask>,
    },
    About,
    /// Условия автора модели.
    Terms {
        name: String,
        text: String,
    },
    Missing(Question),
    Unsaved(After),
    /// Удалить модель (или аксессуар).
    Delete(bool),
    Numeric,
    Bias([f32; 3]),
    Stretch(Stretch),
    ScreenSize([u32; 2]),
    PasteAt(u32),
    ShiftLips(i32),
    Blink(u32, u32),
    ScaleCamera([(f32, f32); 8]),
    ScaleBones([(f32, f32); 6]),
    ScaleMorphs((f32, f32)),
    GroundShadow,
    EdgeWidth,
    EdgeColor,
    Backdrop(bool),
    Accessories,
    /// Порядок рисования или, если `true`, расчёта.
    Order(bool),
    Gravity,
    PhysicsKeys,
    Outside(Outside),
    Names(String),
    Toons,
    Rig(crate::rig::Rig),
    Video(crate::export::Plan),
    Settings,
    Effects(Mapping),
    EffectLog,
    /// Код эффекта словами.
    EffectCode(String),
    /// Имя макета: новое или, если назван прежний макет, вместо прежнего.
    /// Имя макета или его удаление.
    Layout(layouts::Question),
}

impl Dialog {
    /// Пока открыто такое окно, клавиши программы молчат, а у прежнего вида молчит и мышь.
    pub fn waits(&self, legacy: bool) -> bool {
        if legacy {
            return !matches!(
                self,
                Dialog::Gravity
                    | Dialog::GroundShadow
                    | Dialog::EdgeWidth
                    | Dialog::EdgeColor
                    | Dialog::Names(_)
                    | Dialog::Rig(_)
                    | Dialog::Effects(_)
                    | Dialog::EffectLog
                    | Dialog::Backdrop(_)
                    | Dialog::Settings
            );
        }
        matches!(
            self,
            Dialog::Message(_)
                | Dialog::Box { .. }
                | Dialog::About
                | Dialog::Terms { .. }
                | Dialog::Missing(_)
                | Dialog::Unsaved(_)
                | Dialog::Delete(_)
                | Dialog::Video(_)
                | Dialog::Layout(_)
        )
    }

    pub fn stretch(app: &App) -> Self {
        let (from, to) = app.timeline.range;
        // Пустое поле в MMD — ноль.
        let last = if app.is_legacy() { 0 } else { app.studio.project.last_frame() };
        Dialog::Stretch(Stretch { from: from.unwrap_or(0), to: to.unwrap_or(last), by: 1.0, kinds: [true; 3] })
    }

    pub fn outside(app: &App) -> Option<Self> {
        Outside::new(app).map(Dialog::Outside)
    }

    pub fn video(app: &App) -> Self {
        Dialog::Video(crate::export::Plan::new(app))
    }

    /// Названия окон MMD: они не всегда те же, что у пунктов меню.
    fn legacy_title(&self, app: &App) -> String {
        match self {
            Dialog::Numeric if app.studio.target == Target::Stage => t!("числа (камера)").into(),
            Dialog::Numeric => t!("числа (кость)").into(),
            Dialog::Accessories => t!("окно аксессуаров").into(),
            Dialog::Order(false) => t!("окно порядка рисования").into(),
            Dialog::Names(_) => t!("английские имена (латиницей, Enter — принять)").into(),
            Dialog::Blink(..) => t!("моргание").into(),
            Dialog::ShiftLips(_) => t!("на сколько кадров сдвинуть").into(),
            Dialog::Video(_) => t!("вывод AVI").into(),
            Dialog::Stretch(_) => t!("растянуть или сжать").into(),
            Dialog::Missing(q) if q.is_blunt() => t!("чтение файла").into(),
            Dialog::Missing(_) => t!("загрузка pmm").into(),
            Dialog::Effects(_) => t!("назначение файлов эффектов").into(),
            Dialog::EffectLog => "MMEffect Log".into(),
            Dialog::Bias(_) => own!("окно", "сместить ключи центра").into(),
            Dialog::ScreenSize(_) => own!("окно", "размер картинки").into(),
            Dialog::EdgeWidth => own!("окно", "толщина контура").into(),
            Dialog::ScaleBones(_) => own!("окно", "поправить место и углы ключей костей").into(),
            Dialog::Order(true) => own!("окно", "порядок расчёта моделей").into(),
            Dialog::Toons => own!("окно", "картинки теней (toon)").into(),
            Dialog::Rig(_) => own!("окно", "физика модели").into(),
            Dialog::Outside(_) => own!("окно", "привязка к чужой кости").into(),
            _ => self.title(),
        }
    }

    fn title(&self) -> String {
        use Command as C;
        match self {
            Dialog::Message(_) => crate::app::APP_NAME.into(),
            Dialog::Box { title, .. } => title.clone(),
            Dialog::About => C::About.label().into(),
            Dialog::Terms { name, .. } => name.clone(),
            Dialog::Missing(_) => t!("файл не найден").into(),
            Dialog::Unsaved(_) => t!("проект не сохранён").into(),
            Dialog::Delete(model) => if *model { C::DeleteModel } else { C::DeleteAccessory }.label().into(),
            Dialog::Numeric => C::NumericInput.label().into(),
            Dialog::Bias(_) => C::BiasCenter.label().into(),
            Dialog::Stretch(_) => C::Stretch.label().into(),
            Dialog::ScreenSize(_) => C::ScreenSize.label().into(),
            Dialog::PasteAt(_) => C::PasteElsewhere.label().into(),
            Dialog::ShiftLips(_) => C::ShiftLips.label().into(),
            Dialog::Blink(..) => C::Blink.label().into(),
            Dialog::ScaleCamera(_) => C::ScaleCamera.label().into(),
            Dialog::ScaleBones(_) => C::ScaleBones.label().into(),
            Dialog::ScaleMorphs(_) => C::ScaleMorphs.label().into(),
            Dialog::GroundShadow => C::GroundShadowColor.label().into(),
            Dialog::EdgeWidth => C::EdgeWidth.label().into(),
            Dialog::EdgeColor => C::EdgeColor.label().into(),
            Dialog::Backdrop(video) => if *video { C::LoadBackVideo } else { C::LoadBackPicture }.label().into(),
            Dialog::Accessories => C::Accessories.label().into(),
            Dialog::Order(calc) => if *calc { C::CalcOrder } else { C::DrawOrder }.label().into(),
            Dialog::Gravity => C::Gravity.label().into(),
            Dialog::PhysicsKeys => C::ChangePhysicsKeys.label().into(),
            Dialog::Outside(_) => C::OutsideParent.label().into(),
            Dialog::Names(_) => C::EnglishNames.label().into(),
            Dialog::Toons => C::ToonTextures.label().into(),
            Dialog::Rig(_) => C::PhysicsModel.label().into(),
            Dialog::Video(_) => C::ExportVideo.label().into(),
            Dialog::Settings => C::Settings.label().into(),
            Dialog::Effects(_) => C::EffectMapping.label().into(),
            Dialog::EffectLog => C::EffectsLog.label().into(),
            Dialog::EffectCode(_) => t!("код эффекта").into(),
            Dialog::Layout(question) => layouts::heading::<crate::layouts::Dance>(question),
        }
    }
}

/// Кнопки внизу окна. Возвращает нажатую.
fn buttons(ui: &mut Ui, labels: &[&str]) -> Option<usize> {
    ui.add_space(6.0);
    ui.horizontal(|ui| labels.iter().position(|label| ui.add(egui::Button::new(*label).min_size(egui::vec2(72.0, 0.0))).clicked())).inner
}

fn number(ui: &mut Ui, value: &mut f32, speed: f32) -> egui::Response {
    ui.add(DragValue::new(value).speed(speed).max_decimals(3).min_decimals(1))
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let mut open = std::mem::take(&mut app.dialogs);
    let mut index = 0;
    let legacy = app.is_legacy();
    let mut busy = false;
    // Окно толщины контура MMD закрывает, когда выбирают камеру.
    if legacy && app.studio.model().is_none() {
        open.retain(|dialog| {
            let stay = !matches!(dialog, Dialog::EdgeWidth);
            if !stay {
                crate::sheets::forget(ctx, dialog);
            }
            stay
        });
    }
    // Сообщение стоит поверх окна, которое его вызвало.
    if legacy {
        open.retain_mut(|dialog| {
            index += 1;
            if busy || !matches!(dialog, Dialog::Message(_) | Dialog::Box { .. }) {
                return true;
            }
            busy = one(app, ctx, dialog, index);
            busy
        });
    }
    open.retain_mut(|dialog| {
        index += 1;
        // В прежнем виде ответа ждёт одно окно: остальные выходят следом.
        if legacy && dialog.waits(true) && std::mem::replace(&mut busy, true) {
            return true;
        }
        one(app, ctx, dialog, index)
    });
    sabi_ui::pane::hold(ctx, busy);
    // Второе такое же окно не нужно: остаётся открытое, но с новым содержимым.
    for new in std::mem::take(&mut app.dialogs) {
        let same = |d: &Dialog| std::mem::discriminant(d) == std::mem::discriminant(&new);
        if !matches!(new, Dialog::Message(_) | Dialog::Box { .. } | Dialog::Terms { .. } | Dialog::Missing(_)) {
            open.retain(|d| !same(d));
        }
        open.push(new);
    }
    app.dialogs = open;
}

/// Открыть окно, которое у MME одно на программу: прежний вид вместо второго выносит вперёд открытое.
pub(crate) fn open_once(app: &mut App, ctx: &egui::Context, dialog: Dialog) {
    let kind = std::mem::discriminant(&dialog);
    if !app.is_legacy() || !app.dialogs.iter().any(|d| std::mem::discriminant(d) == kind) {
        app.dialogs.push(dialog);
        return;
    }
    if sabi_ui::pane::is_apart(ctx) {
        ctx.send_viewport_cmd_to(egui::ViewportId(egui::Id::unique(("окно", kind))), egui::ViewportCommand::Focus);
    } else {
        ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, egui::Id::unique(("окно", 0usize, kind))));
    }
}

/// Открыто ли в этом окне меню: тогда Esc закрывает его, а не окно.
pub(crate) fn in_menu(ctx: &egui::Context, dialog: &Dialog) -> bool {
    matches!(dialog, Dialog::Effects(_)) && egui::Popup::is_any_open(ctx)
}

/// Окна со списками растягиваются за край; число — размер, с которым они открываются.
fn stretches(dialog: &Dialog, legacy: bool) -> Option<egui::Vec2> {
    match dialog {
        Dialog::EffectLog if legacy => Some(vec2(482.0, 331.0)),
        Dialog::EffectCode(_) => Some(vec2(482.0, 331.0)),
        Dialog::Effects(_) => Some(vec2(576.0, 408.0)),
        Dialog::EffectLog => Some(vec2(540.0, 340.0)),
        Dialog::Terms { .. } => Some(vec2(460.0, 420.0)),
        _ => None,
    }
}

/// Что MMD говорит о ненайденном аксессуаре или модели проекта прежнего вида.
fn lost(question: &Question) -> String {
    let path = &question.missing.path;
    if let Some(name) = &question.missing.old {
        return t!("Не открывается файл модели: {}\n\nВыберите ту же самую модель.", name);
    }
    t!("Не открывается файл: {}\n\nВыберите аксессуар {}.", path.display(), files::name(path))
}

/// Спросить файл вместо ненайденного. Без него MMD проект не открывает.
fn replace_lost(app: &mut App, question: &Question) {
    let name = files::name(&question.missing.path);
    let _ = question.answer.send(app.pick_missing(question.missing.accessory, &name).map_or(Resolution::Cancel, Resolution::Use));
}

/// Нарисовать окно. `false` — оно закрыто.
fn one(app: &mut App, ctx: &egui::Context, dialog: &mut Dialog, index: usize) -> bool {
    let mut stay = true;
    let mut keep = true;
    let legacy = app.is_legacy();
    let menu = in_menu(ctx, dialog);
    let title = if legacy { dialog.legacy_title(app) } else { dialog.title() };
    // У Windows такие окна уже есть.
    let shown = match dialog {
        Dialog::Message(text) if legacy => sabi_ui::native::message(&title, text, false),
        Dialog::Box { text, ask, .. } => sabi_ui::native::message(&title, text, ask.is_some()),
        _ => None,
    };
    // О таких файлах MMD предупреждает и сразу открывает выбор файла.
    if let Dialog::Missing(question) = dialog
        && question.is_blunt()
        && legacy
        && sabi_ui::native::message(&title, &lost(question), false).is_some()
    {
        replace_lost(app, question);
        return false;
    }
    if let Some(yes) = shown {
        if let Dialog::Box { ask, .. } = dialog
            && let Some(ask) = ask.take()
        {
            app.answered(ask, yes, ctx);
        }
        return false;
    }
    if sabi_ui::pane::is_apart(ctx) {
        return apart(app, ctx, dialog, &title);
    }
    let mut window = egui::Window::new(&title)
        .id(egui::Id::unique(("окно", if stretches(dialog, legacy).is_some() { 0 } else { index }, std::mem::discriminant(dialog))))
        .collapsible(false)
        .resizable(false)
        .pivot(Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center());
    if let Some(size) = stretches(dialog, legacy) {
        let room = ctx.content_rect().shrink(12.0);
        window = window.resizable(true).default_size(size.min(room.size())).min_size(size.min(vec2(300.0, 160.0))).max_size(room.size());
    }
    if let Dialog::Effects(Mapping { wide: true, .. }) = dialog {
        window = window.pivot(Align2::LEFT_TOP).fixed_rect(ctx.content_rect().shrink(12.0));
    }
    if !matches!(dialog, Dialog::Missing(_) | Dialog::Unsaved(_)) {
        window = window.open(&mut stay);
    }
    let rig = matches!(dialog, Dialog::Rig(_));
    if app.settings.look == Look::Legacy || rig {
        let mut edge = egui::Frame::window(&ctx.global_style()).inner_margin(0.0);
        if rig || matches!(dialog, Dialog::Effects(_)) {
            // Окно физики в обоих видах одно, светлое.
            edge = edge.fill(egui::Color32::from_gray(240));
        }
        let mut closed = false;
        window.title_bar(false).frame(edge).show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            closed = crate::sheets::frame(ui, &title, |ui| {
                keep = crate::sheets::show(app, ui, dialog)
                    .unwrap_or_else(|| egui::Frame::NONE.inner_margin(12.0).show(ui, |ui| body(app, ui, dialog)).inner);
            });
        });
        stay = !closed || matches!(dialog, Dialog::Missing(_) | Dialog::Unsaved(_));
    } else {
        window.show(ctx, |ui| keep = body(app, ui, dialog));
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !matches!(dialog, Dialog::Missing(_)) && !menu {
        keep = false;
    }
    if !(keep && stay)
        && let Dialog::Gravity | Dialog::Numeric = dialog
    {
        ctx.request_repaint();
    }
    if !(keep && stay) {
        refuse(app, ctx, dialog);
        crate::sheets::forget(ctx, dialog);
    }
    keep && stay
}

/// Окно закрылось. С вопросом, закрытое крестиком или Esc, — это «отмена».
fn refuse(app: &mut App, ctx: &egui::Context, dialog: &mut Dialog) {
    if let Dialog::Box { ask, .. } = dialog
        && let Some(ask) = ask.take()
    {
        app.answered(ask, false, ctx);
    }
    if let Dialog::Effects(mapping) = dialog {
        mapping.cancel(app);
    }
    if let Dialog::Outside(o) = dialog
        && app.is_legacy()
        && o.written
    {
        app.studio.refresh();
    }
    // Незаписанное притяжение пропадает вместе с окном.
    if let Dialog::Gravity = dialog
        && app.is_legacy()
    {
        let (frame, project) = (app.studio.frame(), &mut app.studio.project);
        project.gravity_now = project.gravity.at_by(frame, true);
    }
}

/// То же отдельным окном Windows.
fn apart(app: &mut App, ctx: &egui::Context, dialog: &mut Dialog, title: &str) -> bool {
    let (mut stay, mut keep) = (true, true);
    let id = egui::Id::unique(("окно", std::mem::discriminant(dialog)));
    let fill = egui::Frame::NONE.fill(egui::Color32::from_gray(240));
    let mut window = sabi_ui::pane::Window::new(title).id(id).open(&mut stay).dialog().frame(fill).resizable(false);
    if let Some(size) = stretches(dialog, app.is_legacy()) {
        window = window.resizable(true).default_size(size);
    }
    window.show(ctx, |ui| {
        let menu = in_menu(ui.ctx(), dialog);
        ui.spacing_mut().item_spacing.y = 3.0;
        keep = crate::sheets::show(app, ui, dialog)
            .unwrap_or_else(|| egui::Frame::NONE.inner_margin(12.0).show(ui, |ui| body(app, ui, dialog)).inner);
        keep &= menu || !ui.input(|i| i.key_pressed(egui::Key::Escape));
    });
    if !(keep && stay) {
        refuse(app, ctx, dialog);
        crate::sheets::forget(ctx, dialog);
        if stretches(dialog, app.is_legacy()).is_none() {
            sabi_ui::pane::forget(ctx, id);
        }
        ctx.request_repaint();
    }
    keep && stay
}

/// Содержимое окна. `false` — пора закрыть.
fn body(app: &mut App, ui: &mut Ui, dialog: &mut Dialog) -> bool {
    let ctx = ui.ctx().clone();
    let close = t!("закрыть");
    let done = [t!("ОК"), t!("отмена")];
    match dialog {
        Dialog::Effects(mapping) => crate::mapping::show(app, ui, mapping),
        Dialog::EffectLog => {
            crate::mapping::log(app, ui);
            true
        }
        Dialog::EffectCode(text) => crate::mapping::listing(ui, text),
        Dialog::Message(text) => {
            ui.set_max_width(460.0);
            ui.label(text.as_str());
            buttons(ui, &[t!("ОК")]).is_none() && !ui.input(|i| i.key_pressed(egui::Key::Enter))
        }
        Dialog::Box { text, ask, .. } => {
            ui.set_max_width(460.0);
            egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| ui.label(text.as_str()));
            // Следующее сообщение той же клавишей не закрыть: его ещё не видели.
            let entered = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            let answer = if ask.is_some() { buttons(ui, &done) } else { buttons(ui, &[t!("ОК")]) }.or(entered.then_some(0));
            if let (Some(answer), Some(ask)) = (answer, if answer.is_some() { ask.take() } else { None }) {
                app.answered(ask, answer == 0, &ctx);
            }
            answer.is_none()
        }
        Dialog::About => about(app, ui),
        Dialog::Terms { text, .. } => {
            if !app.is_legacy() {
                ui.label(t!("Автор модели просит прочитать это перед использованием:"));
            }
            let height = (ui.available_height() - 40.0).max(60.0);
            egui::ScrollArea::vertical().max_height(height).auto_shrink(false).show(ui, |ui| {
                ui.label(text.as_str());
            });
            buttons(ui, &[t!("ОК")]).is_none()
        }
        Dialog::Missing(question) if app.is_legacy() && question.is_blunt() => {
            ui.label(lost(question));
            let open = buttons(ui, &[t!("ОК")]).is_none();
            if !open {
                replace_lost(app, question);
            }
            open
        }
        Dialog::Missing(question) => {
            ui.set_max_width(520.0);
            let missing = &question.missing;
            ui.label(match (&missing.reason, missing.accessory) {
                _ if missing.differs => t!("В модели не те кости или морфы, с которыми сохранён проект:").to_owned(),
                (Some(reason), _) => t!("Файл не подошёл: {}", crate::i18n::dynamic(reason)),
                (None, true) => t!("Проекту нужен аксессуар, которого нет на прежнем месте:").to_owned(),
                (None, false) => t!("Проекту нужна модель, которой нет на прежнем месте:").to_owned(),
            });
            ui.label(egui::RichText::new(missing.path.display().to_string()).strong());
            let (accessory, name) = (missing.accessory, files::name(&missing.path));
            let choices = [t!("указать место"), t!("взять как есть"), t!("пропустить"), t!("отмена")];
            let choices = if missing.differs { &choices[..] } else { &[choices[0], choices[2], choices[3]] };
            let answer = match buttons(ui, choices) {
                Some(0) => match app.pick_missing(accessory, &name) {
                    Some(path) => Resolution::Use(path),
                    None => return true,
                },
                Some(1) if missing.differs => Resolution::Fit,
                Some(1) => Resolution::Skip,
                Some(2) if missing.differs => Resolution::Skip,
                Some(_) => Resolution::Cancel,
                None => return true,
            };
            let _ = question.answer.send(answer);
            false
        }
        Dialog::Unsaved(after) => {
            ui.label(t!("Сохранить изменения в проекте?"));
            match buttons(ui, &[t!("сохранить"), t!("не сохранять"), t!("отмена")]) {
                Some(0) => {
                    if app.save(false) {
                        app.after(after.clone(), &ctx);
                    }
                    false
                }
                Some(1) => {
                    app.after(after.clone(), &ctx);
                    false
                }
                Some(_) => false,
                None => true,
            }
        }
        Dialog::Delete(model) => {
            let name = if *model {
                app.studio.model().map(|m| m.name.clone())
            } else {
                app.studio.accessory.and_then(|id| app.studio.project.accessory(id)).map(|a| a.name.clone())
            };
            let Some(name) = name else { return false };
            ui.label(t!("Удалить «{}» вместе со всеми ключами?", name));
            match buttons(ui, &[t!("удалить"), t!("отмена")]) {
                Some(0) => {
                    match (*model, app.studio.target, app.studio.accessory) {
                        (true, Target::Model(id), _) => app.studio.remove_model(id),
                        (false, _, Some(id)) => app.studio.remove_accessory(id),
                        _ => {}
                    }
                    app.jump = true;
                    false
                }
                Some(_) => false,
                None => true,
            }
        }
        Dialog::Numeric => {
            numeric(app, ui);
            match buttons(ui, &[t!("записать"), close]) {
                Some(0) => {
                    app.register_main();
                    true
                }
                Some(_) => false,
                None => true,
            }
        }
        Dialog::Bias(by) => {
            ui.label(t!("Сдвинуть центр у всех ключей:"));
            ui.horizontal(|ui| {
                for (value, name) in by.iter_mut().zip(["X", "Y", "Z"]) {
                    ui.label(name);
                    number(ui, value, 0.05);
                }
            });
            let by = Vec3::from(*by);
            finish(ui, &done, || app.studio.edit(|s| s.bias_center(by)))
        }
        Dialog::Stretch(s) => {
            ui.horizontal(|ui| {
                ui.label(t!("кадры"));
                ui.add(DragValue::new(&mut s.from));
                ui.label("–");
                ui.add(DragValue::new(&mut s.to));
            });
            ui.horizontal(|ui| {
                ui.label(t!("во сколько раз"));
                ui.add(DragValue::new(&mut s.by).speed(0.01).range(0.01..=100.0).max_decimals(3));
            });
            let names = if app.studio.target == Target::Stage {
                [t!("все ключи"), "", ""]
            } else {
                [t!("кости"), t!("лицо"), t!("показ, IK, OP")]
            };
            for (on, name) in s.kinds.iter_mut().zip(names).filter(|(_, n)| !n.is_empty()) {
                ui.checkbox(on, name);
            }
            let s = s.clone();
            finish(ui, &done, || app.studio.edit(|studio| studio.stretch(s.from, s.to, s.by, s.kinds[0], s.kinds[1], s.kinds[2])))
        }
        Dialog::ScreenSize(size) => {
            ui.horizontal(|ui| {
                ui.label(t!("ширина"));
                ui.add(DragValue::new(&mut size[0]).range(16..=8192));
                ui.label(t!("высота"));
                ui.add(DragValue::new(&mut size[1]).range(16..=8192));
            });
            ui.horizontal(|ui| {
                for (w, h) in [(512, 384), (1280, 720), (1920, 1080), (2560, 1440), (3840, 2160), (1080, 1920)] {
                    if ui.small_button(format!("{w}×{h}")).clicked() {
                        *size = [w, h];
                    }
                }
            });
            let size = *size;
            finish(ui, &done, || app.studio.edit(|s| s.project.settings.size = size))
        }
        Dialog::PasteAt(frame) => {
            ui.horizontal(|ui| {
                ui.label(t!("вставить в кадр"));
                ui.add(DragValue::new(frame));
            });
            let frame = *frame;
            finish(ui, &done, || app.studio.edit(|s| s.paste_keys_at(frame, false)))
        }
        Dialog::ShiftLips(by) => {
            ui.horizontal(|ui| {
                ui.label(t!("на сколько кадров"));
                ui.add(DragValue::new(by));
            });
            let by = *by;
            finish(ui, &done, || app.studio.edit(|s| s.shift_panel_keys(mmd_scene::Panel::Mouth, by)))
        }
        Dialog::Blink(from, to) => {
            ui.horizontal(|ui| {
                ui.label(t!("кадры"));
                ui.add(DragValue::new(from));
                ui.label("–");
                ui.add(DragValue::new(to));
            });
            let (from, to) = (*from, *to);
            finish(ui, &done, || blink(app, from, to))
        }
        Dialog::ScaleCamera(parts) => {
            let names = [
                t!("место X"),
                t!("место Y"),
                t!("место Z"),
                t!("угол X"),
                t!("угол Y"),
                t!("угол Z"),
                t!("расстояние"),
                t!("угол обзора"),
            ];
            scales(ui, parts, &names);
            let p = *parts;
            finish(ui, &done, || app.studio.edit(|s| s.scale_camera_keys([p[0], p[1], p[2]], [p[3], p[4], p[5]], p[6], p[7])))
        }
        Dialog::ScaleBones(parts) => {
            scales(ui, parts, &[t!("место X"), t!("место Y"), t!("место Z"), t!("угол X"), t!("угол Y"), t!("угол Z")]);
            let p = *parts;
            finish(ui, &done, || app.studio.edit(|s| s.scale_bone_keys([p[0], p[1], p[2]], [p[3], p[4], p[5]])))
        }
        Dialog::ScaleMorphs(part) => {
            scales(ui, std::slice::from_mut(part), &[t!("сила")]);
            let (by, plus) = *part;
            finish(ui, &done, || app.studio.edit(|s| s.scale_morph_keys(by, plus)))
        }
        Dialog::GroundShadow => {
            ui.label(t!("0 — чёрная, 2 — белая"));
            ui.add(egui::Slider::new(&mut app.studio.project.settings.ground_shadow_brightness, 0.0..=2.0));
            buttons(ui, &[close]).is_none()
        }
        Dialog::EdgeWidth => {
            let Some(m) = app.studio.model_mut() else {
                ui.label(t!("сначала выберите модель"));
                return buttons(ui, &[close]).is_none();
            };
            ui.label(m.name.clone());
            if ui.add(egui::Slider::new(&mut m.edge_width, 0.0..=2.0)).changed() {
                app.studio.touch();
            }
            buttons(ui, &[close]).is_none()
        }
        Dialog::EdgeColor => {
            ui.color_edit_button_srgb(&mut app.studio.project.settings.edge_color);
            buttons(ui, &[close]).is_none()
        }
        Dialog::Backdrop(video) => {
            let set = &mut app.studio.project.settings;
            let back = if *video { &mut set.video } else { &mut set.picture };
            ui.label(back.path.as_deref().map(files::name).unwrap_or_default());
            ui.horizontal(|ui| {
                ui.label("X");
                ui.add(DragValue::new(&mut back.x));
                ui.label("Y");
                ui.add(DragValue::new(&mut back.y));
                ui.label(t!("размер"));
                ui.add(DragValue::new(&mut back.scale).speed(0.01).range(0.01..=100.0).max_decimals(3));
            });
            ui.checkbox(&mut back.shown, t!("показывать"));
            buttons(ui, &[close]).is_none()
        }
        Dialog::Accessories => {
            accessories(app, ui);
            buttons(ui, &[close]).is_none()
        }
        Dialog::Order(calc) => {
            order(app, ui, *calc);
            buttons(ui, &[close]).is_none()
        }
        Dialog::Gravity => {
            let g = &mut app.studio.project.gravity_now;
            egui::Grid::new("притяжение").show(ui, |ui| {
                ui.label(t!("ускорение"));
                number(ui, &mut g.acceleration, 0.05);
                ui.end_row();
                for (axis, name) in ["X", "Y", "Z"].into_iter().enumerate() {
                    ui.label(t!("направление {}", name));
                    ui.add(egui::Slider::new(&mut g.direction[axis], -1.0..=1.0));
                    ui.end_row();
                }
                ui.checkbox(&mut g.noisy, t!("дрожание"));
                ui.add_enabled(g.noisy, DragValue::new(&mut g.noise).range(0..=100));
                ui.end_row();
            });
            match buttons(ui, &[t!("записать"), close]) {
                Some(0) => {
                    app.studio.edit(|s| s.register_gravity());
                    true
                }
                Some(_) => false,
                None => true,
            }
        }
        Dialog::PhysicsKeys => {
            ui.label(t!("Физика костей в выбранных ключах:"));
            match buttons(ui, &[t!("включить"), t!("выключить"), t!("отмена")]) {
                Some(i @ 0..=1) => {
                    app.studio.edit(|s| s.set_physics_of_selected_keys(i == 0));
                    app.jump = true;
                    false
                }
                Some(_) => false,
                None => true,
            }
        }
        Dialog::Outside(o) => outside(app, ui, o),
        Dialog::Names(filter) => names(app, ui, filter),
        Dialog::Toons => toons(app, ui),
        Dialog::Rig(rig) => crate::rig::show(app, ui, rig),
        Dialog::Video(plan) => crate::export::dialog(app, ui, plan),
        Dialog::Settings => settings(app, ui),
        Dialog::Layout(question) => layouts::ask(ui, &mut app.settings.layouts, question),
    }
}

/// «ОК» делает и закрывает, «отмена» только закрывает. Enter — то же, что «ОК».
fn finish(ui: &mut Ui, labels: &[&str], work: impl FnOnce()) -> bool {
    let entered = ui.input(|i| i.key_pressed(egui::Key::Enter)) && !ui.ctx().text_edit_focused();
    match buttons(ui, labels) {
        Some(0) => work(),
        None if entered => work(),
        None => return true,
        _ => {}
    }
    false
}

/// Таблица «умножить и прибавить».
fn scales(ui: &mut Ui, parts: &mut [(f32, f32)], names: &[&str]) {
    ui.label(t!("Значения выбранных ключей умножаются и складываются:"));
    egui::Grid::new("множители").show(ui, |ui| {
        for ((by, plus), name) in parts.iter_mut().zip(names) {
            ui.label(*name);
            ui.label("×");
            number(ui, by, 0.01);
            ui.label("+");
            number(ui, plus, 0.05);
            ui.end_row();
        }
    });
}

fn numeric(app: &mut App, ui: &mut Ui) {
    let row = |ui: &mut Ui, name: &str, values: &mut [f32], speed: f32| -> bool {
        ui.label(name);
        let changed = values.iter_mut().zip(["X", "Y", "Z"]).fold(false, |changed, (value, axis)| {
            ui.label(axis);
            number(ui, value, speed).changed() || changed
        });
        ui.end_row();
        changed
    };
    if app.studio.target == Target::Stage {
        let camera = &mut app.studio.project.camera_now;
        let (mut place, mut angles) = (camera.place(), camera.angles());
        egui::Grid::new("камера числами").show(ui, |ui| {
            if row(ui, t!("место"), &mut place, 0.05) {
                camera.set_place(place);
            }
            if row(ui, t!("угол"), &mut angles, 0.5) {
                camera.set_angles(angles);
            }
            ui.label(t!("расстояние"));
            ui.label("");
            let mut distance = -camera.distance;
            if number(ui, &mut distance, 0.1).changed() {
                camera.distance = -distance;
            }
            ui.end_row();
        });
        return;
    }
    let Some(m) = app.studio.model() else { return };
    let Some(bone) = m.now.bones.get(m.active) else { return };
    let (mut place, mut angles) = (bone.position.to_array(), mmd_scene::rotation_to_angles(bone.rotation));
    let own = &m.asset.pmx.bones[m.active];
    ui.label(egui::RichText::new(shown(&own.name, &own.name_en)).strong());
    let changed = egui::Grid::new("кость числами")
        .show(ui, |ui| {
            let moved = row(ui, t!("место"), &mut place, 0.02);
            row(ui, t!("угол"), &mut angles, 0.5) || moved
        })
        .inner;
    if changed {
        app.studio.change_bones(|b| (b.position, b.rotation) = (place.into(), mmd_scene::angles_to_rotation(angles)));
    }
}

fn accessories(app: &mut App, ui: &mut Ui) {
    let count = app.studio.project.accessories.len();
    let chosen = app.studio.accessory.and_then(|id| app.studio.project.accessories.iter().position(|a| a.id == id));
    let mut swap = None;
    egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
        for (i, a) in app.studio.project.accessories.iter().enumerate() {
            if ui.selectable_label(chosen == Some(i), format!("{}. {}", i + 1, a.name)).clicked() {
                app.studio.accessory = Some(a.id);
            }
        }
    });
    if let Some(i) = chosen {
        ui.horizontal(|ui| {
            ui.label(t!("имя"));
            ui.text_edit_singleline(&mut app.studio.project.accessories[i].name);
        });
        ui.horizontal(|ui| {
            if ui.add_enabled(i > 0, egui::Button::new(t!("выше"))).clicked() {
                swap = Some((i, i - 1));
            }
            if ui.add_enabled(i + 1 < count, egui::Button::new(t!("ниже"))).clicked() {
                swap = Some((i, i + 1));
            }
        });
    }
    if let Some((a, b)) = swap {
        app.studio.edit(|s| s.project.accessories.swap(a, b));
    }
    ui.horizontal(|ui| {
        ui.label(t!("сколько первых рисовать до моделей"));
        ui.add(DragValue::new(&mut app.studio.project.settings.accessories_after).range(0..=count));
    });
}

fn order(app: &mut App, ui: &mut Ui, calc: bool) {
    // Порядок рисования — порядок моделей в проекте, порядок расчёта — отдельный список.
    let ids: Vec<Id> = if calc { app.studio.project.order.clone() } else { app.studio.project.models.iter().map(|m| m.id).collect() };
    let mut swap = None;
    egui::Grid::new("порядок моделей").striped(true).show(ui, |ui| {
        for (i, id) in ids.iter().enumerate() {
            ui.label((i + 1).to_string());
            ui.label(app.studio.project.model(*id).map_or("", |m| shown(&m.name, &m.name_en)));
            if ui.add_enabled(i > 0, egui::Button::new(t!("выше"))).clicked() {
                swap = Some((i, i - 1));
            }
            if ui.add_enabled(i + 1 < ids.len(), egui::Button::new(t!("ниже"))).clicked() {
                swap = Some((i, i + 1));
            }
            ui.end_row();
        }
    });
    if let Some((a, b)) = swap {
        app.studio.edit(|s| if calc { s.project.order.swap(a, b) } else { s.project.models.swap(a, b) });
        app.jump = true;
    }
}

fn outside(app: &mut App, ui: &mut Ui, o: &mut Outside) -> bool {
    let Some(own) = app.studio.model().map(|m| m.id) else { return false };
    if o.model != own {
        let Some(new) = Outside::new(app) else { return false };
        *o = new;
    }
    // Строки «root» у этого вида нет.
    o.row = o.row.max(1);
    let project = &app.studio.project;
    let bone_name = |model: Id, bone: usize| {
        project.model(model).and_then(|m| m.asset.pmx.bones.get(bone)).map_or_else(String::new, |b| shown(&b.name, &b.name_en).to_owned())
    };
    let Some(asset) = project.model(own).map(|m| m.asset.clone()) else { return false };
    egui::Grid::new("привязка").show(ui, |ui| {
        ui.label(t!("кость этой модели"));
        egui::ComboBox::from_id_salt("чья")
            .width(220.0)
            .selected_text(asset.parentable.get(o.row - 1).map_or_else(String::new, |b| bone_name(own, *b)))
            .show_ui(ui, |ui| {
                for (slot, bone) in asset.parentable.iter().enumerate() {
                    ui.selectable_value(&mut o.row, slot + 1, bone_name(own, *bone));
                }
            });
        ui.end_row();
        ui.label(t!("к какой модели"));
        let held = o.outer().bone();
        let none = if o.outer() == Outer::World { t!("земля") } else { t!("ни к какой") };
        let name = held.and_then(|p| project.model(p.model)).map_or(none, |m| shown(&m.name, &m.name_en)).to_owned();
        egui::ComboBox::from_id_salt("к чему").width(220.0).selected_text(name).show_ui(ui, |ui| {
            if ui.selectable_label(o.outer() == Outer::Own, t!("ни к какой")).clicked() {
                o.set_outer(Outer::Own);
            }
            for m in project.models.iter().filter(|m| m.id != own) {
                let chosen = held.is_some_and(|p| p.model == m.id);
                if ui.selectable_label(chosen, shown(&m.name, &m.name_en)).clicked() && !chosen {
                    o.set_outer(Outer::Bone(BoneRef { model: m.id, bone: 0 }));
                }
            }
        });
        ui.end_row();
        ui.label(t!("к какой кости"));
        if let Some(mut target) = o.outer().bone() {
            let (model, bones) = (target.model, project.model(target.model).map_or(0, |m| m.asset.pmx.bones.len()));
            egui::ComboBox::from_id_salt("к кости").width(220.0).selected_text(bone_name(model, target.bone)).show_ui(ui, |ui| {
                for bone in 0..bones {
                    ui.selectable_value(&mut target.bone, bone, bone_name(model, bone));
                }
            });
            o.set_outer(Outer::Bone(target));
        }
        ui.end_row();
    });
    ui.weak(t!("Кость остаётся на том же месте сцены и дальше движется вместе с чужой костью."));
    match buttons(ui, &[t!("привязать"), t!("записать"), t!("закрыть")]) {
        Some(0) => {
            attach(app, o);
            true
        }
        Some(1) => {
            register_attached(app);
            true
        }
        Some(_) => false,
        None => true,
    }
}

fn attach(app: &mut App, o: &Outside) {
    let bone = app.studio.model().and_then(|m| m.asset.parentable.get(o.row.checked_sub(1)?).copied());
    if let Some(bone) = bone {
        let places = app.stage.places();
        app.studio.edit(|s| s.attach(bone, o.outer(), &places));
    }
}

fn register_attached(app: &mut App) {
    let curves = app.curves_for_key();
    let found = app.found_by_physics();
    app.studio.edit(|s| {
        s.register_show();
        s.take_found(&found);
        s.register_bones(curves);
    });
}

pub fn blink(app: &mut App, from: u32, to: u32) {
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos());
    let legacy = app.is_legacy();
    let count = app.studio.edit(|s| if legacy { s.classic_blinks(from, to, seed) } else { s.random_blinks(from, to, seed) });
    match count {
        Some(count) if app.is_legacy() => app.inform(own!("вопрос", "моргание"), t!("Морганий поставлено: {}", count)),
        Some(_) => {}
        None if app.is_legacy() => app.inform(t!("моргание"), t!("Моргания не поставить: в модели нет морфа «まばたき».")),
        None => app.fail(t!("у модели нет морфа «まばたき»")),
    }
}

fn names(app: &mut App, ui: &mut Ui, filter: &mut String) -> bool {
    let Some(asset) = app.studio.model().map(|m| m.asset.clone()) else { return false };
    ui.horizontal(|ui| {
        ui.label(t!("найти"));
        ui.text_edit_singleline(filter);
    });
    let pmx = &asset.pmx;
    let mut list: Vec<(&str, &str)> = vec![(&pmx.info.name, &pmx.info.name_en)];
    list.extend(pmx.bones.iter().map(|b| (b.name.as_str(), b.name_en.as_str())));
    list.extend(pmx.morphs.iter().map(|m| (m.name.as_str(), m.name_en.as_str())));
    list.extend(pmx.display_frames.iter().map(|f| (f.name.as_str(), f.name_en.as_str())));
    let rows: Vec<usize> = (0..list.len())
        .filter(|i| filter.is_empty() || list[*i].0.contains(filter.as_str()) || list[*i].1.contains(filter.as_str()))
        .collect();
    let mut changed = None;
    egui::ScrollArea::vertical().max_height(360.0).min_scrolled_height(360.0).show_rows(ui, 22.0, rows.len(), |ui, range| {
        for i in &rows[range] {
            ui.horizontal(|ui| {
                let (name, english) = list[*i];
                ui.add_sized([190.0, 20.0], egui::Label::new(name).truncate());
                let id = ui.scope_id().with(("имя", *i));
                let mut text = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| english.to_owned());
                let edit = ui.add_sized([220.0, 20.0], egui::TextEdit::singleline(&mut text));
                if edit.lost_focus() {
                    ui.data_mut(|d| d.remove::<String>(id));
                    if text != english {
                        changed = Some((*i, text));
                    }
                } else if edit.has_focus() {
                    ui.data_mut(|d| d.insert_temp(id, text));
                }
            });
        }
    });
    if let Some((i, text)) = changed {
        crate::enhance::change(app, |pmx| {
            let (bones, morphs) = (pmx.bones.len(), pmx.morphs.len());
            *match i {
                0 => &mut pmx.info.name_en,
                i if i <= bones => &mut pmx.bones[i - 1].name_en,
                i if i <= bones + morphs => &mut pmx.morphs[i - 1 - bones].name_en,
                i => &mut pmx.display_frames[i - 1 - bones - morphs].name_en,
            } = text;
        });
    }
    ui.weak(t!("Меняется модель в проекте. Чтобы имена попали в файл, сохраните модель."));
    buttons(ui, &[t!("закрыть")]).is_none()
}

fn toons(app: &mut App, ui: &mut Ui) -> bool {
    let Some(asset) = app.studio.model().map(|m| m.asset.clone()) else { return false };
    let mut change = None;
    egui::Grid::new("toon").striped(true).show(ui, |ui| {
        for number in 0..10u8 {
            let used = asset.pmx.materials.iter().filter(|m| m.toon == mmd_format::pmx::Toon::Shared(number)).count();
            ui.label(format!("toon{:02}.bmp", number + 1));
            ui.label(t!("материалов: {}", used));
            if ui.add_enabled(used > 0, egui::Button::new(t!("заменить…"))).clicked() {
                change = Some(number);
            }
            ui.end_row();
        }
    });
    if let Some(number) = change
        && let Some(path) = app.pick("toon", t!("картинки теней (toon)"), &["bmp", "png", "tga", "jpg"])
    {
        crate::enhance::set_toons(app, &[(number, path.clone())]);
    }
    buttons(ui, &[t!("закрыть")]).is_none()
}

fn settings(app: &mut App, ui: &mut Ui) -> bool {
    let before = app.settings.clone();
    egui::Grid::new("настройки").spacing([16.0, 6.0]).show(ui, |ui| {
        ui.label(t!("вид окна"));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut app.settings.look, Look::Legacy, t!("как в MMD"));
            ui.selectable_value(&mut app.settings.look, Look::Modern, t!("новый"));
        });
        ui.end_row();
        ui.label(t!("язык"));
        ui.horizontal(|ui| languages(app, ui));
        ui.end_row();
        ui.label(t!("масштаб"));
        ui.add(egui::Slider::new(&mut app.settings.scale, 0.75..=2.0).step_by(0.05).update_while_editing(false));
        ui.end_row();
        ui.label(t!("цвета вида MMD"));
        ui.horizontal(|ui| {
            if ui.button(t!("взять из color.txt")).clicked() {
                app.run(Command::Colors, &ui.ctx().clone());
            }
            if ui.add_enabled(!app.settings.colors.is_empty(), egui::Button::new(t!("обычные"))).clicked() {
                app.settings.colors.clear();
            }
        });
        ui.end_row();
        ui.label(t!("новый вид"));
        ui.horizontal(|ui| {
            ui.checkbox(&mut app.settings.dark, t!("тёмный"));
            ui.color_edit_button_srgb(&mut app.settings.accent);
        });
        ui.end_row();
        ui.label(t!("громкость"));
        ui.add(egui::Slider::new(&mut app.settings.volume, 0.0..=1.0));
        ui.end_row();
    });
    if before != app.settings {
        crate::theme::apply(ui.ctx(), &app.settings);
        if let Some(player) = &app.player {
            player.set_volume(app.settings.volume);
        }
    }
    buttons(ui, &[t!("закрыть")]).is_none()
}

/// О программе. В меню прежнего вида только то, что было в MMD: всё своё программа держит здесь.
fn about(app: &mut App, ui: &mut Ui) -> bool {
    let ctx = ui.ctx().clone();
    ui.set_max_width(430.0);
    ui.label(format!("{} Ver.{}", crate::app::APP_NAME, crate::app::version()));
    ui.label(t!("Переписанный на Rust MikuMikuDance: те же проекты .pmm, движения .vmd, позы .vpd и модели .pmx/.pmd.\nСвободная программа, лицензия GPL-3.0."));
    ui.separator();
    let mut asked = None;
    ui.horizontal_wrapped(|ui| {
        for command in [Command::ModernView, Command::Settings, Command::Colors, Command::DebugArchive] {
            if ui.button(command.label()).clicked() {
                asked = Some(command);
            }
        }
    });
    let recent = app.settings.recent.clone();
    if !recent.is_empty() {
        ui.add_space(4.0);
        ui.label(t!("недавние проекты"));
        for path in &recent {
            if ui.link(files::name(path)).on_hover_text(path.display().to_string()).clicked() {
                app.ask_then(After::Open(path.clone()), &ctx);
                return false;
            }
        }
    }
    if let Some(command) = asked {
        app.run(command, &ctx);
        return false;
    }
    buttons(ui, &[t!("ОК")]).is_none()
}

/// Кнопки языков: общие для меню и окна настроек.
pub fn languages(app: &mut App, ui: &mut Ui) {
    for (code, name) in crate::i18n::languages() {
        if ui.selectable_label(app.settings.language == code, name).clicked() {
            app.choose_language(code);
        }
    }
}

/// Что правит панель: пригодится заголовку вида.
pub fn subject(app: &App) -> String {
    match app.studio.model().filter(|_| app.studio.target != Target::Stage) {
        None => {
            let accessory = app.studio.accessory.and_then(|id| app.studio.project.accessory(id));
            let own = accessory.map(|a| format!(" / {}", a.name)).unwrap_or_default();
            format!("{}{own}", t!("камера свет аксессуары"))
        }
        Some(m) => {
            let model = shown(&m.name, &m.name_en);
            m.asset
                .pmx
                .bones
                .get(m.active)
                .map_or_else(|| model.to_owned(), |b| own!("заголовок", "{} : {}", model, shown(&b.name, &b.name_en)))
        }
    }
}
