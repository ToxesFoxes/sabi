//! Настройки программы: тема, язык, масштаб, недавние файлы, включённые
//! части. Хранятся в файле JSON в папке настроек пользователя.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Dark,
    Light,
    /// Как в системе.
    System,
}

/// Расположение окна.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layout {
    #[default]
    New,
    /// Как в старом PMX Editor: вкладки сверху, те же меню, кнопки и клавиши.
    Legacy,
}

/// Набор клавиш, пока человек не назначил свои.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeySet {
    /// Прежние клавиши в прежнем виде, новые — в новом.
    #[default]
    ByLayout,
    New,
    PmxEditor,
    Blender,
}

/// Какие имена показывать в списках. На саму модель не влияет.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NameView {
    /// Имя из модели и рядом английское или словарное.
    #[default]
    Both,
    Original,
    English,
}

/// Как мышь управляет 3D-видом.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mouse {
    /// Средняя кнопка вращает, правая сдвигает — вместо обычного наоборот.
    pub swap: bool,
    /// Левая кнопка выбирает рамкой и кости с телами, а не вращает камеру.
    pub left_selects: bool,
    pub invert_zoom: bool,
    pub rotate_speed: f32,
    pub pan_speed: f32,
    pub zoom_speed: f32,
    /// С какого расстояния, в точках экрана, щелчок берёт объект.
    pub reach: f32,
}

impl Default for Mouse {
    fn default() -> Self {
        Self { swap: false, left_selects: false, invert_zoom: false, rotate_speed: 1.0, pan_speed: 1.0, zoom_speed: 1.0, reach: 9.0 }
    }
}

/// Параметры отображения 3D-вида.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Display {
    /// Цвет фона; `None` — по теме.
    pub background: Option<[f32; 3]>,
    pub light: [f32; 3],
    pub light_color: [f32; 3],
    /// Угол обзора по вертикали, градусы.
    pub fov: f32,
    pub points: bool,
    pub dot_size: f32,
    pub dot_color: [f32; 3],
    /// Выбранные вершины отмечены.
    pub marks: bool,
    pub mark_size: f32,
    pub mark_color: [f32; 3],
    /// Размер значка кости, точек экрана.
    pub bone_size: f32,
    /// Показывать кости, скрытые в MMD.
    pub hidden_bones: bool,
    pub wire: bool,
    pub wire_only: bool,
    pub wire_color: [f32; 3],
    pub normals: bool,
    pub normal_length: f32,
    pub edge_scale: f32,
    pub ground_shadow: bool,
    pub self_shadow: bool,
    pub old: OldShow,
}

/// Как рисуется поверхность в 3D-окне прежнего вида.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OldMode {
    #[default]
    Solid,
    Flat,
    /// Рёбра цветом материала.
    Wire,
    SolidWire,
    /// Рёбра одним цветом.
    EdgeWire,
    Weight,
    WeightType,
    Uv,
    /// Дополнительный набор UV.
    Uva,
}

impl OldMode {
    /// Видны ли рёбра граней.
    pub fn has_wire(self) -> bool {
        !matches!(self, OldMode::Solid | OldMode::Flat | OldMode::Uva)
    }

    /// Видна ли отладочная карта теней.
    pub fn has_shadow_map(self) -> bool {
        matches!(self, OldMode::Solid | OldMode::Flat | OldMode::Wire | OldMode::EdgeWire | OldMode::SolidWire)
    }
}

