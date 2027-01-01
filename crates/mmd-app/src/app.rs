//! Состояние программы и то, что происходит между кадрами окна: загрузка, проигрывание, физика.

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::{egui, egui_wgpu};
use mmd_scene::{
    Channel, Curve, Desk, Id, MMD_STEP, ModelNow, Opened, PhysicsMode, PlaceValue, Project, Settings as SceneSettings, Stage, Staging,
    Studio, Target,
};
use pmx_render::{PrepareOptions, Quality, Renderer};

use crate::backdrop;
use crate::cast::{Cast, Ready, Shown};
use crate::command::Command;
use crate::dialogs::Dialog;
use crate::fault::Kind;
use crate::files::{self, Done, Job};
use crate::settings::{Look, Settings};
use crate::sound::{FPS, Player, Wave};
use crate::timeline::Timeline;
use crate::view::View;

pub const APP_NAME: &str = "Sabi Dance";

/// Заголовок сообщений об эффектах: в MMD их показывает MME.
pub(crate) const MME: &str = "MikuMikuEffect";

/// Какой бит `folded` у каждой панели по порядку файла: камера, свет, аксессуары, кости, морфы, тень.
const PANELS: [u8; 6] = [2, 3, 5, 0, 1, 4];

/// Параметры запуска.
#[derive(Default)]
pub struct Launch {
    /// Проекты, модели и движения, которые надо открыть сразу.
    pub files: Vec<PathBuf>,
    /// Файл настроек; без него программа берёт обычные и ничего не записывает.
    pub settings: Option<PathBuf>,
    /// Папка программы: рядом с ней лежит `Data`. Пусто — там, где сам файл программы.
    pub home: Option<PathBuf>,
    /// Работа без человека: системные окна выбора файла не открываются, звук молчит.
    pub headless: bool,
}

/// Сколько секунд движения физика догоняет за один показанный кадр.
const LATE: f32 = 1.0;

/// Идущее проигрывание.
pub(crate) struct Play {
    since: Instant,
    from: f32,
    to: f32,
    /// Кадр, на котором стояли до проигрывания.
    home: f32,
}

/// Панель кривых.
pub(crate) struct Curves {
    /// Какая кривая показана: номер строки списка, а без неё — `curve::NO_ROW`.
    pub row: usize,
    /// Кривые панели нового вида, когда ключа под рукой нет; они же пишутся при «auto».
    pub own: [Curve; 6],
    /// Скопированные кривые, у каждой строки своя.
    pub copied: Option<[Curve; 6]>,
    pub drag: Option<usize>,
}

/// То, по чему видно, надо ли пересчитывать позы.
#[derive(Clone, PartialEq)]
struct Now {
    frame: f32,
    models: Vec<(Id, ModelNow, f32, bool)>,
    places: Vec<(Id, PlaceValue)>,
    gravity: mmd_scene::GravityValue,
    settings: SceneSettings,
    ghost: bool,
    wireframe: bool,
    classic: bool,
}

/// Всё в моделях, от чего зависит кадр.
fn states(project: &Project) -> Vec<(Id, ModelNow, f32, bool)> {
    project.models.iter().map(|m| (m.id, m.now.clone(), m.edge_width, m.self_shadow)).collect()
}

/// Номер версии и, у пробных сборок, из чего они собраны.
pub fn version() -> String {
    let build = option_env!("PMX_BUILD").map(|b| format!(" ({b})")).unwrap_or_default();
    format!("{}{build}", env!("CARGO_PKG_VERSION"))
}

pub struct App {
    /// Архив для отладки.
    pub(crate) desk: sabi_report::Desk,
    pub(crate) gpu: egui_wgpu::RenderState,
    pub(crate) renderer: Renderer,
    pub(crate) quality: Quality,
    pub(crate) cast: Cast,
    pub(crate) studio: Studio,
    pub(crate) stage: Stage,
    pub(crate) settings: Settings,
    settings_path: Option<PathBuf>,
    written: Settings,
    /// Файл проекта.
    pub(crate) path: Option<PathBuf>,
    pub(crate) view: View,
    pub(crate) timeline: Timeline,
    pub(crate) curves: Curves,
    /// Что правили в прошлом кадре: по нему видно, что перешли к другой модели или к сцене.
    faced: Target,
    pub(crate) play: Option<Play>,
    pub(crate) player: Option<Player>,
    pub(crate) backs: crate::backdrop::Backs,
    pub(crate) effects: crate::effects::Effects,
    pub(crate) home: PathBuf,
    /// Куда сохранить или что взять вместо ненайденного файла, если спросить некого: окна нет, программу ведёт тест.
    pub answer: Option<PathBuf>,
    pub(crate) kinect: crate::kinect::Kinect,
    /// Скопированное в окне тел и соединений.
    pub(crate) copied_rig: crate::rig::Copied,
    /// Идёт запись картинки или видео: кадр нужен целиком готовым.
    pub(crate) writing: bool,
    pub(crate) dialogs: Vec<Dialog>,
    pub(crate) job: Option<Job>,
    /// Прежний вид: модель прочитана и ждёт, согласятся ли с условиями её автора.
    guest: Option<Box<Ready>>,
    /// Что загрузить, когда освободится чтение.
    waiting: VecDeque<(PathBuf, bool)>,
    /// Аксессуар грузят кнопкой: MMD, подсветив его строку, тут же переходит на строку камеры.
    pub(crate) camera_after_load: bool,
    /// Брошенные в окно файлы, до которых ещё не дошла очередь.
    pub(crate) dropped: VecDeque<PathBuf>,
    /// Последнее сообщение и когда оно показано.
    pub(crate) notice: Option<(String, Instant)>,
    now: Option<Now>,
    /// До какого времени считать физику без новых изменений.
    awake: Instant,
    last: Instant,
    /// Тела надо поставить на места заново.
    pub(crate) jump: bool,
    /// Команду дала клавиша.
    by_key: bool,
    /// Сколько секунд держат стрелку.
    pub(crate) holding: f32,
    pub(crate) fps: f32,
    /// Счётчик кадров прежнего вида.
    pub(crate) beat: crate::view::Beat,
    /// Где окно назначений открывало файлы в последний раз: MME помнит это, пока работает.
    pub(crate) mapped: std::collections::HashMap<String, PathBuf>,
    /// Окно закрывается после вопроса о несохранённом.
    pub(crate) leaving: bool,
    /// Модель доработали, но в файл не записали.
    pub(crate) enhanced: bool,
    /// Чем заменены общие картинки теней: модель и номер → файл.
    pub(crate) toons: std::collections::HashMap<(mmd_scene::Id, u8), PathBuf>,
    /// Цвета из `Data\color.txt` рядом с программой, как у MMD.
    pub(crate) colors: Vec<[u8; 3]>,
    /// Идущая запись видео.
    pub(crate) export: Option<crate::export::Export>,
    /// Что показывают текстуры-экраны: строка меню «background».
    /// Строка списка IK и галочки «модель» и «кость» у кнопки слежения.
    pub(crate) ik: usize,
    /// За чем следует вид при правке модели: точка вращения отсчитана для этого выбора.
    pub(crate) held: Option<crate::view::Held>,
    pub(crate) headless: bool,
    /// Звукового устройства нет: так велела проверка.
    deaf: bool,
    /// Меню прежнего вида было открыто в прошлом кадре.
    pub(crate) menu_open: bool,
    /// Свёрнутые панели прежнего вида, по биту на панель.
    pub(crate) folded: u8,
    /// Что происходит с панелями нового вида: какую тащат, какая развёрнута.
    pub(crate) dock: sabi_ui::dock::State,
    /// Кнопка мыши нажата в отдельном окне с панелями.
    pub(crate) pressed_outside: bool,
}

