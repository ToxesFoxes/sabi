//! Эффекты MikuMikuEffect в 3D-виде. Кадр с ними рисует `pmx-effect`, а
//! обычный вид кладёт его под сетку, кости и выделение.

#[cfg(windows)]
use std::rc::Rc;

use pmx_render::Picture;
#[cfg(windows)]
use pmx_render::{
    Lens, Sun, TextureImage, TextureKey,
    glam::{Mat4, Vec3},
    wgpu,
};

use super::*;
use crate::icons::{self, Icon};

/// Сетка модели у движка и номер, под которым ничего нет.
#[cfg(windows)]
const MESH: u32 = 0;
#[cfg(windows)]
const NOTHING: u32 = 1;

/// Для чего предназначен эффект из списка.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    Whole,
    Materials(Vec<usize>),
}

/// Строка списка эффектов.
struct Item {
    path: PathBuf,
    on: bool,
    scope: Scope,
    /// Файл изменился, и собирается заново.
    #[cfg(windows)]
    old: bool,
    #[cfg(windows)]
    loaded: Option<Result<Rc<pmx_effect::Effect>, String>>,
}

impl Item {
    fn new(path: PathBuf, scope: Scope) -> Self {
        Self {
            #[cfg(windows)]
            old: false,
            path,
            on: true,
            scope,
            #[cfg(windows)]
            loaded: None,
        }
    }
}

/// Файл подключённого эффекта, за которым следит прежний вид.
#[cfg(windows)]
struct Watched {
    path: PathBuf,
    was: Mark,
}

/// Приметы файла, которые переживают переименование: время создания, время записи и длина.
#[cfg(windows)]
type Mark = (std::time::SystemTime, std::time::SystemTime, u64);

#[cfg(windows)]
enum Seen {
    Here,
    Renamed(PathBuf),
    Gone,
}

#[cfg(windows)]
impl Watched {
    fn new(path: &Path) -> Option<Self> {
        Some(Self { path: path.to_owned(), was: Self::mark(path)? })
    }

    fn mark(path: &Path) -> Option<Mark> {
        let about = std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file)?;
        Some((about.created().ok()?, about.modified().ok()?, about.len()))
    }

    /// Что стало с файлом. Переименованный ищется в той же папке.
    fn look(&mut self) -> Seen {
        if let Some(now) = Self::mark(&self.path) {
            self.was = now;
            return Seen::Here;
        }
        let beside = self.path.parent().and_then(|dir| std::fs::read_dir(dir).ok());
        let found = beside.into_iter().flatten().flatten().map(|e| e.path()).find(|p| Self::mark(p) == Some(self.was));
        found.map_or(Seen::Gone, |path| {
            self.path.clone_from(&path);
            Seen::Renamed(path)
        })
    }
}

/// Состояние, для которого сетка отдана движку: модель, поза, предпросмотр и маска.
type Key = (u64, u64, u64, u64, u8);
#[cfg(windows)]
type Loaded = (TextureKey, Option<TextureImage>);

/// «Параметры эффекта» прежнего вида: то, что хранит файл `fx.xml`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FxInfo {
    pub enable: bool,
    pub watch: bool,
    pub edge: bool,
    /// Файл эффекта; без него модель рисуется как в MMD.
    pub path: Option<PathBuf>,
}

impl FxInfo {
    pub fn to_xml(&self) -> String {
        let path = self.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
        let path = path.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        format!(
            "<?xml version=\"1.0\"?>\r\n<FxInfo xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\">\r\n  <Enable>{}</Enable>\r\n  <IsDefault>{}</IsDefault>\r\n  <WatchFx>{}</WatchFx>\r\n  <EdgeDraw>{}</EdgeDraw>\r\n  <FxPath>{path}</FxPath>\r\n</FxInfo>",
            self.enable,
            self.path.is_none(),
            self.watch,
            self.edge,
        )
    }

    pub fn from_xml(text: &str) -> Option<Self> {
        text.contains("<FxInfo").then_some(())?;
        let value = |name: &str| {
            let (_, rest) = text.split_once(&format!("<{name}>"))?;
            Some(rest.split_once(&format!("</{name}>"))?.0.trim())
        };
        let on = |name| value(name).is_some_and(|v| v == "true" || v == "1");
        let path = value("FxPath").unwrap_or_default().replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
        Some(Self { enable: on("Enable"), watch: on("WatchFx"), edge: on("EdgeDraw"), path: (!on("IsDefault")).then(|| path.into()) })
    }
}