/// То, что показывало только 3D-окно PMX Editor.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OldShow {
    pub mode: OldMode,
    pub uva: usize,
    /// Четвёртое число набора UV считать единицей.
    pub fixed_w: bool,
    /// Тела сплошными фигурами; каркасы тел включаются отдельно.
    pub solids: bool,
    pub faces: bool,
    pub chosen_normals: bool,
    /// Вершины окрашены весом выбранных костей.
    pub weight_colors: bool,
    /// Видны только вершины, на которые действуют выбранные кости.
    pub weighted_only: bool,
    /// Лицевые вершины определяются по граням, а не по нормалям.
    pub front_by_face: bool,
    pub shaded: bool,
    /// 0 — без toon.
    pub toon: u8,
    pub sphere: bool,
    /// Сетка и оси просвечивают сквозь модель.
    pub grid_behind: bool,
    pub grid_step: f32,
    pub smooth: bool,
    /// Сколько точек на пиксель, когда сглаживание включено.
    pub samples: u32,
    pub ambient: [f32; 3],
    pub normal_color: [f32; 3],
    pub chosen_normal_color: [f32; 3],
    pub face_color: [f32; 3],
    pub face_alpha: f32,
    /// Каркасы тел: за костью, физика, физика с костью, выбранные.
    pub body_colors: [[f32; 3]; 4],
    pub body_axes: f32,
    pub joint_color: [f32; 3],
    pub joint_size: f32,
    /// Вершины без веса.
    pub none_color: [f32; 3],
    /// Вершины с весом: цвет нулевого веса и полного.
    pub weight_ends: [[f32; 3]; 2],
    /// Границы глубины; без `auto_depth` действуют как есть.
    pub depth: [f32; 2],
    pub auto_depth: bool,
    pub shadow: OldShadow,
}

/// «Параметры тени».
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OldShadow {
    /// Сторона карты теней.
    pub size: u32,
    pub margin: f32,
    pub blur: bool,
    pub spread: f32,
    pub own: f32,
    pub floor: f32,
    /// Область задана вручную: середина и размер; иначе — вся модель.
    pub manual: bool,
    pub middle: [f32; 3],
    pub range: f32,
}

impl Default for OldShadow {
    fn default() -> Self {
        Self {
            size: 2048,
            margin: 0.003,
            blur: true,
            spread: 45.0,
            own: 0.3,
            floor: 0.7,
            manual: false,
            middle: [0.0, 5.0, 5.0],
            range: 20.0,
        }
    }
}

const fn bytes(r: u8, g: u8, b: u8) -> [f32; 3] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

impl Default for OldShow {
    fn default() -> Self {
        Self {
            mode: OldMode::Solid,
            uva: 0,
            fixed_w: true,
            solids: false,
            faces: false,
            chosen_normals: false,
            weight_colors: false,
            weighted_only: false,
            front_by_face: true,
            shaded: true,
            toon: 1,
            sphere: true,
            grid_behind: false,
            grid_step: 5.0,
            smooth: true,
            samples: pmx_render::SAMPLES,
            ambient: [1.0; 3],
            normal_color: bytes(211, 211, 211),
            chosen_normal_color: bytes(255, 255, 128),
            face_color: bytes(255, 50, 50),
            face_alpha: 235.0 / 255.0,
            body_colors: [bytes(173, 255, 47), bytes(255, 140, 0), bytes(255, 255, 0), bytes(255, 0, 0)],
            body_axes: 2.0,
            joint_color: bytes(178, 0, 255),
            joint_size: 0.3,
            none_color: [0.0; 3],
            weight_ends: [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
            depth: [1.0, 100_000.0],
            auto_depth: true,
            shadow: OldShadow::default(),
        }
    }
}

impl Display {
    /// С чем открывалось 3D-окно PMX Editor.
    pub fn classic() -> Self {
        Self {
            background: Some([1.0; 3]),
            light_color: bytes(127, 127, 127),
            fov: 25.0,
            points: false,
            dot_size: 3.0,
            dot_color: bytes(173, 255, 47),
            mark_size: 3.0,
            mark_color: bytes(255, 150, 0),
            bone_size: 10.0,
            wire_color: bytes(25, 25, 38),
            ground_shadow: true,
            ..Self::default()
        }
    }
}

impl Default for Display {
    fn default() -> Self {
        Self {
            background: None,
            light: [-0.5, -1.0, 0.5],
            light_color: [154.0 / 255.0; 3],
            fov: 30.0,
            points: true,
            dot_size: 2.5,
            dot_color: [0.8, 0.85, 0.95],
            marks: true,
            mark_size: 7.0,
            mark_color: [1.0, 0.6, 0.1],
            bone_size: 12.0,
            hidden_bones: false,
            wire: false,
            wire_only: false,
            wire_color: [0.05, 0.05, 0.05],
            normals: false,
            normal_length: 0.2,
            edge_scale: 1.0,
            ground_shadow: false,
            self_shadow: false,
            old: OldShow::default(),
        }
    }
}

/// Части программы, которые можно выключить: их команды и вкладки исчезают.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Module {
    /// Открытие, сохранение, правка, вид: выключить нельзя.
    Core,
    Mesh,
    Skeleton,
    Morphs,
    Physics,
    Poses,
    Uv,
    Exchange,
    Batch,
    Plugins,
}