/// Забрать нажатие клавиши, которой Ctrl и Shift в MMD не мешают.
fn take_held(input: &mut egui::InputState, command: Command, key: egui::Key) -> bool {
    let before = input.events.len();
    input.events.retain(|event| {
        let egui::Event::Key { key: now, pressed: true, modifiers, .. } = event else { return true };
        *now != key || modifiers.alt || modifiers.command && crate::command::is_step(command)
    });
    input.events.len() < before
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, launch: Launch) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let gpu = cc.wgpu_render_state.clone().ok_or(t!("не удалось запустить отрисовку на видеокарте"))?;
        let mut settings = launch.settings.as_deref().map(Settings::load).unwrap_or_default();
        if settings.look == Look::Legacy {
            settings.start_as_mmd();
        }
        crate::i18n::set_language(&settings.language, settings.look == Look::Legacy);
        crate::theme::fonts(&cc.egui_ctx);
        crate::theme::apply(&cc.egui_ctx, &settings);
        let quality = Quality { samples: samples(settings.antialias), mipmaps: settings.mipmap, fine_shadow: settings.fine_shadow };
        let renderer = Renderer::with(&gpu.device, &gpu.queue, quality);
        let now = Instant::now();
        let beside = || std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.to_owned()));
        let home = launch.home.or_else(beside).unwrap_or_default();
        let mut app = Self {
            desk: Default::default(),
            renderer,
            quality,
            gpu,
            cast: Cast::default(),
            studio: Studio::new(),
            stage: Stage::new(),
            written: settings.clone(),
            settings,
            settings_path: launch.settings,
            path: None,
            view: View::new(),
            timeline: Timeline::default(),
            curves: Curves { row: 3, own: [mmd_scene::LINEAR; 6], copied: None, drag: None },
            faced: Target::Stage,
            play: None,
            player: None,
            backs: crate::backdrop::Backs::default(),
            effects: crate::effects::Effects::default(),
            home,
            answer: None,
            kinect: Default::default(),
            copied_rig: Default::default(),
            writing: false,
            dialogs: Vec::new(),
            job: None,
            guest: None,
            waiting: VecDeque::new(),
            camera_after_load: false,
            dropped: VecDeque::new(),
            notice: None,
            now: None,
            awake: now,
            last: now,
            jump: true,
            by_key: false,
            holding: 0.0,
            fps: 0.0,
            beat: Default::default(),
            mapped: Default::default(),
            leaving: false,
            enhanced: false,
            toons: Default::default(),
            colors: Vec::new(),
            export: None,
            ik: 0,
            held: None,
            headless: launch.headless,
            deaf: false,
            menu_open: false,
            folded: 0,
            dock: Default::default(),
            pressed_outside: false,
        };
        if !launch.headless {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(RawWindowHandle::Win32(own)) = cc.window_handle().map(|h| h.as_raw()) {
                sabi_ui::native::set_main(own.hwnd.get());
            }
            app.watch();
            let near = app.home.join("Data").join("color.txt");
            app.colors = Some(near).filter(|p| p.is_file()).and_then(|p| crate::colors::Colors::read(&p).ok()).unwrap_or_default();
        }
        app.recall_size();
        if app.is_legacy() {
            (app.view.separate, app.view.on_top) = (app.settings.separate, app.settings.on_top);
            app.view.tool = crate::view::Tool::Off;
        }
        for file in launch.files {
            app.open_file(&file, &cc.egui_ctx);
        }
        Ok(app)
    }

    /// Размер картинки MMD помнит между запусками, и новый проект его не меняет.
    pub(crate) fn recall_size(&mut self) {
        if self.is_legacy() {
            self.studio.project.settings.size = self.settings.screen;
        }
    }

    /// Записывать всё, что поможет разобраться в вылете, и рассказать о прошлом.
    fn watch(&mut self) {
        let info = self.gpu.adapter.get_info();
        sabi_ui::crash::note(format!("видеокарта: {} ({}, {:?})", info.name, info.driver_info, info.backend));
        // Обычно такая ошибка закрывает программу. Лучше неверный кадр, чем потерянная сцена.
        self.gpu.device.on_uncaptured_error(std::sync::Arc::new(|e: eframe::wgpu::Error| sabi_ui::crash::trouble(e.to_string())));
        self.gpu.device.set_device_lost_callback(|why, text| sabi_ui::crash::note(format!("видеокарта отключилась: {why:?} {text}")));
        if let Some(report) = sabi_ui::crash::last() {
            self.desk.fallen(report);
        }
    }

    pub(crate) fn options(&self) -> PrepareOptions {
        PrepareOptions { max_texture_size: self.gpu.device.limits().max_texture_dimension_2d, ..PrepareOptions::default() }
    }

    /// Первая из едущих строк шкалы.
    pub fn timeline_row(&self) -> f32 {
        self.timeline.row
    }

    /// Первый видимый кадр шкалы.
    pub fn timeline_first(&self) -> f32 {
        self.timeline.first
    }

    pub fn studio(&self) -> &Studio {
        &self.studio
    }

    /// Позы и тела, какими их видно в окне.
    pub fn stage(&self) -> &Stage {
        &self.stage
    }

    pub fn studio_mut(&mut self) -> &mut Studio {
        &mut self.studio
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn settings_mut(&mut self) -> &mut Settings {
        &mut self.settings
    }

    /// Что сейчас делается в стороне: для строки внизу окна.
    pub fn busy(&self) -> Option<String> {
        let effects = self.effects.building();
        let effects = (effects > 0).then(|| t!("собираются эффекты: осталось {}", effects));
        self.job.as_ref().map(|j| t!("загружается: {}", j.title)).or(effects)
    }

    pub fn is_loading(&self) -> bool {
        self.job.is_some() || !self.waiting.is_empty()
    }

    pub(crate) fn say(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), Instant::now()));
    }

    /// Показать ошибку отдельным окном: её нельзя пропустить.
    pub(crate) fn fail(&mut self, text: impl Into<String>) {
        let text = text.into();
        sabi_ui::crash::note(format!("сообщение: {text}"));
        // Одно и то же сообщение не складывается в стопку.
        if !self.dialogs.iter().any(|d| matches!(d, Dialog::Message(shown) if *shown == text)) {
            self.dialogs.push(Dialog::Message(text));
        }
    }

    // ─────────────── файлы ───────────────

    /// Открыть файл любого известного рода: так же, как если бросить его в окно.
    pub fn open_file(&mut self, path: &Path, ctx: &egui::Context) {
        let kind = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        match kind.as_str() {
            "pmx" | "pmd" => self.load(path, false, ctx),
            "x" | "vac" => self.load(path, true, ctx),
            "pmm" => self.open_project(path, ctx),
            "vmd" => self.load_motion(path),
            "vpd" => self.load_pose(path),
            "wav" => self.load_sound(path),
            "vsq" if self.is_legacy() => self.load_lips(path),
            "fx" | "fxsub" => self.give_effect(path),
            "emm" => drop(self.read_effects(path)),
            "avi" | "mp4" | "mkv" | "webm" | "mov" | "wmv" => self.load_back_video(path),
            "png" | "jpg" | "jpeg" | "bmp" | "tga" => self.load_back_picture(path),
            // Как MMD: запись датчика ложится только на модель.
            "oni" if self.is_legacy() && self.studio.model().is_none() => self.inform(t!("открыть файл oni"), t!("Выберите модель!")),
            "oni" if self.is_legacy() => crate::kinect::open(self, path.to_owned()),
            _ => self.fail(t!("{}: такие файлы программа не открывает", files::name(path))),
        }
    }

    pub fn save_picture(&mut self, path: &Path) -> Result<(), String> {
        crate::export::picture(self, path)
    }

    /// Записать, что файл открывают: и в журнал, и в список для архива.
    fn touch(&mut self, path: &Path) {
        sabi_ui::crash::note(format!("открыть {}", path.display()));
        self.desk.opened(path);
    }

    pub fn load(&mut self, path: &Path, accessory: bool, ctx: &egui::Context) {
        self.touch(path);
        self.waiting.push_back((path.to_owned(), accessory));
        self.next_load(ctx);
    }

    /// Рассказать об оборвавшемся запуске: `report` — его журнал.
    pub fn after_crash(&mut self, report: PathBuf) {
        self.desk.fallen(report);
    }

    /// Записать собранный архив для отладки, не спрашивая, куда.
    pub fn save_archive(&mut self, path: PathBuf, ctx: &egui::Context) {
        let settings = serde_json::to_value(&self.settings).unwrap_or_default();
        self.desk.save(path, &format!("{APP_NAME} {}", version()), settings, ctx);
    }

    fn next_load(&mut self, ctx: &egui::Context) {
        if self.job.is_none()
            && self.guest.is_none()
            && let Some((path, accessory)) = self.waiting.pop_front()
        {
            self.job = Some(files::read(path, accessory, self.options(), ctx));
        }
    }

    /// Модель, о которой ещё спрашивают, больше не нужна.
    fn forget_guest(&mut self) {
        self.guest = None;
        self.dialogs.retain(|d| !matches!(d, Dialog::Box { ask: Some(crate::ask::Ask::Terms), .. }));
    }

    pub(crate) fn open_project(&mut self, path: &Path, ctx: &egui::Context) {
        self.touch(path);
        self.stop();
        self.waiting.clear();
        self.forget_guest();
        self.job = Some(files::open_project(path.to_owned(), self.options(), ctx));
    }

    fn put(&mut self, id: Id, ready: &Ready) {
        let light = self.effects.draw_all(self.view.wireframe);
        self.cast.put(&self.gpu.device, &self.gpu.queue, &self.renderer, id, ready, light);
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.job else {
            // Отмена удаления возвращает модель, а её фигуры в видеопамяти уже может не быть.
            let light = self.effects.draw_all(self.view.wireframe);
            if light {
                self.cast.lighten(&self.gpu.device, &self.gpu.queue, &self.renderer);
            }
            let missing = self.cast.missing(&self.studio.project, !light);
            if !missing.is_empty() {
                self.job = Some(files::prepare(missing, self.options(), ctx));
            } else {
                self.next_load(ctx);
            }
            return;
        };
        let (question, result) = (job.questions.try_recv(), job.result.try_recv());
        if let Ok(question) = question {
            self.ask_for_missing(question);
        }
        let Ok(result) = result else { return };
        let file = self.job.take().and_then(|j| j.file);
        let by_button = std::mem::take(&mut self.camera_after_load);
        sabi_ui::crash::note("прочитано");
        match result {
            Err(message) => match file {
                Some((kind, path)) => self.unread(kind, &path, message),
                None => self.fail(message),
            },
            Ok(Done::Cancelled) => {}
            Ok(Done::Model(ready)) if self.is_legacy() => self.greet(ready),
            Ok(Done::Model(ready)) => {
                self.take_model(&ready);
                let info = &ready.asset.pmx.info;
                let (name, comment) = if crate::i18n::prefers_english() && !info.comment_en.trim().is_empty() {
                    (&info.name_en, &info.comment_en)
                } else {
                    (&info.name, &info.comment)
                };
                if !comment.trim().is_empty() {
                    self.dialogs.push(Dialog::Terms { name: name.clone(), text: comment.clone() });
                }
            }
            Ok(Done::Accessory(ready, vac)) => {
                let before = self.studio.accessory;
                self.studio.checkpoint();
                let id = self.studio.bring_accessory(ready.asset.clone(), vac.as_ref());
                self.studio.accessory = Some(id).or(before);
                self.studio.touch_row(Channel::Accessory(id));
                if by_button {
                    self.studio.touch_row(Channel::Camera);
                }
                self.put(id, &ready);
                self.effects.adopt(id, &ready.asset);
            }
            Ok(Done::Figures(all)) => {
                all.iter().for_each(|(id, ready)| self.put(*id, ready));
                // У новой фигуры вершины ещё не в позе.
                self.now = None;
            }
            Ok(Done::Project(done)) => {
                let (path, opened, ready) = *done;
                self.set_project(opened, ctx);
                self.settings.remember(&path);
                for (id, asset) in crate::effects::objects(&self.studio.project) {
                    self.effects.adopt(id, asset);
                }
                let emm = path.with_extension("emm");
                if emm.is_file() {
                    self.effects.log += &format!("AutoLoading: {}\n\n", emm.display());
                    self.read_effects(&emm);
                }
                // После эффектов: с ними крупные картинки обычному виду не нужны.
                ready.iter().for_each(|(id, ready)| self.put(*id, ready));
                self.path = Some(path);
            }
        }
        self.next_load(ctx);
        ctx.request_repaint();
    }

    /// Как MMD: условия автора спрашиваются, пока модели в сцене ещё нет.
    fn greet(&mut self, ready: Box<Ready>) {
        let info = &ready.asset.pmx.info;
        let english = crate::i18n::prefers_english();
        let bare = english && crate::files::lacks_english(&ready.asset.path);
        let comment = if english && !info.comment_en.trim().is_empty() { &info.comment_en } else { &info.comment };
        let comment = if comment.trim().is_empty() { t!("нет сведений").to_owned() } else { comment.clone() };
        let silent = bare && info.comment.trim().is_empty();
        if bare {
            self.inform(
                t!("внимание!"),
                t!(
                    "В этой модели нет английских данных.\n\nЕё имена показаны по-японски.\nЕсли на компьютере нет японского шрифта, они будут выглядеть неправильно."
                ),
            );
        }
        // О такой модели MMD говорит только это; наш вопрос остаётся, если автору есть что сказать.
        if silent {
            return self.take_model(&ready);
        }
        self.question(t!("о модели"), comment, crate::ask::Ask::Terms);
        self.guest = Some(ready);
    }

    /// Ответ об условиях автора: без согласия модель в сцену не попадает.
    pub(crate) fn admit(&mut self, yes: bool) {
        if let Some(ready) = self.guest.take().filter(|_| yes) {
            self.take_model(&ready);
        }
    }

    fn take_model(&mut self, ready: &Ready) {
        let id = self.studio.add_model(ready.asset.clone());
        // Кости новой модели видны, даже если у прежней их спрятали.
        if self.view.tool == crate::view::Tool::Off {
            self.view.tool = crate::view::Tool::Select;
        }
        self.put(id, ready);
        self.effects.adopt(id, &ready.asset);
        self.jump = true;
        self.timeline.home();
        if !ready.prepared.problems.is_empty() {
            self.say(ready.prepared.problems.iter().map(|p| crate::i18n::dynamic(p)).collect::<Vec<_>>().join("; "));
        }
    }

    fn set_project(&mut self, opened: Opened, ctx: &egui::Context) {
        let Opened { project, frame, target, bone_tool, desk, notes } = opened;
        self.reset(project, frame, target);
        if self.is_legacy() {
            self.restore(&desk);
        }
        self.view.tool = crate::view::Tool::from_number(bone_tool);
        let settings = self.studio.project.settings.clone();
        if let Some(path) = &settings.sound {
            self.load_sound(path);
        }
        if let Some(path) = &settings.picture.path {
            self.backs.load_picture(path, &self.gpu, &self.renderer);
        }
        if let Some(path) = &settings.video.path {
            // Проект остаётся рабочим и без видео.
            if let Err(e) = self.backs.load_video(path, ctx) {
                self.say(format!("{}: {e}", files::name(path)));
            }
        }
        self.studio.project.settings = settings;
        self.studio.mark_saved();
        self.dialogs.retain(|d| !matches!(d, Dialog::Terms { .. }));
        if !notes.is_empty() {
            self.fail(notes.iter().map(|n| crate::i18n::dynamic(n)).collect::<Vec<_>>().join("\n"));
        }
    }

    /// Вернуть окно, с каким сохранён проект. Ширину шкалы MMD тоже читает, но тут же считает заново по своей доле окна.
    fn restore(&mut self, desk: &Desk) {
        self.folded = PANELS.iter().zip(desk.panels).filter(|(_, open)| !open).fold(0, |folded, (bit, _)| folded | 1 << bit);
        self.studio.accessory = desk.accessory.or(self.studio.accessory);
        self.view.edited = desk.model;
        // Дальность тени MMD между ключами держит.
        let (frame, p) = (self.studio.frame(), &mut self.studio.project);
        p.shadow_now = p.shadow.at_by(frame, true);
        self.timeline.start_at(desk.first as f32);
    }

    /// Проект для записи вместе с тем, что MMD помнит об окне.
    pub(crate) fn pmm(&self, place: &dyn Fn(&Path) -> PathBuf) -> mmd_format::pmm::Pmm {
        let (project, target) = (&self.studio.project, self.studio.target);
        let mut pmm = project.to_pmm_with(self.studio.at(), target, place);
        pmm.playback.bone_tool = self.view.tool.number();
        if self.is_legacy() {
            let desk = Desk {
                panels: PANELS.map(|bit| self.folded & (1 << bit) == 0),
                wide: self.timeline.wide,
                first: self.timeline.first as u32,
                model: if let Target::Model(id) = target { Some(id) } else { self.view.edited },
                accessory: self.studio.accessory,
            };
            desk.put(project, &mut pmm);
        }
        pmm
    }

    pub(crate) fn reset(&mut self, project: Project, frame: u32, target: Target) {
        self.stop();
        self.cast.clear();
        self.stage = Stage::new();
        // MMD сперва очищает сцену, а уже потом выбирает то, что правили.
        self.studio.target = Target::Stage;
        self.face();
        let physics_button = self.studio.physics_button;
        self.studio = Studio::open(project, frame, target);
        self.studio.physics_button = physics_button;
        self.face();
        self.held = Some(crate::view::Held::of(self));
        (self.path, self.player, self.now, self.jump) = (None, None, None, true);
        self.backs.clear();
        self.effects.clear();
        self.desk.forget();
        if self.is_legacy() {
            self.folded = 0;
        }
        self.timeline.home();
        self.timeline.kinds.clear();
        self.timeline.follow(frame as f32);
    }

    pub fn save_project(&mut self, path: &Path) -> bool {
        let pmm = self.pmm(&Path::to_owned);
        match mmd_format::write_file(path, &pmm.to_bytes()) {
            Ok(()) => {
                self.studio.mark_saved();
                self.settings.remember(path);
                self.path = Some(path.to_owned());
                self.keep_effects(path);
                self.say(t!("проект сохранён: {}", files::name(path)));
                true
            }
            Err(e) => {
                self.unwritten(true, &e);
                false
            }
        }
    }

    pub(crate) fn load_motion(&mut self, path: &Path) {
        self.touch(path);
        let read = std::fs::read(path).map_err(|e| t!("не удалось прочитать файл: {}", e));
        let vmd = match read.and_then(|d| mmd_format::vmd::Vmd::from_bytes(&d).map_err(|e| e.to_string())) {
            Ok(vmd) => vmd,
            Err(e) => return self.unread(Kind::Motion, path, e),
        };
        if self.is_legacy() {
            if self.motion_suits(&vmd, path) {
                self.studio.edit(|s| s.load_vmd(&vmd));
                self.jump = true;
            }
            return;
        }
        if vmd.is_camera_motion() && self.studio.target != Target::Stage {
            self.studio.set_target(Target::Stage);
        } else if !vmd.is_camera_motion() && self.studio.target == Target::Stage {
            return self.fail(t!("это движение модели: сначала выберите модель"));
        }
        let (used, all) = self.studio.edit(|s| s.load_vmd(&vmd));
        self.say(t!("движение загружено: костей {}, морфов {}", used, all));
        self.jump = true;
    }

    /// Загрузить движение, про которое уже спросили.
    pub(crate) fn take_motion(&mut self, path: &Path) {
        let vmd = std::fs::read(path).ok().and_then(|d| mmd_format::vmd::Vmd::from_bytes(&d).ok());
        if let Some(vmd) = vmd {
            self.studio.edit(|s| s.load_vmd(&vmd));
            self.jump = true;
        }
    }

    pub(crate) fn choose_language(&mut self, code: String) {
        if code == "en" && self.settings.language != "en" {
            self.settings.other_language = std::mem::take(&mut self.settings.language);
        }
        crate::i18n::set_language(&code, self.is_legacy());
        self.settings.language = code;
    }

    pub(crate) fn load_pose(&mut self, path: &Path) {
        self.touch(path);
        if self.studio.target == Target::Stage && self.is_legacy() {
            return self.inform(t!("открыть позу"), t!("Модель не выбрана: позу загрузить некому!"));
        }
        if self.studio.target == Target::Stage {
            return self.fail(t!("сначала выберите модель"));
        }
        let read = std::fs::read(path).map_err(|e| t!("не удалось прочитать файл: {}", e));
        match read.and_then(|d| mmd_format::vpd::Vpd::from_bytes(&d)) {
            Ok(vpd) => {
                let count = self.studio.edit(|s| s.load_vpd(&vpd));
                if count > 0 {
                    self.say(t!("поза загружена; у модели нет костей: {}", count));
                }
            }
            Err(e) => self.fail(crate::i18n::dynamic(&e)),
        }
        // MMD ставит тела на места, даже если файл не прочитался.
        self.jump |= self.is_legacy();
    }

    /// Поставить модели движения губ по файлу VSQ.
    pub(crate) fn load_lips(&mut self, path: &Path) {
        self.touch(path);
        if self.studio.model().is_none() {
            return self.inform(t!("открыть файл vsq"), t!("Модель не выбрана: губы синхронизировать не у кого!"));
        }
        let notes = match crate::lips::load(path) {
            Ok(notes) => notes,
            Err(e) if self.is_legacy() => return self.inform(crate::i18n::own!("разбор", "синхронизация губ"), e),
            Err(e) => return self.fail(e),
        };
        if self.is_legacy()
            && let Some(sound) = crate::lips::lacks(&self.studio)
        {
            return self.inform(t!("синхронизация губ"), t!("Губы не синхронизировать: в модели нет морфа «{}»!", sound));
        }
        let count = if self.is_legacy() {
            let (count, end) = self.studio.edit(|s| crate::lips::apply_classic(s, &notes));
            // MMD встаёт на конец последней ноты, а шкалу показывает за шесть кадров до него.
            self.step(end as f32);
            self.timeline.start_at(end.saturating_sub(6) as f32);
            count
        } else {
            self.studio.edit(|s| crate::lips::apply(s, &notes))
        };
        self.say(t!("поставлено ключей рта: {}", count));
    }

    /// Есть ли чем играть звук. Без окна устройства не ищут: его может не быть и у того, кто проверяет.
    pub(crate) fn has_sound(&self) -> bool {
        !self.deaf && (self.headless || crate::sound::is_available())
    }

    /// Дальше считать, что звукового устройства нет: для проверок.
    pub fn lose_sound(&mut self) {
        self.deaf = true;
    }

    pub(crate) fn complain_of_sound(&mut self) {
        self.inform(t!("ошибка DirectSound"), t!("WAV не проиграть: не удалось запустить DirectSound!"));
    }

    pub(crate) fn load_sound(&mut self, path: &Path) {
        self.touch(path);
        // Без устройства MMD звук не берёт. Имя файла в открытом проекте остаётся: его не потеряет сохранение.
        if self.is_legacy() && !self.has_sound() {
            return self.complain_of_sound();
        }
        match Wave::load(path) {
            Ok(wave) => {
                self.player = Some(Player::new(wave, self.loudness()));
                self.studio.project.settings.sound = Some(path.to_owned());
                self.studio.touch();
            }
            Err(e) => self.unread(Kind::Sound, path, format!("{}: {e}", files::name(path))),
        }
    }

    /// Куда поставить только что выбранный фон.
    fn behind(&self, path: &Path, size: [u32; 2]) -> mmd_scene::Backdrop {
        let frame = self.studio.project.settings.size;
        if !self.is_legacy() {
            return backdrop::fitted(path, size, frame);
        }
        backdrop::stretched(path, size, frame)
    }

    pub(crate) fn load_back_picture(&mut self, path: &Path) {
        if self.backs.load_picture(path, &self.gpu, &self.renderer) {
            self.studio.project.settings.picture = self.behind(path, self.backs.picture_size());
            self.studio.touch();
        } else {
            self.unread(Kind::Picture, path, t!("{}: не удалось прочитать картинку", files::name(path)));
        }
    }

    pub(crate) fn load_back_video(&mut self, path: &Path) {
        self.touch(path);
        let ctx = self.view.ctx.clone();
        match self.backs.load_video(path, &ctx.unwrap_or_default()) {
            Ok(size) => {
                self.studio.project.settings.video = self.behind(path, size);
                self.studio.touch();
            }
            Err(e) => self.unread(Kind::Video, path, format!("{}: {e}", files::name(path))),
        }
    }

    // ─────────────── эффекты ───────────────

    /// Взять назначения сцены из файла. `false` — он не прочитался.
    pub(crate) fn read_effects(&mut self, path: &Path) -> bool {
        self.touch(path);
        let Some(bytes) = self.mapping_file(path) else { return false };
        // MME не берёт из файла с ошибкой ничего, а новый вид берёт всё, что понял.
        if self.is_legacy()
            && let Err(flaw) = pmx_effect::check_emm(&bytes)
        {
            self.inform(MME, flawed(path, &flaw));
            return false;
        }
        let lost = self.effects.read(path, &bytes, &self.studio.project);
        if self.is_legacy() {
            if !lost.objects.is_empty() {
                let head = t!("Не удалось загрузить назначение эффектов для объектов:");
                self.inform(MME, format!("{}\n{head}\n\n  {}", path.display(), lost.objects.join("\n  ")));
            }
            self.tell_missing(&lost.files);
        }
        true
    }

    /// Содержимое `.emm` или `.emd`, если его удалось прочитать.
    pub(crate) fn mapping_file(&mut self, path: &Path) -> Option<Vec<u8>> {
        match std::fs::read(path) {
            Ok(bytes) if self.is_legacy() && !pmx_effect::is_known_version(&bytes) => {
                self.inform(MME, format!("{}\n{}", t!("MikuMikuEffect 0.37 не знает файлов EMM такого вида:"), path.display()));
                None
            }
            Ok(bytes) => Some(bytes),
            Err(e) => {
                self.fail(t!("не удалось прочитать файл: {}", e));
                None
            }
        }
    }

    /// Назвать назначенные эффекты, которых нет на диске.
    pub(crate) fn tell_missing(&mut self, files: &BTreeSet<PathBuf>) {
        if !files.is_empty() {
            let list: String = files.iter().map(|p| format!("\n{}", p.display())).collect();
            self.inform(MME, format!("{}\n{list}", t!("Этих файлов эффектов нет:")));
        }
    }

    /// Можно ли назначить эффект объекту. Прежний вид, как MME, отказывает эффектам всего кадра и тем, что не собираются.
    pub(crate) fn suits_object(&mut self, path: &Path) -> bool {
        #[cfg(windows)]
        if self.is_legacy()
            && let Ok(compiler) = pmx_effect::Compiler::shared()
        {
            use pmx_effect::Order;
            let file = path.display();
            let refusal = match compiler.order(path) {
                Ok(Order::Object) => return true,
                Ok(Order::After) => t!("Эффект после кадра назначить нельзя: {}", file),
                Ok(Order::Before) => t!("Эффект до кадра назначить нельзя: {}", file),
                Err(e) => unloaded(path, &crate::i18n::dynamic(&e)),
            };
            self.inform(MME, refusal);
            return false;
        }
        let _ = path;
        true
    }

    /// Записать назначения рядом с проектом, если так велено. MME пишет их всегда, а новый вид — когда есть что.
    fn keep_effects(&mut self, project: &Path) {
        let path = project.with_extension("emm");
        self.effects.changed = false;
        let any = self.is_legacy() || !self.effects.main.rows.is_empty() || self.effects.main.default.is_some() || path.is_file();
        if self.settings.effects_save
            && any
            && let Err(e) = self.effects.write(&path, &self.studio.project)
        {
            self.fail(e);
        }
    }

    /// Эффект, брошенный в окно, достаётся выбранной модели, а без неё — выбранному аксессуару.
    fn give_effect(&mut self, path: &Path) {
        let target = if let Target::Model(id) = self.studio.target { Some(id) } else { self.studio.accessory };
        let Some(id) = target else { return self.fail(t!("сначала выберите модель или аксессуар")) };
        if !self.suits_object(path) {
            return;
        }
        self.effects.main.row_mut(&id, None).effect = Some(Some(path.to_owned()));
        self.effects.changed = true;
    }

    /// Кадр сцены с эффектами, готовый к показу, или `None`, если их нет.
    pub(crate) fn effect_frame(
        &mut self,
        slot: usize,
        lens: pmx_render::Lens,
        size: [u32; 2],
        shown: Shown,
        ctx: &egui::Context,
    ) -> Option<pmx_render::Picture> {
        let Some(pixels) = self.effect_pixels(Some(slot), lens, size, shown, ctx) else {
            // Сцену рисует обычный вид, а картинки у него пока мелкие: крупные загрузит следующий кадр.
            if self.cast.is_light() && !self.effects.draw_all(self.view.wireframe) {
                ctx.request_repaint();
            }
            return None;
        };
        self.view.sheets[slot].show(&pixels, size, &self.gpu, &self.renderer)
    }

    /// То же точками BGRA. `slot` — номер окна, а у картинок и видео его нет.
    pub(crate) fn effect_pixels(
        &mut self,
        slot: Option<usize>,
        lens: pmx_render::Lens,
        size: [u32; 2],
        shown: Shown,
        ctx: &egui::Context,
    ) -> Option<Vec<u8>> {
        #[cfg(windows)]
        {
            let scene = crate::effect_frame::Scene {
                cast: &self.cast,
                project: &self.studio.project,
                stage: &self.stage,
                backs: &self.backs,
                slot,
                lens,
                shown,
                size,
                frame: self.studio.frame(),
                running: self.play.is_some() || self.writing,
                wait: self.writing,
                smooth: self.settings.antialias,
                reload: self.settings.effects_reload,
                check: match (self.is_legacy(), self.settings.effects_unchecked) {
                    (false, _) => pmx_effect::Check::Any,
                    (true, false) => pmx_effect::Check::Device,
                    (true, true) => pmx_effect::Check::Shaders,
                },
                options: self.options(),
            };

            let pixels = self.effects.render(&scene, ctx);
            let news = std::mem::take(&mut self.effects.live.news);
            for (path, text) in news {
                match path {
                    Some(path) if self.is_legacy() => self.inform(MME, unloaded(&path, &text)),
                    Some(path) => self.fail(format!("{}\n{text}", path.display())),
                    None => self.fail(text),
                }
            }
            if self.effects.live.moves {
                self.again(ctx);
            }
            pixels
        }
        #[cfg(not(windows))]
        {
            let _ = (slot, lens, size, shown, ctx);
            None
        }
    }

    /// Поставить фоновое видео на нынешний кадр.
    pub(crate) fn film(&mut self, wait: bool) {
        if self.studio.project.settings.video.shown {
            self.backs.film(f64::from(self.studio.frame() / FPS), wait, &self.gpu, &self.renderer);
        }
    }

    // ─────────────── проигрывание ───────────────

    pub fn is_recording(&self) -> bool {
        self.export.is_some()
    }

    /// Начать запись видео в файл; вид файла — по расширению.
    pub fn record(&mut self, path: &Path, frames: std::ops::RangeInclusive<u32>, fps: impl Into<f64>) -> Result<(), String> {
        let mut plan = crate::export::Plan::new(self);
        (plan.from, plan.to, plan.fps) = (*frames.start(), *frames.end(), fps.into() as f32);
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("avi")) {
            plan.format = crate::export::Format::Jpeg;
        }
        self.export = Some(crate::export::Export::start(self, path, &plan)?);
        Ok(())
    }

    /// Что не удалось в эффектах.
    /// Наибольшая сторона картинок моделей у обычного вида.
    pub fn largest_picture(&self) -> u32 {
        self.cast.largest_picture()
    }

    /// Журнал MME прежнего вида.
    pub fn effect_log(&self) -> &str {
        &self.effects.log
    }

    pub fn effect_problems(&self) -> Vec<String> {
        self.effects.live.problems()
    }

    /// Согласиться с условиями автора, не дожидаясь щелчка.
    pub fn accept_terms(&mut self) {
        let guest = self.guest.take();
        self.forget_guest();
        self.guest = guest;
        self.admit(true);
    }

    pub fn close_dialogs(&mut self) {
        self.guest = None;
        self.dialogs.clear();
    }

    pub fn is_playing(&self) -> bool {
        self.play.is_some()
    }

    pub(crate) fn start(&mut self) {
        let set = &self.studio.project.settings;
        let last = self.studio.project.last_frame() as f32;
        let end = if set.to > 0 { set.to as f32 } else { last };
        let from = if set.start_here { self.studio.frame() } else { set.from as f32 };
        // Без единого движения играть нечего, но звук проиграть можно. MMD длины звука не знает.
        let sound = self.player.as_ref().filter(|_| !self.settings.sound_off && !self.is_legacy());
        let to = if set.to > 0 { end } else { end.max(sound.map_or(0.0, |p| p.wave.seconds() * FPS)) };
        // В MMD проигрывание начнётся и тут же кончится.
        if to <= from && !self.is_legacy() {
            return self.say(t!("проигрывать нечего"));
        }
        self.play = Some(Play { since: Instant::now(), from, to, home: self.studio.frame() });
        // С кадра, на котором стоим, волосы и одежда в MMD движутся дальше.
        self.jump |= !self.is_legacy() || from != self.studio.frame();
        self.studio.play_to(from, self.releases());
        self.sound_from(from);
    }

    fn sound_from(&mut self, frame: f32) {
        if !self.settings.sound_off
            && !self.headless
            && let Some(player) = &mut self.player
            && !player.play(frame)
        {
            self.say(t!("звуковое устройство не найдено"));
        }
    }

    pub(crate) fn stop(&mut self) {
        if let Some(player) = &self.player {
            player.stop();
        }
        if let Some(play) = self.play.take() {
            let here = self.studio.project.settings.stop_here;
            let frame = if here { self.studio.frame().floor() } else { play.home };
            self.studio.play_to(frame, self.releases());
            if !self.is_legacy() {
                self.timeline.follow(frame);
            } else if here {
                // При любой ширине шкалы MMD оставляет слева шесть кадров, а без «стоп-кадра» шкалу не трогает.
                self.timeline.start_at((frame - 6.0).max(0.0));
            }
            self.jump = true;
        }
    }

    /// Перейти на кадр руками. MMD при этом ставит тела на места, даже если кадр тот же.
    pub fn go(&mut self, frame: f32) {
        self.jump |= self.is_legacy();
        self.step(frame);
    }

    /// То же, но тела встают на места, только если кадр не соседний: так ходят кнопки «<» и «>».
    pub(crate) fn step(&mut self, frame: f32) {
        let frame = frame.max(0.0).round();
        // MMD встаёт на кадр заново, даже если уже стоит на нём: незаписанная поза пропадает, шкала едет к нему.
        if frame == self.studio.frame() && !self.is_legacy() {
            return;
        }
        self.studio.leave_frame();
        self.jump |= (frame - self.studio.frame()).abs() > 1.0;
        self.studio.seek(frame);
        self.timeline.follow(frame);
        if self.settings.sound_with_frame
            && !self.settings.sound_off
            && let Some(player) = &mut self.player
        {
            player.blip(frame, self.settings.look == Look::Legacy);
        }
    }

    /// Сдвинуть время. Возвращает, сколько секунд сцены прошло.
    fn tick(&mut self) -> f32 {
        let now = Instant::now();
        let real = now.duration_since(self.last).as_secs_f32();
        self.last = now;
        self.beat.step(real);
        self.fps += (1.0 / real.max(1e-3) - self.fps) * 0.1;
        // Сколько из этого посчитает физика, в прежнем виде решает она сама: не больше десяти шагов.
        let Some(play) = &self.play else { return if self.is_legacy() { real } else { real.min(0.1) } };
        let frame = play.from + play.since.elapsed().as_secs_f32() * FPS;
        let (from, to) = (play.from, play.to);
        let was = self.studio.frame();
        if frame < to {
            self.studio.play_to(frame, self.releases());
            // У MMD шкала во время проигрывания стоит.
            if !self.is_legacy() {
                self.timeline.follow(frame);
            }
            return ((frame - was) / FPS).max(0.0);
        }
        if self.studio.project.settings.repeat {
            // На каждом круге MMD читает поле «с кадра» заново, откуда бы ни начали.
            let from = if self.is_legacy() { self.studio.project.settings.from as f32 } else { from };
            self.studio.play_to(from, self.releases());
            if let Some(play) = &mut self.play {
                (play.since, play.from) = (Instant::now(), from);
            }
            self.sound_from(from);
            self.jump = true;
        } else {
            self.studio.play_to(to.max(from), self.releases());
            self.stop();
        }
        0.0
    }

    pub(crate) fn physics(&self) -> PhysicsMode {
        if self.play.is_some() && self.settings.physics_play { PhysicsMode::OnOff } else { self.studio.project.settings.physics }
    }

    /// Отпускать ли кости от физики раньше ключа, который её выключает: на ходу — и в режиме «on/off».
    fn releases(&self) -> bool {
        match self.physics() {
            PhysicsMode::Trace => true,
            PhysicsMode::OnOff => self.play.is_some(),
            _ => false,
        }
    }

    /// Привязать камеру к кости или отвязать. Картинка по возможности не прыгает: углы и расстояние
    /// остаются, а отвязанная камера смотрит туда же, куда смотрела.
    pub(crate) fn held_camera(&self, mut camera: mmd_scene::CameraValue, to: Option<mmd_scene::BoneRef>) -> mmd_scene::CameraValue {
        if camera.follow.is_some() != to.is_some() {
            if to.is_some() {
                camera.target = Default::default();
                if self.is_legacy() {
                    // MMD обнуляет всё: камера встаёт прямо в кость.
                    (camera.rotation, camera.distance) = Default::default();
                }
            } else {
                camera.target = self.stage.camera_target(&self.studio.project);
                camera.set_turn(self.stage.camera_turn(&self.studio.project));
            }
        }
        camera.follow = to;
        camera
    }

    pub(crate) fn hold_camera(&mut self, to: Option<mmd_scene::BoneRef>) {
        self.studio.project.camera_now = self.held_camera(self.studio.project.camera_now, to);
    }

    /// «non» в списке моделей камеры MMD: камера встаёт в двадцати перед костью, за которой следила.
    pub(crate) fn release_camera(&mut self) {
        let bone = self.stage.camera_bone(&self.studio.project);
        let camera = &mut self.studio.project.camera_now;
        if camera.follow.take().is_some() {
            camera.target = bone.unwrap_or_default();
            (camera.rotation, camera.distance) = (Default::default(), -20.0);
        }
    }

    pub(crate) fn shown(&self) -> Shown {
        Shown {
            axes: self.studio.project.settings.axes,
            wireframe: self.view.wireframe,
            ghost: self.view.ghost,
            hidden: self.view.hide_models,
            finish: self.studio.target == Target::Stage || self.play.is_some(),
            transparent: false,
            map: self.view.shadow_map && self.is_legacy(),
            classic: self.is_legacy(),
        }
    }

    /// Нарисовать следующий кадр, когда велит ограничение частоты. MMD держит его всегда и считает от начала
    /// прошлого кадра, новый вид — только пока играет.
    fn next_frame(&self, ctx: &egui::Context) {
        let legacy = self.is_legacy();
        let limit = self.studio.project.settings.fps_limit.filter(|_| legacy || self.play.is_some());
        let pace = limit.map_or(Duration::ZERO, |fps| Duration::from_secs_f32(1.0 / fps.max(1) as f32));
        ctx.request_repaint_after(if legacy { pace.saturating_sub(self.last.elapsed()) } else { pace });
    }

    /// То же для картинки, которая меняется сама: новый вид рисует её так часто, как может.
    pub(crate) fn again(&self, ctx: &egui::Context) {
        if self.is_legacy() {
            self.next_frame(ctx);
        } else {
            ctx.request_repaint();
        }
    }

    /// Что стало с телами. В режиме «trace» MMD двигает их, только пока играет или меняется кадр,
    /// — по две шестидесятых секунды на кадр, — а на шаге назад ставит на места.
    fn staging(&self, mode: PhysicsMode, seconds: f32) -> Staging {
        if self.jump {
            return Staging::Jump;
        }
        if !self.is_legacy() || mode != PhysicsMode::Trace || self.play.is_some() {
            return Staging::Advance(seconds);
        }
        match self.now.as_ref().map_or(0.0, |was| self.studio.frame() - was.frame) {
            0.0 => Staging::Hold,
            frames if frames > 0.0 => Staging::Advance(frames / FPS),
            _ => Staging::Jump,
        }
    }

    /// Догнать движение: пока до нынешнего кадра дальше одного шага физики, MMD ставит позу на каждую шестидесятую
    /// секунды и делает шаг. `place` ставит сцену на кадр. Возвращает, сколько секунд осталось на сам кадр.
    fn catch_up(&mut self, mode: PhysicsMode, seconds: f32, place: fn(&mut Self, f32)) -> f32 {
        let bodies = self.studio.project.models.iter().any(|m| !m.asset.pmx.rigid_bodies.is_empty());
        if !self.is_legacy() || mode == PhysicsMode::Never || !bodies {
            return seconds;
        }
        let (frame, mut left) = (self.studio.frame(), seconds);
        // Погрешность частоты не должна прибавить лишний шаг.
        while left > MMD_STEP * 1.001 {
            left -= MMD_STEP;
            place(self, frame - left * FPS);
            self.stage.update(&self.studio.project, mode, Staging::Advance(MMD_STEP));
            self.recall(mode);
        }
        if left < seconds {
            place(self, frame);
        }
        left
    }

    /// Пересчитать позы и вершины, если что-то изменилось или физика ещё не успокоилась.
    fn settle(&mut self, mut seconds: f32) {
        let mode = self.physics();
        if self.play.is_some() && !self.jump {
            // Программа простояла дольше — остальное время физика пропускает, чтобы не встать совсем.
            let late = (seconds - LATE).max(0.0);
            seconds = self.catch_up(mode, seconds - late, |app, frame| app.studio.play_to(frame, app.releases()));
        }
        let project = &self.studio.project;
        let now = Now {
            frame: self.studio.frame(),
            models: states(project),
            places: project.accessories.iter().map(|a| (a.id, a.now)).collect(),
            gravity: project.gravity_now,
            settings: project.settings.clone(),
            ghost: self.view.ghost,
            wireframe: self.view.wireframe,
            classic: self.is_legacy(),
        };
        let changed = self.jump || self.now.as_ref() != Some(&now);
        let time = Instant::now();
        let staging = self.staging(mode, seconds);
        let lively = mode != PhysicsMode::Never && project.models.iter().any(|m| !m.asset.pmx.rigid_bodies.is_empty());
        // MMD считает физику и на месте, сколько бы ни ждали, а в режиме «trace» не считает вовсе.
        let (endless, still) = (self.is_legacy() && lively && mode != PhysicsMode::Trace, self.is_legacy() && mode == PhysicsMode::Trace);
        if changed || endless && !self.settings.save_cpu {
            self.awake = time + Duration::from_secs(if lively && !still { 4 } else { 0 });
        } else if time >= self.awake || self.settings.save_cpu {
            return;
        }
        if changed {
            self.now = Some(now);
        }
        self.jump = false;
        self.stage.update(project, mode, staging);
        self.recall(mode);
        if mode == PhysicsMode::Trace && staging != Staging::Hold {
            self.stage.trace(&mut self.studio.project, self.studio.classic);
            // Найденное физикой — не правка: от неё поза не должна идти дальше сама.
            if still && let Some(now) = &mut self.now {
                now.models = states(&self.studio.project);
            }
        }
        self.redraw();
    }

    /// MMD помнит, где физика держит кости: оттуда они идут, когда ключ её выключает.
    fn recall(&mut self, mode: PhysicsMode) {
        if self.is_legacy() {
            self.stage.remember(&mut self.studio.project, mode);
        }
    }

    /// Прожить столько секунд физики на месте: для снимков.
    pub fn rest(&mut self, seconds: f32) {
        let mode = self.physics();
        for _ in 0..(seconds * 60.0) as u32 {
            self.stage.update(&self.studio.project, mode, Staging::Advance(1.0 / 60.0));
        }
        self.recall(mode);
        self.redraw();
    }

    /// Записать вершины нынешних поз в видеопамять.
    pub(crate) fn redraw(&mut self) {
        let shown = self.shown();
        self.cast.update(&self.gpu.device, &self.gpu.queue, &self.renderer, &self.studio.project, &self.stage, shown);
    }

    /// Как считается физика при записи: так же, как при проигрывании.
    fn recorded_physics(&self) -> PhysicsMode {
        if self.settings.physics_play { PhysicsMode::OnOff } else { self.studio.project.settings.physics }
    }

    /// Поставить сцену на кадр записи. Кости отпускаются от физики заранее, как на ходу.
    fn shoot(&mut self, frame: f32) {
        let release = matches!(self.recorded_physics(), PhysicsMode::Trace | PhysicsMode::OnOff);
        self.studio.play_to(frame, release);
        if self.studio.target != Target::Stage {
            // Запись всегда идёт из камеры сцены.
            self.studio.seek_stage(frame);
        }
    }

    /// Поставить сцену на кадр и посчитать её: для записи видео. `first` — первый кадр: движения до него нет.
    pub(crate) fn stand(&mut self, frame: f32, mut staging: Staging, first: bool) {
        self.shoot(frame);
        let mode = self.recorded_physics();
        if let Staging::Advance(seconds) = staging
            && !first
        {
            staging = Staging::Advance(self.catch_up(mode, seconds, Self::shoot));
        }
        self.stage.update(&self.studio.project, mode, staging);
        self.recall(mode);
        self.redraw();
        self.now = None;
    }

    /// Сменить качество: отрисовщик создаётся заново, модели загружаются в него ещё раз.
    pub(crate) fn set_quality(&mut self) {
        let quality =
            Quality { samples: samples(self.settings.antialias), mipmaps: self.settings.mipmap, fine_shadow: self.settings.fine_shadow };
        if quality != self.quality {
            self.quality = quality;
            self.renderer = Renderer::with(&self.gpu.device, &self.gpu.queue, quality);
            self.cast = Cast::default();
            self.view.drop_target();
            self.backs.refresh(&self.gpu, &self.renderer);
            self.now = None;
        }
    }

    /// Выполнить команду: пункт меню, кнопку или клавишу.
    /// Каким правилам следует правка: прежний вид правит как MMD.
    pub(crate) fn keep_rules(&mut self) {
        self.studio.classic = self.is_legacy();
        self.stage.classic = self.studio.classic;
        self.studio.smooth = self.studio.classic && self.settings.auto_curve;
        if let Some(player) = &self.player {
            player.set_volume(self.loudness());
        }
        self.face();
    }

    /// Перешли к модели — MMD нажимает «select», к сцене — отпускает все кнопки правки костей. В списке
    /// кривых после сцены стоит поворот, а «всё сразу» модели у сцены не остаётся выбранным. Список IK у модели
    /// заполняется заново и встаёт на первую строку.
    fn face(&mut self) {
        let now = self.studio.target;
        let was = std::mem::replace(&mut self.faced, now);
        if was == now || !self.is_legacy() {
            return;
        }
        self.view.tool = if now == Target::Stage { crate::view::Tool::Off } else { crate::view::Tool::Select };
        self.ik = 0;
        if was == Target::Stage {
            self.curves.row = 3;
        } else if now == Target::Stage && self.curves.row == 4 {
            self.curves.row = crate::curve::NO_ROW;
        }
    }

    /// Во сколько раз звук тише записанного.
    pub fn loudness(&self) -> f32 {
        if self.is_legacy() { crate::sound::loudness(self.settings.volume) } else { self.settings.volume }
    }

    /// Кнопка или пункт меню ничего не поправили, но MMD всё равно считает проект изменённым. Клавиша — нет.
    pub(crate) fn mark_changed(&mut self) {
        if !self.by_key {
            self.studio.touch();
        }
    }

    pub fn run(&mut self, command: Command, ctx: &egui::Context) {
        if self.enabled(command) {
            crate::run::run(self, command, ctx);
            ctx.request_repaint();
        }
    }

    /// Удержанная стрелка в MMD: через 0,4 с она шагает каждый кадр, а остальные клавиши не повторяются.
    fn hold_arrows(&mut self, ctx: &egui::Context) {
        use egui::Key;
        const WAIT: f32 = 0.4;
        const PACE: f32 = 60.0;
        let arrows = [
            (Key::ArrowRight, Command::NextFrame),
            (Key::ArrowLeft, Command::PreviousFrame),
            (Key::ArrowUp, Command::PreviousBone),
            (Key::ArrowDown, Command::NextBone),
        ];
        let (fresh, down, dt) = ctx.input_mut(|i| {
            i.events.retain(|e| !matches!(e, egui::Event::Key { pressed: true, repeat: true, .. }));
            let fresh = arrows.iter().any(|(key, _)| i.key_pressed(*key));
            let sideways = |key: Key| matches!(key, Key::ArrowLeft | Key::ArrowRight);
            let down = arrows.into_iter().find(|(key, _)| i.key_down(*key) && !(sideways(*key) && i.modifiers.command));
            (fresh, down, i.stable_dt)
        });
        let Some((_, command)) = down else { return };
        if fresh {
            self.holding = 0.0;
        }
        let steps = |held: f32| ((held - WAIT).max(0.0) * PACE) as u32;
        let before = steps(self.holding);
        self.holding += dt;
        for _ in before..steps(self.holding) {
            self.run(command, ctx);
        }
        self.next_frame(ctx);
    }

    /// Tab внутри чисел MMD ходит своим кругом, а в остальных полях не делает ничего.
    pub(crate) fn walk_fields(&mut self, ctx: &egui::Context) {
        use sabi_ui::classic::{self, Stop, Take};
        if !self.is_legacy() || self.dialogs.iter().any(|d| d.waits(true)) || self.desk.is_open() || self.export.is_some() {
            return;
        }
        if egui::Popup::is_any_open(ctx) {
            return;
        }
        let focused = ctx.memory(|m| m.focused());
        // Сам egui по Tab встал бы на первую попавшуюся кнопку.
        if ctx.input(|i| i.key_pressed(egui::Key::Tab)) {
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
        if focused.is_none() && ctx.input(|i| i.pointer.any_pressed()) {
            classic::leave(ctx);
        }
        let Some(now) = focused.or_else(|| classic::under(ctx)) else { return };
        let stop =
            |kind: &str, name: String, take: Take| Stop { rect: egui::Rect::NOTHING, id: classic::own(ctx, (kind, name.as_str())), take };
        let field = |name: String| stop("поле", name, Take::Text);
        let combo = |name: &str| stop("список", name.to_owned(), Take::Keys);
        let axes = |of: fn(&str) -> String| ["X", "Y", "Z"].map(|axis| field(of(axis)));
        let mut place: Vec<Stop> =
            axes(|a| format!("{} {a}", t!("место"))).into_iter().chain(axes(|a| format!("{} {a}", t!("угол")))).collect();
        if self.studio.target == mmd_scene::Target::Stage {
            place.push(field(t!("расстояние").to_owned()));
        }
        let mut thing: Vec<Stop> = axes(|a| t!("аксессуар {}", a)).into_iter().chain(axes(|a| t!("поворот аксессуара {}", a))).collect();
        thing.push(field(t!("размер аксессуара").to_owned()));
        thing.push(field(t!("прозрачность аксессуара").to_owned()));
        let follow = vec![combo(t!("за какой моделью")), combo(t!("за какой костью"))];
        let light: Vec<Stop> =
            ["R", "G", "B"].map(|c| field(t!("свет {}", c))).into_iter().chain(axes(|a| t!("направление света {}", a))).collect();
        let play = vec![field(t!("играть с кадра").to_owned()), field(t!("играть до кадра").to_owned())];
        // Из списков аксессуара Tab ведёт к его числам и обратно не возвращается.
        let (model, bone) = (combo(t!("на какой модели")), combo(t!("на какой кости")));
        let (first, ring) = (thing[0], [place, thing, follow, light, play].into_iter().find(|ring| ring.iter().any(|s| s.id == now)));
        // Из поля вышли — клавиши больше не его; список остаётся под ними и без фокуса.
        let ring = ring.filter(|ring| focused.is_some() || ring[0].take == Take::Keys);
        let known = ring.is_some() || now == model.id || now == bone.id;
        if focused.is_none() && !known {
            return;
        }
        let back = ctx.input_mut(|i| {
            if i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab) {
                Some(true)
            } else {
                i.consume_key(egui::Modifiers::NONE, egui::Key::Tab).then_some(false)
            }
        });
        let Some(back) = back else { return };
        let next = match ring {
            Some(ring) => {
                let at = ring.iter().position(|s| s.id == now).unwrap_or(0);
                Some(ring[(at + if back { ring.len() - 1 } else { 1 }) % ring.len()])
            }
            None if now == model.id => Some(bone),
            None => (now == bone.id).then_some(first),
        };
        if let Some(next) = next {
            classic::stand(ctx, next);
            ctx.request_repaint();
        }
    }

    pub(crate) fn keys(&mut self, ctx: &egui::Context) {
        // Пока открыто меню прежнего вида, клавиши — это буквы его пунктов.
        if std::mem::take(&mut self.menu_open) {
            return;
        }
        // Пока набирают текст или открыт вопрос, буквы — это буквы.
        if ctx.text_edit_focused() || self.export.is_some() || self.desk.is_open() || self.dialogs.iter().any(|d| d.waits(self.is_legacy()))
        {
            return;
        }
        let mut pressed: Vec<Command> = Vec::new();
        let legacy = self.is_legacy();
        // Буквы открытого меню окна эффектов выбирают его пункты.
        if legacy && self.dialogs.iter().any(|d| crate::dialogs::in_menu(ctx, d)) {
            return;
        }
        if legacy {
            self.hold_arrows(ctx);
        }
        let digit = |key: egui::Key| key.name().parse::<u8>().ok();
        ctx.input_mut(|input| {
            // Сначала сочетания с Ctrl, Shift и Alt: простая клавиша подошла бы и к ним.
            let mut keys = crate::command::keys(legacy);
            // Клавиша между левым Shift и Z на европейских клавиатурах — ещё один Tab.
            input.events.retain(|event| {
                let extra = matches!(event, egui::Event::Key { physical_key: Some(egui::Key::IntlBackslash), pressed: true, .. });
                if legacy && extra {
                    pressed.push(Command::NextTarget);
                }
                !(legacy && extra)
            });
            keys.sort_by_key(|(_, m, _)| *m == egui::Modifiers::NONE);
            for (command, modifiers, key) in keys {
                let plain =
                    modifiers != egui::Modifiers::NONE || !(input.modifiers.command || input.modifiers.alt || input.modifiers.shift);
                // Стороны MMD переключает только цифровой блок.
                let elsewhere =
                    legacy && crate::command::is_side(command) && digit(key).is_some_and(|d| sabi_ui::native::numpad(d) == Some(false));
                let loose = legacy && crate::command::is_loose(command);
                if plain && !elsewhere && input.consume_key(modifiers, key) || loose && take_held(input, command, key) {
                    pressed.push(command);
                }
            }
            // egui сам превращает Ctrl+C, Ctrl+V и Ctrl+X в отдельные события.
            let shift = input.modifiers.shift;
            input.events.retain(|event| {
                let command = match event {
                    // А из Shift+Delete он делает «вырезать».
                    egui::Event::Cut if legacy && shift => Command::DeleteKeys,
                    egui::Event::Copy => Command::CopyKeys,
                    egui::Event::Paste(_) => Command::PasteKeys,
                    egui::Event::Cut => Command::Redo,
                    _ => return true,
                };
                pressed.push(command);
                false
            });
        });
        self.by_key = true;
        for command in pressed {
            self.run(command, ctx);
        }
        self.by_key = false;
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.stop();
            if self.kinect.is_capturing() {
                crate::kinect::capture(self);
            }
            if self.view.full_screen {
                self.run(Command::FullScreen, ctx);
            }
        }
    }

    pub(crate) fn drops(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
        if self.is_legacy() {
            if !crate::mapping::catches(self, ctx) {
                self.dropped.extend(dropped);
            }
            return self.next_dropped(ctx);
        }
        for path in dropped {
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pmm")) {
                self.ask_then(crate::dialogs::After::Open(path), ctx);
            } else {
                self.open_file(&path, ctx);
            }
        }
    }

    /// Как MMD: брошенные файлы открываются по одному, каждый ждёт, пока прочитан прошлый и закрыт вопрос о нём.
    /// Чего программа не открывает, то она молча пропускает.
    fn next_dropped(&mut self, ctx: &egui::Context) {
        while !self.is_loading() && !self.dialogs.iter().any(|d| d.waits(true)) {
            let Some(path) = self.dropped.pop_front() else { return };
            let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let kind = match extension.as_str() {
                "pmm" => {
                    self.ask_then(crate::dialogs::After::Open(path), ctx);
                    continue;
                }
                "pmx" | "pmd" => "model",
                "x" | "vac" => "accessory",
                "vpd" if self.studio.target == Target::Stage => "",
                "vpd" | "vmd" | "wav" => extension.as_str(),
                "avi" | "mp4" | "mkv" | "webm" | "mov" | "wmv" | "png" | "jpg" | "jpeg" | "bmp" | "tga" => "back",
                "vsq" | "oni" | "fx" | "fxsub" | "emm" => "",
                _ => continue,
            };
            self.keep_dropped(kind, &path);
            self.open_file(&path, ctx);
        }
    }

    /// Запомнить, где стоит окно: развёрнутое и свёрнутое своих размеров не меняют.
    fn keep_place(&mut self, ctx: &egui::Context) {
        if !self.headless {
            self.settings.window = ctx.input(|i| crate::settings::Place::of(i.viewport(), self.settings.window));
        }
    }

    pub(crate) fn save_settings(&mut self) {
        if self.settings != self.written {
            self.written = self.settings.clone();
            if let Some(path) = &self.settings_path
                && let Err(e) = self.settings.save(path)
            {
                self.say(t!("не удалось сохранить настройки: {}", e));
            }
        }
    }

    /// Есть ли несохранённое: в проекте или в назначениях эффектов, которые пишутся вместе с ним.
    pub fn is_dirty(&self) -> bool {
        self.studio.is_dirty() || self.effects.changed && self.settings.effects_save
    }

    /// Заголовок окна; в виде MMD — с полным путём проекта в скобках.
    pub fn title(&self) -> String {
        if self.settings.look == Look::Legacy {
            let place = self.path.as_deref().map(|p| format!(" [{}]", p.display()));
            return format!("{APP_NAME}{}", place.unwrap_or_default());
        }
        let name = self.path.as_deref().map_or_else(|| t!("новый проект").to_owned(), files::name);
        format!("{}{name} — {APP_NAME}", if self.is_dirty() { "* " } else { "" })
    }
}

