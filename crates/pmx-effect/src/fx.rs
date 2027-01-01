//! Разбор эффекта: чего он хочет от программы. Смысл параметров задан
//! семантиками и аннотациями MME, порядок отрисовки — техниками и их
//! сценариями (`Script`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use glam::Mat4;
use windows::Win32::Graphics::Direct3D9::*;

use crate::d3dx::{Handle, Kind, Parameter, RawEffect, code};
use crate::engine::Paint;

/// Когда выполняется эффект.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// Рисует сами материалы.
    Object,
    /// Рисует до модели: фон.
    Before,
    /// Обрабатывает готовый кадр.
    After,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    Diffuse,
    Ambient,
    Emissive,
    Specular,
    Power,
    Toon,
    Edge,
    EdgeSize,
    GroundShadow,
    AddTexture,
    MulTexture,
    AddSphere,
    MulSphere,
    /// `EgColor` MMD: рассеянный цвет в окружающем свете вместе с окружающим, не ярче единицы.
    Shade,
    /// `SpcColor` MMD: блеск на свету, а в четвёртом числе — его степень.
    Gloss,
    /// `DifColor` MMD: прямой свет аксессуара.
    Straight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Material,
    Sphere,
    Toon,
    Shadow,
}

/// Что программа кладёт в параметр.
#[derive(Clone, Debug, PartialEq)]
pub enum Role {
    /// Мир, вид, проекция — какие из них перемножить.
    Matrix {
        world: bool,
        view: bool,
        projection: bool,
        light: bool,
        inverse: bool,
        transpose: bool,
    },
    Position {
        light: bool,
    },
    Direction {
        light: bool,
    },
    Color {
        what: Color,
        light: bool,
    },
    Texture(Slot),
    Viewport,
    Time {
        elapsed: bool,
        /// Время движения, а не часов.
        motion: bool,
    },
    Pointer,
    /// 0 — левая, 1 — средняя, 2 — правая.
    Button(usize),
    Control {
        object: String,
        item: String,
    },
    /// Параметр, известный по имени: `use_texture`, `parthf` и другие.
    Fixed(String),
    /// Содержимое текстуры с таким именем.
    TextureValue(String),
}

/// Размер цели: точный или доля кадра.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    Fixed(u32, u32),
    Ratio(f32, f32),
}

impl Size {
    pub fn of(self, frame: (u32, u32)) -> (u32, u32) {
        match self {
            Self::Fixed(w, h) => (w.clamp(1, 8192), h.clamp(1, 8192)),
            Self::Ratio(x, y) => {
                let part = |size: u32, ratio: f32| ((size as f32 * ratio) as u32).clamp(1, 8192);
                (part(frame.0, x), part(frame.1, y))
            }
        }
    }
}

/// Правило отрисовки в стороннюю цель: чей объект и чем его рисовать.
pub struct OffscreenRule {
    pub pattern: String,
    pub how: Offscreen,
}

pub enum Offscreen {
    Basic,
    Hidden,
    With(Rc<Effect>),
    /// `main_default`: тем, что объект принёс в основной кадр сам.
    Main,
}

/// Что правила стороннего кадра велят делать с объектом.
pub enum Ruled {
    Hidden,
    With(Paint),
    Main,
}

/// Дополнительный кадр, который рисуется до основного.
pub struct OffscreenPlan {
    /// Что рассказывает о картинке автор эффекта.
    pub about: String,
    pub clear: [f32; 4],
    pub depth: f32,
    pub rules: Vec<OffscreenRule>,
}

impl OffscreenPlan {
    /// Чем рисовать объект с таким именем файла; `own` — кадр просит эффект самого объекта.
    pub fn pick(&self, name: &str, own: bool) -> Ruled {
        let rule = self.rules.iter().find(|r| (own && r.pattern.eq_ignore_ascii_case("self")) || matches(&r.pattern, name));
        match rule.map(|r| &r.how) {
            Some(Offscreen::Hidden) => Ruled::Hidden,
            Some(Offscreen::Main) => Ruled::Main,
            Some(Offscreen::With(effect)) => Ruled::With(Paint::One(effect.clone())),
            Some(Offscreen::Basic) | None => Ruled::With(Paint::Plain),
        }
    }

    /// Есть ли среди правил `main_default`.
    pub fn asks_main(&self) -> bool {
        self.rules.iter().any(|r| matches!(r.how, Offscreen::Main))
    }

    /// Правила так, как их пишут в эффекте: «self=hide; *=…».
    pub fn text(&self, name: impl Fn(&Path) -> String) -> String {
        let how = |how: &Offscreen| match how {
            Offscreen::Hidden => "hide".to_owned(),
            Offscreen::Basic => "none".to_owned(),
            Offscreen::Main => "main_default".to_owned(),
            Offscreen::With(effect) => name(&effect.path),
        };
        self.rules.iter().map(|r| format!("{}={}; ", r.pattern, how(&r.how))).collect::<String>().trim_end().to_owned()
    }
}