/// Окно «Параметры эффекта».
pub(super) struct Fx {
    /// Что стояло, когда окно открыли; пока оно закрыто — ничего.
    pub before: Option<FxInfo>,
    pub known: Vec<PathBuf>,
    /// Набранное в поле файла; такого файла может и не быть.
    pub path: Option<PathBuf>,
    pub watch: bool,
    pub edge: bool,
    /// Стандартные настройки уже применены.
    started: bool,
}

impl Default for Fx {
    fn default() -> Self {
        Self { before: None, known: Vec::new(), path: None, watch: true, edge: true, started: false }
    }
}

impl Fx {
    /// Взять файл эффекта, если он есть.
    pub fn choose(&mut self, path: PathBuf) {
        if path.is_file() {
            if !self.known.contains(&path) {
                self.known.push(path.clone());
            }
            self.path = Some(path);
        }
    }

    /// Файл эффекта переименовали.
    #[cfg(windows)]
    fn rename(&mut self, old: &Path, new: &Path) {
        let before = self.before.as_mut().and_then(|b| b.path.as_mut());
        self.known.iter_mut().chain(&mut self.path).chain(before).filter(|p| *p == old).for_each(|p| *p = new.to_owned());
    }

    pub fn take(&mut self, info: &FxInfo) {
        (self.watch, self.edge) = (info.watch, info.edge);
        match &info.path {
            Some(path) => self.choose(path.clone()),
            None => self.path = None,
        }
    }
}

#[derive(Default)]
pub(super) struct Effects {
    shown: bool,
    pub on: bool,
    /// Цвет света до включения эффектов, пока прежний вид рисует с ними.
    lit: Option<[f32; 3]>,
    pub fx: Fx,
    /// Контур прежнего вида рисует сам эффект. Это и следующее поле, в отличие от галочек в окне, меняет только OK.
    own_edge: bool,
    /// Прежний вид не следит за файлом эффекта.
    unwatched: bool,
    #[cfg(windows)]
    watched: Option<Watched>,
    /// Эффект сейчас собирается.
    building: bool,
    list: Vec<Item>,
    problem: Option<String>,
    checked: Option<Instant>,
    #[cfg(windows)]
    live: Live,
}

#[cfg(windows)]
#[derive(Default)]
struct Live {
    engine: Option<pmx_effect::Engine>,
    key: Option<Key>,
    /// Картинки читаются в фоне: у больших моделей это секунды.
    wanted: std::collections::HashSet<TextureKey>,
    textures: Option<std::sync::mpsc::Receiver<Loaded>>,
    texture: Option<(wgpu::Texture, wgpu::TextureView)>,
    started: Option<Instant>,
    last: f32,
    motion: f32,
    pointer: pmx_effect::Pointer,
}

impl Effects {
    pub fn building(&self) -> bool {
        self.building
    }

    /// Почему не собрался эффект или не работает движок.
    pub fn failure(&self) -> Option<String> {
        #[cfg(windows)]
        let broken = self.list.iter().find_map(|i| i.loaded.as_ref()?.as_ref().err());
        #[cfg(not(windows))]
        let broken = None;
        self.problem.as_ref().or(broken).cloned()
    }

    /// Сетка и картинки у движка от прежней модели.
    pub fn forget_textures(&mut self) {
        #[cfg(windows)]
        {
            self.live.key = None;
            self.live.wanted.clear();
            self.live.textures = None;
            if let Some(engine) = &mut self.live.engine {
                engine.keep(|_| false);
            }
        }
    }
}

impl App {
    pub(super) fn show_effects(&mut self) {
        if self.legacy() {
            self.start_fx();
            let effects = &mut self.effects;
            // Эффект, подключённый в новом виде, окну ещё не знаком.
            if let Some(path) = effects.list.first().map(|i| i.path.clone()).filter(|p| !effects.fx.known.contains(p)) {
                effects.fx.choose(path);
            }
            self.effects.fx.before = Some(self.fx_info());
        } else {
            self.effects.shown = true;
        }
    }

    pub(super) fn fx_info(&self) -> FxInfo {
        let fx = &self.effects.fx;
        FxInfo { enable: self.effects.on, watch: fx.watch, edge: fx.edge, path: fx.path.clone() }
    }