/// Забрать клавиатуру у кнопок и списков; поле, где набирают текст, её сохраняет.
pub(crate) fn leave_buttons(ctx: &egui::Context) {
    if !ctx.text_edit_focused() {
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id)
            }
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.view.ctx = Some(ctx.clone());
        // Вид окна могли сменить: у прежнего свои слова.
        crate::i18n::set_language(&self.settings.language, self.is_legacy());
        // Щелчок и Tab не должны оставлять клавиатуру у кнопки: Enter и пробел — клавиши программы.
        leave_buttons(&ctx);
        let pressed = std::mem::take(&mut self.pressed_outside) || ctx.input(|i| i.pointer.any_down());
        if !pressed {
            self.studio.end_edit();
        }
        self.keep_rules();
        sabi_ui::pane::begin(&ctx, self.is_legacy());
        self.poll(&ctx);
        for text in sabi_ui::crash::troubles() {
            let memory = if text.contains("Memory") { t!("Ей не хватило памяти.") } else { "" };
            let advice = t!(
                "Сохраните проект под новым именем и перезапустите программу. Чтобы ошибку исправили, пришлите разработчику архив: Справка → собрать архив для отладки."
            );
            self.fail(format!("{} {memory}\n{advice}\n\n{text}", t!("Видеокарта не справилась со сценой.")));
        }
        let shrunk = pmx_render::shrunk();
        if shrunk > 0 {
            let taken = self.gpu.device.generate_allocator_report().map_or(0, |r| r.total_reserved_bytes >> 20);
            sabi_ui::crash::note(format!("видеопамяти не хватило: уменьшено текстур {shrunk}, Vulkan взял {taken} МБ"));
            self.say(t!("Видеопамяти не хватает: уменьшено текстур — {}", shrunk));
        }
        self.drops(&ctx);
        self.walk_fields(&ctx);
        self.keys(&ctx);
        let seconds = self.tick();
        crate::kinect::step(self, &ctx);
        if self.export.is_none() {
            self.settle(seconds);
            self.film(false);
        }
        crate::export::step(self, &ctx);

        if self.view.full_screen {
            crate::view::full_screen(self, ui);
        } else {
            match self.settings.look {
                Look::Legacy => crate::legacy::show(self, ui),
                Look::Modern => crate::modern::show(self, ui),
            }
        }
        crate::view::separate(self, &ctx);
        crate::dialogs::show(self, &ctx);
        if let Some(source) = self.desk.wants() {
            let draft = crate::report::gather(self, &source);
            self.desk.give(draft);
        }
        let settings = &self.settings;
        self.desk.show(&ctx, &format!("{APP_NAME} {}", version()), || serde_json::to_value(settings).unwrap_or_default());

        let title = self.title();
        if ctx.input(|i| i.viewport().title.as_deref() != Some(&title)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.leaving && (self.is_dirty() || self.enhanced && self.is_legacy()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.ask_then(crate::dialogs::After::Exit, &ctx);
        }
        if self.is_legacy() {
            self.settings.screen = self.studio.project.settings.size;
            (self.settings.separate, self.settings.on_top) = (self.view.separate, self.view.on_top);
        }
        // Пока тянут границу или ползунок, настройки меняются каждый кадр: в файл уходит итог.
        if !pressed || ctx.input(|i| i.viewport().close_requested()) {
            // Место окна — только перед закрытием: пока его тащат, писать в файл незачем.
            if ctx.input(|i| i.viewport().close_requested()) {
                self.keep_place(&ctx);
                crate::view::keep_apart(self);
            }
            self.save_settings();
        }

        // Счётчик кадров MMD идёт, и когда ничего не движется: кадры он рисует всегда.
        let counted = self.is_legacy() && self.studio.project.settings.information && !self.settings.save_cpu && !self.headless;
        // Остальное время окно перерисовывается само, только пока что-то движется.
        if counted || self.play.is_some() || self.awake > Instant::now() && !self.settings.save_cpu {
            self.next_frame(&ctx);
        }
    }
}