/// Картинка, в которую эффект рисует.
pub struct TargetPlan {
    pub parameter: Parameter,
    pub depth: bool,
    /// Картинка из шести граней: сценарий рисует в каждую отдельно.
    pub cube: bool,
    pub size: Size,
    pub levels: u32,
    pub format: D3DFORMAT,
    /// Сглаживать края (`AntiAlias`). Без указания сглаживаются цели, в которые рисуется сама сцена.
    pub smooth: Option<bool>,
    pub offscreen: Option<OffscreenPlan>,
    /// `shared texture Map : OFFSCREENRENDERTARGET;` — без единой пометки: это не своя цель, а картинка другого эффекта.
    pub link: bool,
}

impl TargetPlan {
    pub fn size_of(&self, frame: (u32, u32)) -> (u32, u32) {
        let size = self.size.of(frame);
        // Грани кубической картинки квадратные.
        if self.cube { (size.0, size.0) } else { size }
    }
}

/// Цели, в которые сценарии просят нарисовать сцену.
pub fn exposed(scripts: &[&[Step]]) -> HashSet<String> {
    let mut found = HashSet::new();
    for script in scripts {
        let mut now: [Option<&String>; 4] = [None; 4];
        for step in *script {
            match step {
                Step::Target(slot, spot) => now[*slot] = spot.as_ref().map(|s| &s.name),
                Step::External => found.extend(now.iter().flatten().map(|n| (*n).clone())),
                _ => {}
            }
        }
    }
    found
}

/// Созданная цель. У глубины картинки нет, только поверхность.
#[derive(Clone)]
pub struct Target {
    pub texture: Option<IDirect3DBaseTexture9>,
    pub surface: IDirect3DSurface9,
    /// Грани кубической картинки; `surface` у неё — первая из них.
    pub faces: Vec<IDirect3DSurface9>,
    /// Сглаженная пара: рисуют в неё, потом она сводится в `surface`.
    pub smooth: Option<IDirect3DSurface9>,
    /// Сглаженная пара глубины: вид точек и сама поверхность, если она уже понадобилась.
    pub deep: Option<(D3DFORMAT, std::rc::Rc<std::cell::OnceCell<Option<IDirect3DSurface9>>>)>,
    /// Уменьшенные копии картинки считаются заново после рисования.
    pub mips: bool,
    pub size: (u32, u32),
}

impl Target {
    /// Эта же цель или одна её грань.
    pub fn at(&self, face: Option<usize>) -> Option<Self> {
        let Some(face) = face else { return Some(self.clone()) };
        Some(Self { surface: self.faces.get(face)?.clone(), ..self.clone() })
    }
}

/// Картинка с кадрами (`ANIMATEDTEXTURE`).
pub struct Animated {
    pub parameter: Parameter,
    pub offset: f32,
    pub speed: f32,
    pub seek: Option<Parameter>,
    /// Кадры и время конца каждого, секунды.
    pub frames: Vec<(IDirect3DTexture9, f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Object,
    ObjectShadowed,
    Edge,
    GroundShadow,
    Depth,
    Other,
}

/// Куда сценарий велит рисовать: цель и, если она кубическая, номер грани.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub name: String,
    pub face: Option<usize>,
}

impl Spot {
    /// `Имя` или `Имя[2]`.
    fn read(text: &str) -> Self {
        let face = text.strip_suffix(']').and_then(|t| t.split_once('[')).filter(|(_, n)| n.len() == 1);
        match face.and_then(|(name, n)| Some((name, n.parse().ok().filter(|n| *n < 6)?))) {
            Some((name, face)) => Self { name: name.to_owned(), face: Some(face) },
            None => Self { name: text.to_owned(), face: None },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Target(usize, Option<Spot>),
    Depth(Option<Spot>),
    ClearColorFrom(String),
    ClearDepthFrom(String),
    ClearColor,
    ClearDepth,
    External,
    Pass(String),
    /// Команда прохода: прямоугольник на весь кадр или сама модель.
    Draw {
        buffer: bool,
    },
    LoopBy(String),
    LoopIndex(String),
    LoopEnd,
}

pub struct Pass {
    pub name: String,
    /// Сценарий прохода. Без него проход просто рисует модель, а сценарий без `Draw` не рисует ничего.
    pub script: Option<Vec<Step>>,
}

pub struct Technique {
    pub handle: Handle,
    pub name: String,
    pub stage: Stage,
    subset: Vec<std::ops::RangeInclusive<usize>>,
    pub texture: Option<bool>,
    pub sphere: Option<bool>,
    pub toon: Option<bool>,
    pub passes: Vec<Pass>,
    /// Сценарий техники. Без него рисуются все проходы подряд, а пустой не рисует ничего.
    pub script: Option<Vec<Step>>,
    /// Берётся ли за технику видеокарта и знает ли она хотя бы такие шейдеры.
    pub valid: bool,
    pub known: bool,
}

impl Technique {
    /// Годится ли техника материалу с таким номером.
    pub fn covers(&self, material: usize) -> bool {
        self.subset.is_empty() || self.subset.iter().any(|r| r.contains(&material))
    }
}

/// Загруженный эффект.
pub struct Effect {
    pub(crate) raw: RawEffect,
    pub path: PathBuf,
    pub order: Order,
    pub(crate) roles: Vec<(Parameter, Role)>,
    pub(crate) techniques: Vec<Technique>,
    pub(crate) plans: Vec<TargetPlan>,
    pub(crate) targets: RefCell<HashMap<String, Target>>,
    pub(crate) animated: Vec<Animated>,
    /// Что в эффекте загрузить не удалось.
    pub problems: Vec<String>,
    /// Ход загрузки теми же строками, что в журнале MME.
    pub story: String,
}

impl Effect {
    /// Меняется ли картинка со временем сама.
    pub fn moves(&self) -> bool {
        !self.animated.is_empty() || self.roles.iter().any(|(_, r)| matches!(r, Role::Time { motion: false, .. }))
    }

    /// Сторонние кадры эффекта: имя, описание автора и чем в них рисовать объекты.
    pub fn asides(&self) -> impl Iterator<Item = (&str, &OffscreenPlan)> {
        self.plans.iter().filter_map(|p| Some((p.parameter.name.as_str(), p.offscreen.as_ref()?)))
    }

    /// Сам ли эффект задаёт толщину контура.
    pub(crate) fn sizes_edges(&self) -> bool {
        self.roles.iter().any(|(_, r)| matches!(r, Role::Color { what: Color::EdgeSize, .. }))
    }
}

/// Аннотации параметра: имена без учёта регистра.
pub struct Notes<'a> {
    raw: &'a RawEffect,
    list: Vec<Parameter>,
}

impl<'a> Notes<'a> {
    pub fn new(raw: &'a RawEffect, list: Vec<Parameter>) -> Self {
        Self { raw, list }
    }