impl Module {
    /// Выключаемые части: название и пояснение.
    pub const ALL: [(Module, &'static str, &'static str); 9] = [
        (Module::Mesh, "Сетка", "Вершины и грани: нож, выдавливание, примитивы, выравнивание, веса"),
        (Module::Skeleton, "Скелет", "Дублирование костей, оси, цепочки, зеркальные пары"),
        (Module::Morphs, "Морфы", "Объединение, зеркало, группы, морф из позы или другой модели"),
        (Module::Physics, "Физика", "Тела, соединения, мягкие тела, тела по костям"),
        (Module::Poses, "Позы и движения", "Режим позы, VPD, воспроизведение VMD"),
        (Module::Uv, "Развёртка", "Окно текстурных координат"),
        (Module::Exchange, "Обмен", "CSV, OBJ, X, PMD, слияние моделей"),
        (Module::Batch, "Пакетные правки", "Имена, авточистка, правки всей модели разом"),
        (Module::Plugins, "Плагины", "Сценарии Rhai и внешние программы"),
    ];
}

/// Сколько недавних файлов помнить.
const RECENT: usize = 12;

/// Переключатели из меню PMX Editor; изначально — как там.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Habits {
    /// При записи ставить наименьшую подходящую версию и убирать пустые дополнительные UV.
    pub fits_version: bool,
    /// Выбранная вместо этого версия: 2.1, а не 2.0.
    pub newer_version: bool,
    pub fits_uv: bool,
    /// Архив: очищать при открытии модели, класть в него открытую, возвращать вместе с файлом.
    pub archive_fresh: bool,
    pub archive_auto: bool,
    pub archive_path: bool,
    /// Двойной щелчок по имени объекта не ведёт к нему.
    pub no_jumps: bool,
    /// Отмечать в списке красным кости, стоящие раньше своего родителя.
    pub mark_order: bool,
    /// Вершина, собранная из нескольких, получает их среднюю нормаль.
    pub average_normals: bool,
    pub shown_bones_only: bool,
    pub chosen_bones_only: bool,
    pub weights_by_face: bool,
    /// Анкеры читаются и пишутся вместе с моделью: файл .psk рядом с ней.
    pub keep_anchors: bool,
    /// Правки формы сразу видны в 3D-окне.
    pub sync_view: bool,
    /// Дочерние окна едут за главным и не уходят за край экрана.
    pub follow: bool,
    pub inside: bool,
    /// То же у 3D-окна; указатель прыгает к окну, открытому с правой кнопкой.
    pub view_follow: bool,
    pub view_inside: bool,
    pub view_cursor: bool,
    /// Четыре вида: границу между ними нельзя сдвинуть; боковые камеры двигаются вместе.
    pub fixed_split: bool,
    pub linked_sides: bool,
    /// Цвета материалов при вводе держатся в пределах от 0 до 1.
    pub limit_colors: bool,
    /// «Нормализовать» доводит до единицы и сумму весов.
    pub sum_weights: bool,
    /// Списки, которые повторяют выбор нескольких объектов в 3D-окне:
    /// вершины, полигоны, кости, каркасы, привязки.
    pub lists_follow: [bool; 5],
}