    /// Начать рисовать с эффектом из «Параметров эффекта».
    pub(super) fn apply_fx(&mut self) {
        let path = self.effects.fx.path.clone();
        self.effects.problem = None;
        self.dim_light();
        if path.as_ref().is_some_and(|p| !p.is_file()) {
            self.error = Some(t!("Файл эффекта не найден.").to_owned());
            self.effects.on = false;
            return;
        }
        #[cfg(windows)]
        {
            self.effects.watched = None;
        }
        (self.effects.own_edge, self.effects.unwatched) = (!self.effects.fx.edge, !self.effects.fx.watch);
        self.effects.list = path.into_iter().map(|p| Item::new(p, Scope::Whole)).collect();
        self.forget_old_effects();
        self.effects.on = true;
    }

    /// Один раз взять стандартные настройки. Старый редактор при запуске показывал их в окне, а рисовал обычным
    /// эффектом, пока там не нажмут OK, — это его ошибка.
    fn start_fx(&mut self) {
        if !std::mem::replace(&mut self.effects.fx.started, true)
            && let Some(info) = self.usual_effect()
        {
            self.effects.fx.take(&info);
            self.apply_fx();
            self.effects.on &= info.enable;
        }
    }

    /// Включить эффекты прежнего вида с подключённым файлом и с контуром, выбранным по OK. Старый редактор о снятой
    /// галочке контура здесь забывал — это его ошибка.
    fn restart_fx(&mut self) {
        self.effects.problem = None;
        self.dim_light();
        #[cfg(windows)]
        self.follow_effect();
        if self.effects.list.iter().any(|i| !i.path.is_file()) {
            self.error = Some(t!("Не удалось включить рисование с эффектом.").to_owned());
            self.effects.on = false;
            return;
        }
        self.reload_effects();
        self.forget_old_effects();
        self.effects.on = true;
    }

    /// Изменившиеся файлы собираются заново при каждом включении, даже если за ними не следят.
    fn forget_old_effects(&self) {
        #[cfg(windows)]
        if let Ok(compiler) = pmx_effect::Compiler::shared() {
            for item in &self.effects.list {
                compiler.refresh(&item.path);
            }
        }
    }

    /// Эффекты только что открытой модели. В новом виде — как в MME: назначения из `.emd`, иначе
    /// одноимённый `.fx` рядом с ней, иначе запомненные для всех моделей.
    pub(super) fn pick_effects(&mut self, model: Option<&PathBuf>) {
        if self.legacy() {
            self.start_fx();
            let near = ["fx", "cfx"].iter().filter_map(|end| model.map(|m| m.with_extension(end)));
            if let Some(own) = near.into_iter().find(|p| p.is_file()) {
                self.effects.fx.choose(own);
                self.apply_fx();
            }
            return;
        }
        let near = |extension: &str| model.map(|m| m.with_extension(extension)).filter(|p| p.is_file());
        if let Some(emd) = near("emd") {
            self.read_effects(&emd);
            return;
        }
        let list = near("fx").map_or_else(|| self.settings.default_effects.clone(), |own| vec![own]);
        self.effects.list = list.into_iter().map(|p| Item::new(p, Scope::Whole)).collect();
        self.effects.on = !self.effects.list.is_empty();
    }

    /// Подключить эффект и включить показ с эффектами.
    pub fn add_effect(&mut self, path: PathBuf, materials: Option<Vec<usize>>) {
        if self.legacy() && materials.is_none() {
            self.start_fx();
            self.effects.fx.choose(path);
            return self.apply_fx();
        }
        self.effects.list.push(Item::new(path, materials.map_or(Scope::Whole, Scope::Materials)));
        self.effects.on = true;
    }

    /// Обычный цвет света прежнего вида: с эффектами PMX Editor светит ярче.
    pub(super) fn usual_light(&self) -> [f32; 3] {
        if self.effects.lit.is_some() { [154.0 / 255.0; 3] } else { crate::settings::Display::classic().light_color }
    }

    /// Эффекты выключены: свет снова обычный.
    pub(super) fn dim_light(&mut self) {
        if self.effects.lit.take().is_some() {
            self.settings.show_mut().light_color = self.usual_light();
        }
    }

    /// Включение эффектов и их выключение каждый раз ставят свету его обычный цвет.
    pub(super) fn light_effects(&mut self, ctx: &egui::Context) {
        if !self.effects.on {
            self.dim_light();
        } else if self.effects.lit.is_none() {
            self.effects.lit = Some(self.settings.show().light_color);
            self.settings.show_mut().light_color = self.usual_light();
            ctx.request_repaint();
        }
    }