    fn get(&self, name: &str) -> Option<&Parameter> {
        self.list.iter().find(|p| p.name.eq_ignore_ascii_case(name))
    }

    pub fn text(&self, name: &str) -> Option<String> {
        self.get(name).filter(|p| p.kind == Kind::Text).map(|p| self.raw.string(p.handle).trim().to_owned())
    }

    pub fn numbers(&self, name: &str) -> Option<Vec<f32>> {
        self.get(name).filter(|p| p.kind != Kind::Text && p.numbers > 0).map(|p| self.raw.numbers(p))
    }

    pub fn number(&self, name: &str) -> Option<f32> {
        self.numbers(name).map(|n| n[0])
    }

    pub fn flag(&self, name: &str) -> Option<bool> {
        self.number(name).map(|n| n != 0.0)
    }
}

const FIXED: [&str; 15] = [
    "sabi_accessory",
    "sabi_receives",
    "parthf",
    "sabi_sun",
    "spadd",
    "transp",
    "use_texture",
    "use_spheremap",
    "use_toon",
    "opadd",
    "VertexCount",
    "SubsetCount",
    "subtex",
    "vcol",
    "use_subtexture",
];

/// Роль параметра; `None` — программа его не трогает.
pub fn role(parameter: &Parameter, notes: &Notes) -> Option<Role> {
    let object = notes.text("Object").unwrap_or_default();
    let light = object.eq_ignore_ascii_case("light");
    if parameter.kind == Kind::Matrix {
        let name = parameter.semantic.as_str();
        let (base, inverse, transpose) = if let Some(base) = name.strip_suffix("INVERSETRANSPOSE") {
            (base, true, true)
        } else if let Some(base) = name.strip_suffix("INVERSE") {
            (base, true, false)
        } else if let Some(base) = name.strip_suffix("TRANSPOSE") {
            (base, false, true)
        } else {
            (name, false, false)
        };
        let (world, view, projection) = match base {
            "WORLD" => (true, false, false),
            "VIEW" => (false, true, false),
            "PROJECTION" => (false, false, true),
            "WORLDVIEW" => (true, true, false),
            "VIEWPROJECTION" => (false, true, true),
            "WORLDVIEWPROJECTION" => (true, true, true),
            _ => (false, false, false),
        };
        if world || view || projection {
            return Some(Role::Matrix { world, view, projection, light, inverse, transpose });
        }
    }
    let color = |what| Some(Role::Color { what, light });
    match parameter.semantic.as_str() {
        "POSITION" => Some(Role::Position { light }),
        "DIRECTION" => Some(Role::Direction { light }),
        "DIFFUSE" => color(Color::Diffuse),
        "AMBIENT" => color(Color::Ambient),
        "EMISSIVE" => color(Color::Emissive),
        "SPECULAR" => color(Color::Specular),
        "SPECULARPOWER" => color(Color::Power),
        "TOONCOLOR" => color(Color::Toon),
        "EDGECOLOR" => color(Color::Edge),
        "EDGESIZE" => color(Color::EdgeSize),
        "GROUNDSHADOWCOLOR" => color(Color::GroundShadow),
        "ADDINGTEXTURE" => color(Color::AddTexture),
        "MULTIPLYINGTEXTURE" => color(Color::MulTexture),
        "ADDINGSPHERETEXTURE" => color(Color::AddSphere),
        "MULTIPLYINGSPHERETEXTURE" => color(Color::MulSphere),
        "MATERIALTEXTURE" => Some(Role::Texture(Slot::Material)),
        "MATERIALSPHEREMAP" => Some(Role::Texture(Slot::Sphere)),
        "MATERIALTOONTEXTURE" => Some(Role::Texture(Slot::Toon)),
        "ZPLOT" => Some(Role::Texture(Slot::Shadow)),
        "VIEWPORTPIXELSIZE" => Some(Role::Viewport),
        "TIME" | "ELAPSEDTIME" => {
            Some(Role::Time { elapsed: parameter.semantic == "ELAPSEDTIME", motion: notes.flag("SyncInEditMode").unwrap_or(false) })
        }
        "MOUSEPOSITION" => Some(Role::Pointer),
        "LEFTMOUSEDOWN" => Some(Role::Button(0)),
        "MIDDLEMOUSEDOWN" => Some(Role::Button(1)),
        "RIGHTMOUSEDOWN" => Some(Role::Button(2)),
        "CONTROLOBJECT" => {
            Some(Role::Control { object: notes.text("name").unwrap_or_default(), item: notes.text("item").unwrap_or_default() })
        }
        "TEXTUREVALUE" => notes.text("TextureName").map(Role::TextureValue),
        _ if FIXED.contains(&parameter.name.as_str()) => Some(Role::Fixed(parameter.name.clone())),
        "" => builtin(parameter),
        _ => None,
    }
}

/// Переменные шейдера самого MMD: MME передаёт их эффекту просто по имени. Ими пользуется, например, AutoLuminous.
fn builtin(parameter: &Parameter) -> Option<Role> {
    let matrix = |world, view, light| Some(Role::Matrix { world, view, projection: view, light, inverse: false, transpose: false });
    let color = |what| Some(Role::Color { what, light: false });
    match (parameter.name.as_str(), parameter.kind == Kind::Matrix) {
        ("matWorldViewProj", true) => matrix(true, true, false),
        ("matLightViewProj", true) => matrix(true, true, true),
        ("matWorld", true) => matrix(true, false, false),
        ("EgColor", false) => color(Color::Shade),
        ("SpcColor", false) => color(Color::Gloss),
        ("DifColor", false) => color(Color::Straight),
        ("ToonColor", false) => color(Color::Toon),
        ("TexCAdd", false) => color(Color::AddTexture),
        ("TexCMul", false) => color(Color::MulTexture),
        ("SphCAdd", false) => color(Color::AddSphere),
        ("SphCMul", false) => color(Color::MulSphere),
        ("LightDir", false) => Some(Role::Direction { light: true }),
        ("Place", false) => Some(Role::Position { light: false }),
        _ => None,
    }
}

/// Перемножить то, что просит параметр. Порядок glam обратный порядку
/// Direct3D, поэтому байты результата одинаковы.
pub fn matrix(role: &Role, world: Mat4, view: Mat4, projection: Mat4) -> [f32; 16] {
    let Role::Matrix { world: w, view: v, projection: p, inverse, transpose, .. } = *role else { return Mat4::IDENTITY.to_cols_array() };
    let pick = |on: bool, m: Mat4| if on { m } else { Mat4::IDENTITY };
    // Порядок D3DX: от него зависят последние знаки глубины у совпадающих плоскостей.
    let mut m = pick(p, projection) * (pick(v, view) * pick(w, world));
    if inverse {
        m = m.inverse();
    }
    if transpose {
        m = m.transpose();
    }
    m.to_cols_array()
}

fn format(name: &str) -> Option<D3DFORMAT> {
    let name = name.trim().to_uppercase();
    let name = name.trim_start_matches("D3DFMT_").trim_start_matches("FMT_");
    Some(match name {
        "A8R8G8B8" => D3DFMT_A8R8G8B8,
        "X8R8G8B8" => D3DFMT_X8R8G8B8,
        "A8B8G8R8" => D3DFMT_A8B8G8R8,
        "R5G6B5" => D3DFMT_R5G6B5,
        "A2R10G10B10" => D3DFMT_A2R10G10B10,
        "A2B10G10R10" => D3DFMT_A2B10G10R10,
        "A16B16G16R16" => D3DFMT_A16B16G16R16,
        "G16R16" => D3DFMT_G16R16,
        "R16F" => D3DFMT_R16F,
        "G16R16F" => D3DFMT_G16R16F,
        "A16B16G16R16F" => D3DFMT_A16B16G16R16F,
        "R32F" => D3DFMT_R32F,
        "G32R32F" => D3DFMT_G32R32F,
        "A32B32G32R32F" => D3DFMT_A32B32G32R32F,
        "A8" => D3DFMT_A8,
        "L8" => D3DFMT_L8,
        "L16" => D3DFMT_L16,
        "D16" => D3DFMT_D16,
        "D24X8" => D3DFMT_D24X8,
        "D24S8" => D3DFMT_D24S8,
        "D32" => D3DFMT_D32,
        "D24FS8" => D3DFMT_D24FS8,
        "D32F_LOCKABLE" => D3DFMT_D32F_LOCKABLE,
        _ => return None,
    })
}

/// Описание цели отрисовки. `load` открывает вложенный эффект по пути из правила.
pub fn target(parameter: &Parameter, notes: &Notes, load: &mut dyn FnMut(&str) -> Option<Rc<Effect>>) -> Option<TargetPlan> {
    let (depth, aside) = match parameter.semantic.as_str() {
        "RENDERCOLORTARGET" => (false, false),
        "RENDERDEPTHSTENCILTARGET" => (true, false),
        "OFFSCREENRENDERTARGET" => (false, true),
        _ => return None,
    };
    let whole = |n: f32| n.max(1.0) as u32;
    let size = match (notes.numbers("Dimensions"), notes.number("Width"), notes.number("Height"), notes.numbers("ViewportRatio")) {
        (Some(d), ..) if d.len() >= 2 => Size::Fixed(whole(d[0]), whole(d[1])),
        (_, Some(w), Some(h), _) => Size::Fixed(whole(w), whole(h)),
        (.., Some(r)) if r.len() >= 2 => Size::Ratio(r[0], r[1]),
        _ => Size::Ratio(1.0, 1.0),
    };
    let fallback = if depth { D3DFMT_D24S8 } else { D3DFMT_A8R8G8B8 };
    let link = parameter.shared && notes.list.is_empty();
    let offscreen = (aside && !link).then(|| OffscreenPlan {
        about: notes.text("Description").unwrap_or_default(),
        clear: notes.numbers("ClearColor").and_then(|c| c.get(..4)?.try_into().ok()).unwrap_or([0.0, 0.0, 0.0, 1.0]),
        depth: notes.number("ClearDepth").unwrap_or(1.0),
        rules: rules(&notes.text("DefaultEffect").unwrap_or_default())
            .into_iter()
            .map(|(pattern, value)| {
                let how = match value.to_lowercase().as_str() {
                    "" | "none" => Offscreen::Basic,
                    "hide" => Offscreen::Hidden,
                    "main_default" => Offscreen::Main,
                    _ => load(&value).map_or(Offscreen::Basic, Offscreen::With),
                };
                OffscreenRule { pattern, how }
            })
            .collect(),
    });
    let round = || parameter.code == code::CUBE || notes.text("ResourceType").is_some_and(|t| t.eq_ignore_ascii_case("cube"));
    Some(TargetPlan {
        parameter: parameter.clone(),
        depth,
        cube: !depth && !aside && round(),
        size,
        levels: notes.number("Miplevels").or_else(|| notes.number("Levels")).map_or(1, |n| n.max(0.0) as u32),
        format: notes.text("Format").and_then(|f| format(&f)).unwrap_or(fallback),
        smooth: notes.flag("AntiAlias").or(aside.then_some(false)),
        offscreen,
        link,
    })
}

/// `self = hide; *.pmx = full.fx;` — пары через точку с запятой.
fn rules(text: &str) -> Vec<(String, String)> {
    text.split(';').filter_map(|r| r.split_once('=')).map(|(p, v)| (p.trim().to_owned(), v.trim().to_owned())).collect()
}

/// Подходит ли имя под образец со звёздочкой и знаком вопроса.
pub fn matches(pattern: &str, name: &str) -> bool {
    fn go(p: &[char], n: &[char]) -> bool {
        match p.split_first() {
            None => n.is_empty(),
            Some(('*', rest)) => (0..=n.len()).any(|i| go(rest, &n[i..])),
            Some((c, rest)) => n.split_first().is_some_and(|(d, tail)| (*c == '?' || c == d) && go(rest, tail)),
        }
    }
    let letters = |s: &str| s.to_lowercase().chars().collect::<Vec<_>>();
    go(&letters(pattern), &letters(name))
}

/// Номера материалов: `0,2-4,7-`.
fn subset(text: &str) -> Vec<std::ops::RangeInclusive<usize>> {
    text.split(',')
        .filter_map(|part| match part.trim().split_once('-') {
            None => part.trim().parse().ok().map(|n| n..=n),
            Some((from, to)) => {
                let from = from.trim().parse().ok()?;
                Some(from..=if to.trim().is_empty() { usize::MAX } else { to.trim().parse().ok()? })
            }
        })
        .collect()
}

/// Что MME говорит о командах эффекта. С ошибками он эффект не загружает.
#[derive(Default)]
pub struct Remarks {
    pub warnings: String,
    pub errors: String,
}

impl Remarks {
    fn warn(&mut self, what: &str, name: &str, place: &str) {
        self.warnings += &format!("Warning: {what}: {name}  ({place})\n");
    }