impl Default for Habits {
    fn default() -> Self {
        Self {
            fits_version: true,
            newer_version: false,
            fits_uv: true,
            archive_fresh: true,
            archive_auto: true,
            archive_path: true,
            no_jumps: false,
            mark_order: true,
            average_normals: true,
            shown_bones_only: true,
            chosen_bones_only: true,
            weights_by_face: false,
            keep_anchors: true,
            sync_view: true,
            follow: true,
            inside: true,
            view_follow: true,
            view_inside: true,
            view_cursor: true,
            fixed_split: false,
            linked_sides: true,
            limit_colors: true,
            sum_weights: true,
            lists_follow: [false, false, true, true, true],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    /// Код языка: `ru`, `en`, `ja` или имя файла из папки `lang`.
    pub language: String,
    /// Масштаб интерфейса, 1 — обычный.
    pub scale: f32,
    pub recent: Vec<PathBuf>,
    /// Выключенные части.
    pub off: Vec<Module>,
    /// Через сколько минут работы сохранять запасную копию; 0 — не сохранять.
    pub autosave_minutes: u32,
    /// Через сколько минут правок ставить точку возврата; 0 — только при сохранении.
    pub points_minutes: u32,
    /// Спрашивать при запуске, не вышла ли новая версия.
    pub check_updates: bool,
    /// Версия, которую просили не предлагать.
    pub skipped_version: String,
    /// Сколько места на диске могут занять точки возврата всех моделей; 0 — не писать их.
    pub points_megabytes: u32,
    /// Перечитывать текстуры, когда их файлы меняются.
    pub watch_textures: bool,
    pub show_grid: bool,
    pub show_edges: bool,
    pub floor: bool,
    /// Папка с плагинами, кроме той, что лежит рядом с программой.
    pub plugin_folder: Option<PathBuf>,
    /// Эффекты, с которыми открывается каждая модель.
    pub default_effects: Vec<PathBuf>,
    /// «Параметры эффекта» прежнего вида, сохранённые как стандартные.
    pub old_effect: Option<crate::app::FxInfo>,
    /// Папка старого PMX Editor: через его библиотеки работают плагины `.dll`.
    pub old_editor: Option<PathBuf>,
    /// Человек согласился загружать плагины, которые Windows пометила как скачанные.
    pub trust_downloaded: bool,
    /// Папка MMD (или просто папка) со стандартными toon-текстурами.
    pub toon_folder: Option<PathBuf>,
    pub layout: Layout,
    /// Главный цвет: выбранное, активное, ссылки.
    pub accent: [u8; 3],
    pub key_set: KeySet,
    pub names: NameView,
    /// Кости в новом виде стоят деревом, а не по номерам.
    pub bone_tree: bool,
    /// Морфы в новом виде собраны по панелям MMD.
    pub morph_groups: bool,
    /// Где стоят панели нового вида.
    #[serde(deserialize_with = "crate::layouts::Layouts::read")]
    pub layouts: crate::layouts::Layouts,
    /// В прежнем виде 3D-вид стоит в главном окне. Нужно только проверкам: у PMX Editor окон всегда два.
    #[serde(skip)]
    pub one_window: bool,
    /// Окно первого запуска уже показано.
    pub welcomed: bool,
    /// Свои сочетания клавиш: название команды и клавиши; пустая строка — без клавиш.
    pub keys: BTreeMap<String, String>,
    /// Свои кнопки панели: названия команд, пустая строка — черта. `None` — обычные.
    pub toolbar: Option<Vec<String>>,
    pub show_toolbar: bool,
    pub show_lists: bool,
    /// Полоса инструментов над 3D-видом.
    pub show_view_tools: bool,
    /// Списки справа от 3D-вида, а не слева.
    pub lists_right: bool,
    pub mouse: Mouse,
    pub habits: Habits,
    /// Записанные отметки меню и слежение за текстурами, пока прежний вид работает со своими: PMX Editor
    /// начинает каждый запуск с обычных, а новый вид свои помнит.
    #[serde(skip)]
    pub kept: Option<(Habits, bool)>,
    pub display: Display,
    /// То же для прежнего вида — только до закрытия программы: пишется лишь то, что сохранили в `old_show`.
    /// Прежние сборки писали его сами, и `load` ещё читает их файлы.
    #[serde(skip_serializing)]
    pub old_display: Display,
    /// Показ главного 3D-окна прежнего вида, сохранённый как стандартный.
    pub old_show: Option<OldStart>,
    /// То же у «Дополнительного окна».
    pub second_show: Option<OldStart>,
    /// Ускорение свободного падения в единицах MMD.
    pub gravity: [f32; 3],
    /// Наборы «Помощника выделения» прежнего вида — общие для всех моделей.
    pub guide_sets: Vec<GuideSet>,
    /// Не сохранять их между запусками.
    pub guide_forget: bool,
}

/// С каким показом открывается 3D-окно прежнего вида: `Display` и переключатели, которые живут отдельно от него.
/// «Параметры тени» сюда не входят, как и у PMX Editor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OldStart {
    pub display: Display,
    pub bones: bool,
    pub bodies: bool,
    pub joints: bool,
    pub grid: bool,
    pub edges: bool,
    pub facing_only: bool,
    pub flat: bool,
}

/// Набор «Помощника выделения»: вершины и грани по номерам, остальное по именам.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GuideSet {
    pub name: String,
    pub vertices: Vec<usize>,
    pub faces: Vec<usize>,
    pub bones: Vec<String>,
    pub bodies: Vec<String>,
    pub joints: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            language: "ru".to_owned(),
            scale: 1.0,
            recent: Vec::new(),
            off: Vec::new(),
            autosave_minutes: 5,
            points_minutes: 5,
            check_updates: true,
            skipped_version: String::new(),
            points_megabytes: 1024,
            watch_textures: true,
            show_grid: true,
            show_edges: true,
            floor: true,
            plugin_folder: None,
            default_effects: Vec::new(),
            old_effect: None,
            old_editor: None,
            trust_downloaded: false,
            toon_folder: None,
            layout: Layout::New,
            accent: crate::theme::ACCENTS[0],
            key_set: KeySet::ByLayout,
            names: NameView::Both,
            bone_tree: true,
            morph_groups: true,
            layouts: Default::default(),
            one_window: false,
            welcomed: false,
            keys: BTreeMap::new(),
            toolbar: None,
            show_toolbar: true,
            show_lists: true,
            show_view_tools: true,
            lists_right: false,
            mouse: Mouse::default(),
            habits: Habits::default(),
            kept: None,
            display: Display::default(),
            old_display: Display::classic(),
            old_show: None,
            second_show: None,
            gravity: [0.0, -98.0, 0.0],
            guide_sets: Vec::new(),
            guide_forget: false,
        }
    }
}