    /// Эффект не собрался: для PMX Editor он и не включался, и цвет света прежний.
    pub(super) fn refuse_effects(&mut self) {
        self.effects.on = false;
        if let Some(before) = self.effects.lit.take() {
            self.settings.show_mut().light_color = before;
        }
    }

    pub(super) fn effects_on(&self) -> bool {
        self.effects.on
    }

    pub(super) fn toggle_effects(&mut self) {
        if self.legacy() {
            self.start_fx();
        }
        self.effects.on ^= true;
        if self.legacy() && self.effects.on {
            self.restart_fx();
        }
    }

    /// Прочитать файлы эффектов заново.
    pub(super) fn reload_effects(&mut self) {
        #[cfg(windows)]
        self.effects.list.iter_mut().for_each(|item| item.loaded = None);
    }

    /// Файлы назначенных эффектов.
    pub fn effect_files(&self) -> Vec<PathBuf> {
        self.effects.list.iter().map(|i| i.path.clone()).collect()
    }

    /// Что не удалось: сам движок и каждый эффект.
    pub fn effect_problems(&self) -> Vec<String> {
        let mut out: Vec<String> = self.effects.problem.iter().cloned().collect();
        #[cfg(windows)]
        for item in &self.effects.list {
            match &item.loaded {
                Some(Err(message)) => out.push(format!("{}: {message}", file_name(&item.path))),
                Some(Ok(effect)) => out.extend(effect.problems.iter().map(|p| format!("{}: {p}", file_name(&item.path)))),
                None => {}
            }
        }
        out.iter().map(|p| crate::i18n::dynamic(p)).collect()
    }

    /// Файл назначений рядом с моделью.
    fn emd_path(&self) -> Option<PathBuf> {
        let model = self.model.as_ref()?;
        Some(model.doc.path().unwrap_or(&model.source).with_extension("emd"))
    }