    fn fail(&mut self, what: &str, name: &str, place: &str) {
        self.errors += &format!("Error: {what}: {name}  ({place})\n");
    }
}

/// Строка из команд через точку с запятой: команда строчными буквами и её значение как есть.
/// Где команда не разобралась, там весь остаток строки.
fn commands(text: &str) -> Vec<Result<(String, String), String>> {
    let lines: Vec<&str> = text.split(';').map(str::trim).filter(|l| !l.is_empty()).collect();
    let word = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_alphanumeric() || c == '_');
    let read = |(i, line): (usize, &&str)| match line.split_once('=').map(|(k, v)| (k.trim_end(), v.trim_start())) {
        Some((key, value)) if word(key) && !value.contains(|c: char| c == '=' || c.is_whitespace()) => {
            Ok((key.to_lowercase(), value.to_owned()))
        }
        _ => Err(lines[i..].iter().map(|l| format!("{l};")).collect()),
    };
    lines.iter().enumerate().map(read).collect()
}

/// Чей это сценарий: имена в нём должны быть известны эффекту.
struct Words<'a> {
    parameters: &'a [Parameter],
    /// Имена проходов; у сценария самого прохода их нет.
    passes: Option<&'a [String]>,
    place: String,
}

impl Words<'_> {
    fn read(&self, text: &str, remarks: &mut Remarks) -> Vec<Step> {
        let mut steps = Vec::new();
        for command in commands(text) {
            match command {
                Ok((key, value)) => steps.extend(self.step(&key, value, remarks)),
                Err(rest) => remarks.fail("script syntax error", &rest, &self.place),
            }
        }
        steps
    }

    fn step(&self, key: &str, value: String, remarks: &mut Remarks) -> Option<Step> {
        let of_technique = self.passes.is_some();
        Some(match key {
            "rendercolortarget" | "rendercolortarget0" => Step::Target(0, self.spot(&value, false, remarks)),
            "rendercolortarget1" => Step::Target(1, self.spot(&value, false, remarks)),
            "rendercolortarget2" => Step::Target(2, self.spot(&value, false, remarks)),
            "rendercolortarget3" => Step::Target(3, self.spot(&value, false, remarks)),
            "renderdepthstenciltarget" => Step::Depth(self.spot(&value, true, remarks)),
            "clearsetcolor" => {
                let fits = |p: &Parameter| p.code == code::FLOAT && p.columns == 4 && p.numbers == 4;
                self.parameter(&value, fits, "type of clear color must be 'float4'", remarks);
                Step::ClearColorFrom(value)
            }
            "clearsetdepth" => {
                let fits = |p: &Parameter| p.code == code::FLOAT && p.numbers == 1;
                self.parameter(&value, fits, "type of clear depth must be 'float'", remarks);
                Step::ClearDepthFrom(value)
            }
            "clear" => match value.to_lowercase().as_str() {
                "color" => Step::ClearColor,
                "depth" => Step::ClearDepth,
                _ => {
                    remarks.warn("unknown clear type", &value, &self.place);
                    return None;
                }
            },
            "scriptexternal" if of_technique => {
                if !value.eq_ignore_ascii_case("color") {
                    remarks.warn("unknown script external type", &value, &self.place);
                    return None;
                }
                Step::External
            }
            "draw" if !of_technique => match value.to_lowercase().as_str() {
                "buffer" => Step::Draw { buffer: true },
                "geometry" => Step::Draw { buffer: false },
                _ => {
                    remarks.warn("unknown draw type", &value, &self.place);
                    return None;
                }
            },
            "pass" if of_technique => {
                if !self.passes.is_some_and(|all| all.contains(&value)) {
                    remarks.fail("unknown pass name", &value, &self.place);
                }
                Step::Pass(value)
            }
            "loopbycount" => {
                self.parameter(&value, counts, "type of loop count must be 'int' or 'bool'", remarks);
                Step::LoopBy(value)
            }
            "loopgetindex" => {
                self.parameter(&value, counts, "type of loop index must be 'int' or 'bool'", remarks);
                Step::LoopIndex(value)
            }
            "loopend" => Step::LoopEnd,
            "renderport" => return None,
            _ => {
                remarks.warn("unsupported script command", key, &self.place);
                return None;
            }
        })
    }

    fn parameter(&self, name: &str, fits: impl Fn(&Parameter) -> bool, wrong: &str, remarks: &mut Remarks) {
        match self.parameters.iter().find(|p| p.name == name) {
            Some(parameter) if fits(parameter) => {}
            Some(_) => remarks.fail(wrong, name, &self.place),
            None => remarks.fail("unknown parameter name", name, &self.place),
        }
    }

    /// Цель рисования; пустое имя возвращает обычную.
    fn spot(&self, value: &str, depth: bool, remarks: &mut Remarks) -> Option<Spot> {
        if value.is_empty() {
            return None;
        }
        let spot = Spot::read(value);
        let flat = if spot.face.is_some() { code::CUBE } else { code::TEXTURE_2D };
        let wrong = match self.parameters.iter().find(|p| p.name == spot.name) {
            None => Some("unknown texture name"),
            Some(p) if p.code != code::TEXTURE && p.code != flat => Some("invalid texture name"),
            Some(p) if depth && p.semantic != "RENDERDEPTHSTENCILTARGET" => Some("invalid render depth stencil target"),
            Some(p) if !depth && p.semantic != "RENDERCOLORTARGET" => Some("invalid render color target"),
            Some(_) => None,
        };
        if let Some(wrong) = wrong {
            remarks.fail(wrong, value, &self.place);
        }
        Some(spot)
    }
}