/// Папка настроек. Пробные сборки звались PMX Rusted: их папка с настройками
/// и точками возврата переезжает целиком, а если занята — служит дальше.
fn home(base: &Path) -> PathBuf {
    let (new, old) = (base.join("Sabi"), base.join("PMX Rusted"));
    if new.exists() || !old.exists() || std::fs::rename(&old, &new).is_ok() { new } else { old }
}

impl Settings {
    /// Место файла настроек по умолчанию.
    pub fn default_path() -> Option<PathBuf> {
        let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME")).map(PathBuf::from);
        let base = base.or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
        Some(home(&base?).join("settings.json"))
    }

    /// Прочитать настройки. Испорченный или отсутствующий файл даёт обычные.
    pub fn load(path: &Path) -> Self {
        let mut found: Self = std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        if found.old_show.is_none() && found.old_display != Display::classic() {
            found.old_show = Some(OldStart {
                display: found.old_display,
                bones: true,
                bodies: false,
                joints: false,
                grid: found.show_grid,
                edges: found.show_edges,
                facing_only: false,
                flat: false,
            });
        }
        let second = [&mut found.old_show, &mut found.second_show].into_iter().flatten().map(|s| (&mut s.display, 25.0));
        for (show, usual) in [(&mut found.display, 30.0), (&mut found.old_display, 25.0)].into_iter().chain(second) {
            show.fov = if show.fov.is_finite() { show.fov.clamp(1.0, 180.0) } else { usual };
        }
        found.scale = if found.scale.is_finite() { found.scale.clamp(0.6, 2.5) } else { 1.0 };
        found
    }

    /// Что и как показывает 3D-вид: у прежнего и нового вида настройки свои.
    pub fn show(&self) -> &Display {
        if self.layout == Layout::Legacy { &self.old_display } else { &self.display }
    }

    pub fn show_mut(&mut self) -> &mut Display {
        if self.layout == Layout::Legacy { &mut self.old_display } else { &mut self.display }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut written = self.clone();
        if self.guide_forget {
            written.guide_sets.clear();
        }
        written.return_kept();
        std::fs::write(path, serde_json::to_vec_pretty(&written).map_err(std::io::Error::other)?)
    }