    /// Взять назначения из `.emd`.
    pub fn read_effects(&mut self, path: &Path) {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) => {
                self.error = Some(t!("не удалось прочитать файл: {}", e));
                return;
            }
        };
        let emd = pmx_effect::read_emd(&bytes);
        let place = |p: PathBuf| path.parent().map_or_else(|| p.clone(), |dir| dir.join(&p));
        let mut list: Vec<Item> = emd.whole.flatten().map(|p| Item::new(place(p), Scope::Whole)).into_iter().collect();
        for (n, file) in emd.parts {
            let Some(file) = file.map(place) else { continue };
            match list.iter_mut().find(|i| i.path == file && i.scope != Scope::Whole) {
                Some(Item { scope: Scope::Materials(own), .. }) => own.push(n),
                _ => list.push(Item::new(file, Scope::Materials(vec![n]))),
            }
        }
        self.effects.on = !list.is_empty();
        self.effects.list = list;
    }

    /// Записать назначения материалам в `.emd`. Обработка кадра туда не входит: в MMD она назначается отдельно.
    pub fn write_effects(&mut self, path: &Path) {
        let short = |p: &Path| path.parent().and_then(|dir| p.strip_prefix(dir).ok()).unwrap_or(p).to_owned();
        let mut emd = pmx_effect::Emd::default();
        for item in self.effects.list.iter().filter(|i| i.on && !after_model(i)) {
            match &item.scope {
                Scope::Whole => emd.whole = Some(Some(short(&item.path))),
                Scope::Materials(own) => emd.parts.extend(own.iter().map(|n| (*n, Some(short(&item.path))))),
            }
        }
        match std::fs::write(path, pmx_effect::write_emd(&emd)) {
            Ok(()) => self.say(t!("Сохранено: {}", file_name(path))),
            Err(e) => self.error = Some(t!("не удалось записать {}: {}", path.display(), e)),
        }
    }

    pub(super) fn effects_ui(&mut self, ctx: &egui::Context) {
        if !self.effects.shown {
            return;
        }
        let mut open = true;
        let problems = self.effect_problems();
        let names: Vec<String> =
            self.model.as_ref().map_or_else(Vec::new, |m| m.doc.pmx().materials.iter().map(|m| m.name.clone()).collect());
        let chosen = self.model.as_ref().map(|m| m.selection.get(List::Materials).all()).unwrap_or_default();
        let emd = self.emd_path();
        let ready = emd.as_ref().is_some_and(|p| p.is_file());
        let mut act: Option<Act> = None;
        crate::pane::Window::new(t!("Эффекты")).open(&mut open).default_pos(egui::pos2(420.0, 110.0)).default_width(430.0).show(
            ctx,
            |ui| {
                if cfg!(not(windows)) {
                    ui.label(t!("Эффекты .fx работают только в Windows: им нужен Direct3D 9."));
                    return;
                }
                ui.checkbox(&mut self.effects.on, t!("Рисовать с эффектами"));
                ui.separator();
                let count = self.effects.list.len();
                for (i, item) in self.effects.list.iter_mut().enumerate() {
                    ui.push_id(i, |ui| {
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut item.on, file_name(&item.path)).on_hover_text(item.path.display().to_string());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if icons::small_button(ui, true, Icon::Delete, t!("Убрать")).clicked() {
                                    act = Some(Act::Remove(i));
                                }
                                if icons::small_button(ui, i + 1 < count, Icon::Down, t!("Ниже")).clicked() {
                                    act = Some(Act::Swap(i, i + 1));
                                }
                                if icons::small_button(ui, i > 0, Icon::Up, t!("Выше")).clicked() {
                                    act = Some(Act::Swap(i, i - 1));
                                }
                            });
                        });
                        if after_model(item) {
                            ui.weak(t!("обрабатывает весь кадр"));
                            return;
                        }
                        ui.horizontal(|ui| {
                            let text = match &item.scope {
                                Scope::Whole => t!("на всей модели").to_owned(),
                                Scope::Materials(own) => {
                                    let own: Vec<&str> = own.iter().filter_map(|n| names.get(*n)).map(String::as_str).collect();
                                    t!("на материалах: {}", own.join(", "))
                                }
                            };
                            ui.add(egui::Label::new(egui::RichText::new(text).weak()).truncate());
                        });
                        ui.horizontal(|ui| {
                            if ui.small_button(t!("На всю модель")).clicked() {
                                item.scope = Scope::Whole;
                            }
                            let button = egui::Button::new(t!("На выбранные материалы")).small();
                            if ui.add_enabled(!chosen.is_empty(), button).clicked() {
                                item.scope = Scope::Materials(chosen.clone());
                            }
                        });
                    });
                }
                if count == 0 {
                    ui.weak(t!("Эффектов нет. Добавьте файл .fx — его увидят материалы или весь кадр."));
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if ui.button(t!("Добавить эффект…")).clicked() {
                        act = Some(Act::Add);
                    }
                    if ui.add_enabled(count > 0, egui::Button::new(t!("Запомнить для всех моделей"))).clicked() {
                        act = Some(Act::Remember);
                    }
                    let read = ui.add_enabled(ready, egui::Button::new(t!("Взять из .emd")));
                    if read.on_hover_text(t!("Назначения MME, сохранённые рядом с моделью")).clicked() {
                        act = Some(Act::Read);
                    }
                    if ui.add_enabled(count > 0 && emd.is_some(), egui::Button::new(t!("Сохранить в .emd"))).clicked() {
                        act = Some(Act::Write);
                    }
                });
                for problem in &problems {
                    ui.colored_label(WARNING_COLOR, problem);
                }
            },
        );
        self.effects.shown = open;
        match act {
            Some(Act::Remove(i)) => drop(self.effects.list.remove(i)),
            Some(Act::Swap(a, b)) => self.effects.list.swap(a, b),
            Some(Act::Add) => {
                if let Some(files) = self.dialog_here().add_filter(t!("Эффекты"), &["fx"]).pick_files() {
                    files.into_iter().for_each(|f| self.add_effect(f, None));
                }
            }
            Some(Act::Remember) => {
                let whole = self.effects.list.iter().filter(|i| i.on && i.scope == Scope::Whole);
                self.settings.default_effects = whole.map(|i| i.path.clone()).collect();
                self.store_settings();
            }
            Some(Act::Read) => {
                if let Some(path) = emd {
                    self.read_effects(&path);
                }
            }
            Some(Act::Write) => {
                if let Some(path) = emd {
                    self.write_effects(&path);
                }
            }
            None => {}
        }
    }
}

enum Act {
    Remove(usize),
    Swap(usize, usize),
    Add,
    Remember,
    Read,
    Write,
}

/// Обрабатывает ли эффект кадр, а не материалы.
#[cfg(windows)]
fn after_model(item: &Item) -> bool {
    item.loaded.as_ref().is_some_and(|l| l.as_ref().is_ok_and(|e| e.order != pmx_effect::Order::Object))
}

#[cfg(not(windows))]
fn after_model(_: &Item) -> bool {
    false
}