/// Годится ли параметр для счёта кругов.
fn counts(p: &Parameter) -> bool {
    matches!(p.code, code::BOOL | code::INT | code::FLOAT) && p.numbers == 1
}

/// Техники эффекта. `listed` — их имена по порядку, если эффект перечислил их сам: остальных тогда нет.
pub fn techniques(raw: &RawEffect, parameters: &[Parameter], listed: Option<&[String]>, remarks: &mut Remarks) -> Vec<Technique> {
    let all = raw.techniques();
    let order: Vec<usize> = match listed {
        Some(names) => names.iter().filter_map(|n| all.iter().position(|t| t.1 == *n)).collect(),
        None => (0..all.len()).collect(),
    };
    order
        .into_iter()
        .map(|i| {
            let (handle, name, notes, passes) = all[i].clone();
            let notes = Notes::new(raw, notes);
            let place = format!("technique: {name}");
            let mode = notes.text("MMDPass").map(|s| s.to_lowercase());
            let stage = match mode.as_deref() {
                None | Some("object") => Stage::Object,
                Some("object_ss") => Stage::ObjectShadowed,
                Some("edge") => Stage::Edge,
                Some("shadow") => Stage::GroundShadow,
                Some("zplot") => Stage::Depth,
                Some(other) => {
                    remarks.fail("unknown pass mode", other, &place);
                    Stage::Other
                }
            };
            let names: Vec<String> = passes.iter().map(|p| p.0.clone()).collect();
            let words = Words { parameters, passes: Some(&names), place };
            let script = notes.text("Script").map(|text| words.read(&text, remarks));
            let passes = passes.into_iter().map(|(pass, notes)| {
                let words = Words { parameters, passes: None, place: format!("pass: {pass}, technique: {name}") };
                Pass { name: pass, script: Notes::new(raw, notes).text("Script").map(|text| words.read(&text, remarks)) }
            });
            let passes = passes.collect();
            Technique {
                handle,
                stage,
                subset: subset(&notes.text("Subset").unwrap_or_default()),
                texture: notes.flag("UseTexture"),
                sphere: notes.flag("UseSphereMap"),
                toon: notes.flag("UseToon"),
                passes,
                script,
                name,
                valid: true,
                known: true,
            }
        })
        .collect()
}