    /// Программа запущена в прежнем виде: отметки его меню — обычные, а окно знакомства ему не нужно.
    pub fn start_old(&mut self) {
        let habits = std::mem::take(&mut self.habits);
        self.kept = Some((habits, std::mem::replace(&mut self.watch_textures, false)));
        self.welcomed = true;
    }

    /// Вернуть отметки, с которыми прежний вид начинал.
    pub fn return_kept(&mut self) {
        if let Some(kept) = self.kept.take() {
            (self.habits, self.watch_textures) = kept;
        }
    }

    /// Спрашивать ли о новой версии самой: PMX Editor при запуске этого не делал.
    pub fn asks_for_updates(&self) -> bool {
        self.check_updates && self.layout != Layout::Legacy
    }

    /// Показаны ли морфы группами: в виде старого редактора списки идут только по номерам.
    pub fn groups_morphs(&self) -> bool {
        self.morph_groups && self.layout != Layout::Legacy
    }

    pub fn has(&self, module: Module) -> bool {
        !self.off.contains(&module)
    }

    /// Записать файл в недавние: он встаёт первым.
    pub fn remember(&mut self, path: &Path) {
        self.recent.retain(|have| have != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(RECENT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_of_the_old_name_moves_once() {
        let base = std::env::temp_dir().join(format!("sabi-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(home(&base), base.join("Sabi"), "первый запуск");
        std::fs::create_dir_all(base.join("PMX Rusted/history")).unwrap();
        std::fs::write(base.join("PMX Rusted/history/точка"), "1").unwrap();
        assert_eq!(home(&base), base.join("Sabi"));
        assert!(base.join("Sabi/history/точка").exists() && !base.join("PMX Rusted").exists());
        // Прежняя версия снова завела свою папку: новую она не затирает.
        std::fs::create_dir_all(base.join("PMX Rusted")).unwrap();
        assert_eq!(home(&base), base.join("Sabi"));
        assert!(base.join("Sabi/history/точка").exists() && base.join("PMX Rusted").exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn the_old_look_does_not_look_for_updates_itself() {
        let asks = |layout| Settings { layout, check_updates: true, ..Settings::default() }.asks_for_updates();
        assert!(!asks(Layout::Legacy) && asks(Settings::default().layout));
    }

    #[test]
    fn settings_survive_the_disk_and_broken_files() {
        let path = std::env::temp_dir().join(format!("pmx-settings-{}", std::process::id())).join("settings.json");
        assert_eq!(Settings::load(&path), Settings::default(), "файла ещё нет");
        let mut settings = Settings {
            theme: Theme::Light,
            scale: 1.25,
            off: vec![Module::Plugins],
            layout: Layout::Legacy,
            keys: [("Нож".to_owned(), "Ctrl+K".to_owned())].into(),
            toolbar: Some(vec!["Нож".to_owned(), String::new()]),
            second_show: Some(OldStart {
                display: Display { fov: 40.0, ..Display::classic() },
                bones: true,
                bodies: false,
                joints: true,
                grid: false,
                edges: true,
                facing_only: false,
                flat: true,
            }),
            ..Settings::default()
        };
        for n in 0..20 {
            settings.remember(Path::new(&format!("{n}.pmx")));
        }
        settings.remember(Path::new("15.pmx"));
        assert_eq!((settings.recent.len(), settings.recent[0].as_path()), (RECENT, Path::new("15.pmx")));
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        // Поля, появившиеся позже, берутся обычными; мусор не роняет программу.
        std::fs::write(&path, r#"{"language":"en","scale":99}"#).unwrap();
        let old = Settings::load(&path);
        assert_eq!((old.language.as_str(), old.scale, old.autosave_minutes), ("en", 2.5, 5));
        std::fs::write(&path, "не json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        // Показ прежнего вида прежние сборки писали при каждой перемене: он становится стандартным.
        std::fs::write(&path, r#"{"show_edges":false,"old_display":{"fov":40}}"#).unwrap();
        let old = Settings::load(&path).old_show.unwrap();
        assert_eq!((old.display.fov, old.edges, old.grid, old.bones), (40.0, false, true, true));
        // А сам по себе он больше не пишется.
        settings.old_display.fov = 50.0;
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).old_show, None);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