#[cfg(not(windows))]
impl App {
    pub(super) fn effect_picture(&mut self, _: &egui::Ui, _: egui::Rect, _: (u32, u32)) -> Option<Picture> {
        None
    }
}

#[cfg(windows)]
impl App {
    /// Кадр с эффектами или `None`, если их нет либо выбран служебный вид.
    pub(super) fn effect_picture(&mut self, ui: &egui::Ui, rect: egui::Rect, size: (u32, u32)) -> Option<Picture> {
        use crate::settings::OldMode;
        use pmx_effect::Failure;
        self.effects.building = false;
        let wanted = self.effects.on && self.effects.list.iter().any(|i| i.on);
        if !wanted || self.model.is_none() || self.shading != Shading::Mmd || (self.settings.show().wire && self.settings.show().wire_only)
        {
            return None;
        }
        let shown =
            !self.legacy() || matches!(self.settings.show().old.mode, OldMode::Solid | OldMode::Flat | OldMode::Wire | OldMode::SolidWire);
        // Прежний вид собирает эффект сразу, как его включили, даже если сейчас он не виден: об ошибке говорят тогда же.
        let drawn = match self.load_effects(ui.ctx()) {
            Ok(()) if shown && self.effects.on => self.draw_effects(ui, rect, size),
            other => other.map(|()| None),
        };
        match drawn {
            Ok(picture) => {
                self.effects.problem = None;
                picture
            }
            Err(Failure::Lost) => {
                // Экран заблокирован или видеокарта сменилась: всё, что жило в ней, надо создать заново.
                self.effects.live = Live::default();
                self.effects.list.iter_mut().for_each(|i| i.loaded = None);
                ui.ctx().request_repaint_after(Duration::from_secs(1));
                None
            }
            Err(Failure::Problem(message)) => {
                self.effects.problem = Some(message);
                None
            }
        }
    }

    /// Собрать назначенные эффекты, которые ещё не собраны или изменились.
    fn load_effects(&mut self, ctx: &egui::Context) -> Result<(), pmx_effect::Failure> {
        use pmx_effect::{Compiler, Engine, Failure};
        let legacy = self.legacy();
        let check = self.effects.checked.is_none_or(|t| t.elapsed() > Duration::from_secs(1));
        if check {
            self.effects.checked = Some(Instant::now());
        }
        if check && legacy && !self.follow_effect() {
            ctx.request_repaint();
            return Ok(());
        }
        let live = &mut self.effects.live;
        if live.engine.is_none() {
            live.engine = Some(Compiler::shared().map_err(Failure::Problem).and_then(Engine::with)?);
        }
        let Some(engine) = &mut live.engine else { return Ok(()) };

        let compiler = Compiler::shared().map_err(Failure::Problem)?;
        let ctx = ctx.clone();
        let wake: pmx_effect::Wake = std::sync::Arc::new(move || ctx.request_repaint());
        let mut again = false;
        for item in self.effects.list.iter_mut().filter(|i| i.on) {
            // Большие эффекты собираются в стороне: до готовности рисует прежний.
            // Изменившийся файл эффекта собирается заново сам.
            let watch = !legacy || !self.effects.unwatched;
            if check && watch && item.loaded.is_some() && !item.old {
                item.old = compiler.refresh(&item.path);
            }
            if (item.loaded.is_none() || item.old) && compiler.ready(&item.path, &wake) {
                again |= std::mem::take(&mut item.old);
                item.loaded = Some(engine.load(&item.path));
            }
            self.effects.building |= item.loaded.is_none();
        }
        if again && legacy {
            // PMX Editor при этом выключает эффекты и включает снова.
            self.dim_light();
        }
        Ok(())
    }

    /// Слежение прежнего вида за файлом эффекта: удалённый выключает рисование без слов, переименованный остаётся
    /// подключённым. Возвращает, включено ли рисование.
    fn follow_effect(&mut self) -> bool {
        let effects = &mut self.effects;
        let Some(item) = effects.list.first_mut().filter(|_| !effects.unwatched) else { return effects.on };
        if effects.watched.is_none() {
            effects.watched = Watched::new(&item.path);
        }
        match effects.watched.as_mut().map(Watched::look) {
            Some(Seen::Renamed(path)) => {
                effects.fx.rename(&item.path, &path);
                item.path = path;
            }
            Some(Seen::Gone) => {
                effects.watched = None;
                effects.on = false;
            }
            Some(Seen::Here) | None => {}
        }
        effects.on
    }