/// Порядок эффекта и имена техник из `STANDARDSGLOBAL`, если он их перечисляет.
pub fn standards(raw: &RawEffect, parameters: &[Parameter], remarks: &mut Remarks) -> (Order, Option<Vec<String>>) {
    let Some(global) = parameters.iter().find(|p| p.semantic == "STANDARDSGLOBAL") else { return (Order::Object, None) };
    let notes = Notes::new(raw, raw.annotations_of(global));
    let word = |name: &str| notes.text(name).unwrap_or_default().to_lowercase();
    let order = match (word("ScriptClass").as_str(), word("ScriptOrder").as_str()) {
        ("scene" | "sceneorobject", "postprocess") => Order::After,
        ("scene" | "sceneorobject", "preprocess") => Order::Before,
        _ => Order::Object,
    };
    let known: Vec<String> = raw.techniques().into_iter().map(|t| t.1).collect();
    let listed = notes.text("Script").map(|script| listed(&script, &known, &format!("parameter: {}", global.name), remarks));
    // Новый вид с ошибочным списком справляется как может: берёт все техники.
    (order, listed.filter(|l| !l.is_empty() || remarks.errors.is_empty()))
}

/// `Technique=a;` или `Technique=Technique?a:b;` — с выбором.
fn listed(script: &str, known: &[String], place: &str, remarks: &mut Remarks) -> Vec<String> {
    let mut list = Vec::new();
    let script: String = script.split_whitespace().collect();
    for command in commands(&script) {
        let (key, value) = match command {
            Ok(pair) => pair,
            Err(rest) => {
                remarks.fail("script syntax error", &rest, place);
                continue;
            }
        };
        if key != "technique" {
            remarks.warn("unsupported script command", &key, place);
            continue;
        }
        let choice = value.split_once('?').map(|(_, names)| names);
        for name in choice.unwrap_or(&value).split(|c| c == ':' && choice.is_some()).filter(|n| !n.is_empty()) {
            if known.iter().any(|k| k == name) {
                list.push(name.to_owned());
            } else if choice.is_some() {
                remarks.warn("unknown technique name", name, place);
            } else {
                remarks.fail("unknown technique name", name, place);
            }
        }
    }
    list
}