/// Как MME говорит о файле назначений, который не взял.
fn flawed(path: &Path, flaw: &pmx_effect::Flaw) -> String {
    use pmx_effect::Flaw;
    let file = path.display();
    let (section, reason) = match flaw {
        Flaw::Line(number, line) => return t!("Ошибка: не удалось прочитать файл: {} (строка {}):\n  {}", file, number, line),
        Flaw::NoSection(name) => (None, t!("нет раздела «{}»", name)),
        Flaw::NoKey(section, name) => (Some(section), t!("нет ключа «{}»", name)),
        Flaw::NoObject(section, name) => (Some(section), t!("неизвестный объект «{}»", name)),
    };
    let place = section.map(|s| format!("([{s}])")).unwrap_or_default();
    t!("Ошибка: не удалось прочитать файл: {}:\n  {}", format!("{file}{place}"), reason)
}

/// Как MME говорит об эффекте, который не загрузился.
#[cfg(windows)]
fn unloaded(path: &Path, error: &str) -> String {
    format!("{}\n{}\n\n{error}", t!("Не удалось загрузить файл эффекта:"), path.display())
}

/// Сколько точек на пиксель: сглаживание у MMD либо есть, либо нет.
fn samples(smooth: bool) -> u32 {
    if smooth { pmx_render::SAMPLES } else { 1 }
}