    fn draw_effects(&mut self, ui: &egui::Ui, rect: egui::Rect, size: (u32, u32)) -> Result<Option<Picture>, pmx_effect::Failure> {
        use pmx_effect::{Control, EdgeSource, Frame, Object, Order, Paint};
        let background = crate::theme::view_background(&self.settings, ui.visuals().dark_mode);
        let options = self.prepare_options();
        let legacy = self.legacy();
        let Some(model) = &self.model else { return Ok(None) };
        let (pmx, live) = (model.doc.pmx(), &mut self.effects.live);
        let Some(engine) = &mut live.engine else { return Ok(None) };

        // Поза: движение, предпросмотр морфов или исходная.
        let playing = self.playback.as_ref().and_then(|p| Some((p.pose.as_ref()?, &p.posed)));
        let shown = playing.or_else(|| self.preview.as_ref().map(|p| (&p.pose, &p.posed)));
        let kind = if playing.is_some() { 2 } else { u8::from(shown.is_some()) };
        let key = (model.doc.revision(), self.pose_serial, self.preview_serial, model.mask_version, kind);
        if live.key != Some(key) {
            let mut materials = shown.map_or_else(|| describe_materials(pmx), |(pose, _)| posed_materials(pmx, pose));
            let posed = shown.map(|(_, posed)| posed_vertices(pmx, posed));
            let same_mesh = live.key.is_some_and(|k| (k.0, k.3) == (key.0, key.3));
            let hidden = model.hidden_faces(legacy);
            let (indices, ranges) = pmx_render::visible_faces(pmx, &hidden);
            for (m, range) in materials.iter_mut().zip(ranges) {
                (m.index_start, m.index_count) = (range.start, range.end - range.start);
            }
            engine.set_materials(MESH, &materials);
            let vertices = posed.unwrap_or_else(|| pmx_render::geometry(pmx).0);
            if same_mesh {
                engine.pose(MESH, &vertices)?;
            } else {
                let more: Vec<[[f32; 4]; 3]> = pmx.vertices.iter().map(|v| std::array::from_fn(|i| v.additional_uv[i + 1])).collect();
                engine.set_geometry(MESH, &vertices, &more, &indices)?;
            }
            // Чего у движка ещё нет, читается в фоне.
            let new: Vec<TextureKey> = materials.iter().flat_map(MaterialDesc::texture_keys).filter(|k| live.wanted.insert(*k)).collect();
            if !new.is_empty() {
                // Не дочитанное прошлым потоком запрашивается снова: его канал сейчас закроется.
                let missing: Vec<TextureKey> = live.wanted.iter().copied().filter(|k| !engine.has_texture(MESH, *k)).collect();
                let (sender, receiver) = std::sync::mpsc::channel();
                live.textures = Some(receiver);
                let (textures, dir, ctx) = (pmx.textures.clone(), model.base_dir(), ui.ctx().clone());
                std::thread::spawn(move || {
                    let pmx = Pmx { textures, ..Pmx::default() };
                    for key in missing {
                        if sender.send((key, pmx_render::load_texture(&pmx, &dir, &options, key).ok())).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                });
            }
            live.key = Some(key);
        }
        while let Some(Ok((key, image))) = live.textures.as_ref().map(|t| t.try_recv()) {
            if let Some(image) = image {
                engine.set_texture(MESH, key, &image)?;
            }
        }

        let (mut paint, mut scene) = (vec![None; pmx.materials.len()], Vec::new());
        for item in self.effects.list.iter().filter(|i| i.on) {
            let Some(Ok(effect)) = &item.loaded else { continue };
            match (&item.scope, effect.order) {
                (_, Order::Before | Order::After) => scene.push(effect.clone()),
                (Scope::Whole, _) => paint.fill(Some(effect.clone())),
                (Scope::Materials(own), _) => {
                    for n in own {
                        if let Some(slot) = paint.get_mut(*n) {
                            *slot = Some(effect.clone());
                        }
                    }
                }
            }
        }

        let time = live.started.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
        let elapsed = time - std::mem::replace(&mut live.last, time);
        ui.input(|i| {
            if let Some(at) = i.pointer.latest_pos() {
                let at = (at - rect.min) / rect.size();
                live.pointer.at = [at.x * 2.0 - 1.0, 1.0 - at.y * 2.0];
            }
            let buttons = [egui::PointerButton::Primary, egui::PointerButton::Middle, egui::PointerButton::Secondary];
            for (state, button) in live.pointer.buttons.iter_mut().zip(buttons) {
                if i.pointer.button_pressed(button) {
                    let [x, y] = live.pointer.at;
                    *state = [x, y, 1.0, time];
                }
                state[2] = if i.pointer.button_down(button) { 1.0 } else { 0.0 };
            }
        });
        let show = *self.settings.show();
        // Сеткой эффект рисует те же грани, только без заливки; тени на полу у неё нет.
        let wireframe = legacy && show.old.mode == crate::settings::OldMode::Wire;
        let (pose, weights) = (shown.map(|s| s.0), shown.map(|s| &s.0.morph_weights));
        let part = |name: &str| {
            let Some(i) = pmx.bones.iter().position(|b| b.name == name) else {
                let i = pmx.morphs.iter().position(|m| m.name == name)?;
                return Some(Control::Number(weights.and_then(|w| w.get(i)).copied().unwrap_or(0.0)));
            };
            let place = Mat4::from_translation(pmx.bones[i].position.into());
            Some(Control::Bone(pose.map_or(place, |p| p.global[i])))
        };
        // Эффект всего кадра в MMD стоит на аксессуаре: здесь это пустышка с размером и непрозрачностью по умолчанию.
        let accessory = |name: &str| match name {
            "Si" => Some(Control::Number(10.0)),
            "Tr" => Some(Control::Number(1.0)),
            _ => None,
        };
        let name = file_name(&model.source);
        let moving = scene.iter().chain(paint.iter().flatten()).any(|e: &Rc<pmx_effect::Effect>| e.moves());
        let mut objects = vec![Object {
            mesh: MESH,
            name: &name,
            accessory: false,
            shown: true,
            world: Mat4::IDENTITY,
            away: false,
            hidden: &model.hidden,
            masked: &[],
            additive: false,
            ground_shadow: true,
            cast_shadow: true,
            paint: Paint::Each(paint),
            scene: None,
            control: &part,
            attached: None,
        }];
        objects.extend(scene.into_iter().map(|effect| Object {
            mesh: NOTHING,
            name: "",
            accessory: true,
            shown: true,
            world: Mat4::from_scale(Vec3::splat(10.0)),
            away: false,
            hidden: &[],
            masked: &[],
            additive: false,
            ground_shadow: false,
            cast_shadow: false,
            paint: Paint::Plain,
            scene: Some(effect),
            control: &accessory,
            attached: None,
        }));
        let (min, max) = model.gpu.bounds;
        let [r, g, b] = background.map(|c| c * 0.6);
        let motion_time = self.playback.as_ref().map_or(0.0, |p| p.frame / 30.0);
        let frame = Frame {
            width: size.0,
            height: size.1,
            lens: Lens::from_camera(&self.camera, size.0 as f32 / size.1.max(1) as f32),
            background,
            cloths: &[],
            lines: &[],
            light_direction: show.light.into(),
            light_color: show.light_color,
            shadow: show.self_shadow.then(|| Sun::around(show.light.into(), (min + max) * 0.5, min.distance(max).max(0.1) * 0.65)),
            ground_shadow: (show.ground_shadow && !wireframe && self.camera.eye().y > 0.0).then_some([r, g, b, 1.0]),
            smooth: true,
            wireframe,
            late: false,
            edges: self.show_edges,
            ghost: false,
            edge_source: match (legacy, self.effects.own_edge) {
                (false, _) => EdgeSource::Mme,
                (true, false) => EdgeSource::Usual,
                (true, true) => EdgeSource::Effect,
            },
            edge_scale: show.edge_scale,
            time,
            elapsed,
            motion_time,
            motion_elapsed: motion_time - std::mem::replace(&mut live.motion, motion_time),
            pointer: live.pointer,
            objects: &objects,
            before_ground: 0,
            aside: &|_, _, _| None,
        };
        let pixels = engine.render(&frame)?;
        if moving {
            ui.ctx().request_repaint();
        }

        let device = &self.gpu.device;
        let extent = wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 };
        if live.texture.as_ref().is_none_or(|(t, _)| t.size() != extent) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("кадр эффектов"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Bgra8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            live.texture = Some((texture, view));
        }
        let Some((texture, view)) = &live.texture else { return Ok(None) };
        self.gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &pixels,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size.0 * 4), rows_per_image: Some(size.1) },
            extent,
        );
        Ok(Some(self.renderer.picture(device, view)))
    }
}