/// Ошибки, из-за которых MME не загружает собранный эффект.
pub fn wrong(raw: &RawEffect, parameters: &[Parameter]) -> String {
    let mut remarks = Remarks::default();
    let (_, listed) = standards(raw, parameters, &mut remarks);
    techniques(raw, parameters, listed.as_deref(), &mut remarks);
    remarks.errors.trim_end().to_owned()
}

/// Путь из эффекта: относительно его папки, с любой косой чертой.
pub fn beside(effect: &Path, name: &str) -> PathBuf {
    let relative: PathBuf = name.split(['\\', '/']).collect();
    effect.parent().map_or_else(|| relative.clone(), |dir| dir.join(&relative))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_languages_are_read() {
        assert!(matches("*.pm?", "Модель.PMX") && matches("*", "") && !matches("*.x", "a.pmx"));
        let materials = subset("0, 2-4,7-");
        let covered: Vec<usize> = (0..10).filter(|n| materials.iter().any(|r| r.contains(n))).collect();
        assert_eq!(covered, [0, 2, 3, 4, 7, 8, 9]);
        assert_eq!(rules("self = hide; *=a\\b.fx;"), [("self".into(), "hide".into()), ("*".into(), "a\\b.fx".into())]);
        assert_eq!(Spot::read("Куб[5]"), Spot { name: "Куб".into(), face: Some(5) });
        assert_eq!(Spot::read("Куб[6]"), Spot { name: "Куб[6]".into(), face: None });
    }

    fn parameter(name: &str, semantic: &str, code: u32, numbers: u32) -> Parameter {
        Parameter {
            handle: std::ptr::null(),
            name: name.into(),
            semantic: semantic.into(),
            kind: Kind::Other,
            code,
            columns: numbers,
            numbers,
            shared: false,
            annotations: 0,
        }
    }

    /// Сценарий техники с проходом `P`: шаги, предупреждения и ошибки.
    fn script(text: &str) -> (Vec<Step>, String, String) {
        let parameters = [
            parameter("Buf", "RENDERCOLORTARGET", code::TEXTURE_2D, 0),
            parameter("Cube", "RENDERCOLORTARGET", code::CUBE, 0),
            parameter("Z", "RENDERDEPTHSTENCILTARGET", code::TEXTURE, 0),
            parameter("C", "", code::FLOAT, 4),
            parameter("N", "", code::INT, 1),
        ];
        let (passes, mut remarks) = (["P".to_owned()], Remarks::default());
        let words = Words { parameters: &parameters, passes: Some(&passes), place: "technique: T".into() };
        let steps = words.read(text, &mut remarks);
        (steps, remarks.warnings, remarks.errors)
    }

    #[test]
    fn commands_of_scripts_have_no_case() {
        let (steps, warnings, errors) =
            script("RenderColorTarget0=Buf; ClearSetColor=C; Clear=Color; Clear=Depth; ScriptExternal=Color; RenderColorTarget0=; Pass=P;");
        assert_eq!(steps.len(), 7);
        let buf = Step::Target(0, Some(Spot { name: "Buf".into(), face: None }));
        assert_eq!((&steps[0], &steps[5], warnings + &errors), (&buf, &Step::Target(0, None), String::new()));
        let (same, ..) =
            script(";;rendercolortarget = Buf;CLEARSETCOLOR=C;clear=COLOR;Clear=depth;scriptexternal=color;RenderColortarget0=;pass=P");
        assert_eq!(same, steps);
    }

    #[test]
    fn what_mme_does_not_know_is_skipped_with_a_warning() {
        let (steps, warnings, errors) = script("Clear=Stencil;ScriptExternal=Depth;Draw=Buffer;RenderPort=a;Pass=P;");
        assert_eq!((steps, errors.as_str()), (vec![Step::Pass("P".into())], ""));
        assert_eq!(
            warnings,
            "Warning: unknown clear type: Stencil  (technique: T)\n\
             Warning: unknown script external type: Depth  (technique: T)\n\
             Warning: unsupported script command: draw  (technique: T)\n"
        );
    }

    #[test]
    fn faces_of_a_cube_are_targets() {
        let (steps, _, errors) = script("RenderColorTarget0=Cube[3];RenderDepthStencilTarget=Z;");
        assert_eq!((&steps[0], errors.as_str()), (&Step::Target(0, Some(Spot { name: "Cube".into(), face: Some(3) })), ""));
        for (text, error) in [
            ("RenderColorTarget0=Cube;", "invalid texture name: Cube"),
            ("RenderColorTarget0=Buf[3];", "invalid texture name: Buf[3]"),
            ("RenderColorTarget0=Cube[6];", "unknown texture name: Cube[6]"),
            ("RenderColorTarget0=Z;", "invalid render color target: Z"),
            ("RenderDepthStencilTarget=Buf;", "invalid render depth stencil target: Buf"),
            ("Pass=p;", "unknown pass name: p"),
            ("LoopByCount=M;", "unknown parameter name: M"),
            ("LoopByCount=C;", "type of loop count must be 'int' or 'bool': C"),
            ("ClearSetColor=N;", "type of clear color must be 'float4': N"),
            ("Pass=P;Pass P;Clear=Color", "script syntax error: Pass P;Clear=Color;"),
        ] {
            assert_eq!(script(text).2, format!("Error: {error}  (technique: T)\n"), "{text}");
        }
    }

    #[test]
    fn the_list_of_techniques_is_read_like_in_mme() {
        let known = ["A".to_owned(), "B".to_owned(), "C".to_owned()];
        let of = |text: &str| {
            let mut remarks = Remarks::default();
            let list = listed(text, &known, "parameter: S", &mut remarks).concat();
            (list, remarks.warnings + &remarks.errors)
        };
        assert_eq!(of("technique = Technique ? C : A;"), ("CA".into(), String::new()));
        assert_eq!(of("Technique=B;Technique=A"), ("BA".into(), String::new()));
        assert_eq!(of(""), (String::new(), String::new()));
        assert_eq!(of("Technique=Technique?X::B;"), ("B".into(), "Warning: unknown technique name: X  (parameter: S)\n".into()));
        assert_eq!(of("Technique=a;"), (String::new(), "Error: unknown technique name: a  (parameter: S)\n".into()));
    }
}
