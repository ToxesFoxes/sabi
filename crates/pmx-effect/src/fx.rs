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

use crate::d3dx::{Handle, Kind, Parameter, RawEffect};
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
    /// Чем рисовать объект с таким именем файла; `own` — кадр просит эффект самого объекта. `None` — не рисовать.
    pub fn pick(&self, name: &str, own: bool) -> Option<Paint> {
        let rule = self.rules.iter().find(|r| (own && r.pattern.eq_ignore_ascii_case("self")) || matches(&r.pattern, name));
        match rule.map(|r| &r.how) {
            Some(Offscreen::Hidden) => None,
            Some(Offscreen::With(effect)) => Some(Paint::One(effect.clone())),
            Some(Offscreen::Basic) | None => Some(Paint::Plain),
        }
    }

    /// Правила так, как их пишут в эффекте: «self=hide; *=…».
    pub fn text(&self, name: impl Fn(&Path) -> String) -> String {
        let how = |how: &Offscreen| match how {
            Offscreen::Hidden => "hide".to_owned(),
            Offscreen::Basic => "none".to_owned(),
            Offscreen::With(effect) => name(&effect.path),
        };
        self.rules.iter().map(|r| format!("{}={}; ", r.pattern, how(&r.how))).collect::<String>().trim_end().to_owned()
    }
}

/// Картинка, в которую эффект рисует.
pub struct TargetPlan {
    pub parameter: Parameter,
    pub depth: bool,
    pub size: Size,
    pub levels: u32,
    pub format: D3DFORMAT,
    /// Сглаживать края (`AntiAlias`). Без указания сглаживаются цели, в которые рисуется сама сцена.
    pub smooth: Option<bool>,
    pub offscreen: Option<OffscreenPlan>,
    /// `shared texture Map : OFFSCREENRENDERTARGET;` — без единой пометки: это не своя цель, а картинка другого эффекта.
    pub link: bool,
}

/// Цели, в которые сценарии просят нарисовать сцену.
pub fn exposed(scripts: &[&[Step]]) -> HashSet<String> {
    let mut found = HashSet::new();
    for script in scripts {
        let mut now: [Option<&String>; 4] = [None; 4];
        for step in *script {
            match step {
                Step::Target(slot, name) => now[*slot] = name.as_ref(),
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
    pub texture: Option<IDirect3DTexture9>,
    pub surface: IDirect3DSurface9,
    /// Сглаженная пара: рисуют в неё, потом она сводится в `surface`.
    pub smooth: Option<IDirect3DSurface9>,
    /// Сглаженная пара глубины: вид точек и сама поверхность, если она уже понадобилась.
    pub deep: Option<(D3DFORMAT, std::rc::Rc<std::cell::OnceCell<Option<IDirect3DSurface9>>>)>,
    /// Уменьшенные копии картинки считаются заново после рисования.
    pub mips: bool,
    pub size: (u32, u32),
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

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Target(usize, Option<String>),
    Depth(Option<String>),
    ClearColorFrom(String),
    ClearDepthFrom(String),
    ClearColor,
    ClearDepth,
    External,
    Pass(String),
    LoopBy(String),
    LoopIndex(String),
    LoopEnd,
}

pub struct Pass {
    pub name: String,
    /// Рисует прямоугольник на весь кадр, а не модель.
    pub buffer: bool,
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
    pub script: Vec<Step>,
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
                    _ => load(&value).map_or(Offscreen::Basic, Offscreen::With),
                };
                OffscreenRule { pattern, how }
            })
            .collect(),
    });
    Some(TargetPlan {
        parameter: parameter.clone(),
        depth,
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

fn script(text: &str) -> Vec<Step> {
    text.split(';')
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            let value = value.trim().to_owned();
            let name = (!value.is_empty()).then(|| value.clone());
            Some(match key.trim() {
                "RenderColorTarget" | "RenderColorTarget0" => Step::Target(0, name),
                "RenderColorTarget1" => Step::Target(1, name),
                "RenderColorTarget2" => Step::Target(2, name),
                "RenderColorTarget3" => Step::Target(3, name),
                "RenderDepthStencilTarget" => Step::Depth(name),
                "ClearSetColor" => Step::ClearColorFrom(value),
                "ClearSetDepth" => Step::ClearDepthFrom(value),
                "Clear" if value.eq_ignore_ascii_case("depth") => Step::ClearDepth,
                "Clear" => Step::ClearColor,
                "ScriptExternal" => Step::External,
                "Pass" => Step::Pass(value),
                "LoopByCount" => Step::LoopBy(value),
                "LoopGetIndex" => Step::LoopIndex(value),
                "LoopEnd" => Step::LoopEnd,
                _ => return None,
            })
        })
        .collect()
}

pub fn techniques(raw: &RawEffect) -> Vec<Technique> {
    raw.techniques()
        .into_iter()
        .map(|(handle, name, notes, passes)| {
            let notes = Notes::new(raw, notes);
            Technique {
                handle,
                name,
                stage: match notes.text("MMDPass").map(|s| s.to_lowercase()).as_deref() {
                    None | Some("object") => Stage::Object,
                    Some("object_ss") => Stage::ObjectShadowed,
                    Some("edge") => Stage::Edge,
                    Some("shadow") => Stage::GroundShadow,
                    Some("zplot") => Stage::Depth,
                    Some(_) => Stage::Other,
                },
                subset: subset(&notes.text("Subset").unwrap_or_default()),
                texture: notes.flag("UseTexture"),
                sphere: notes.flag("UseSphereMap"),
                toon: notes.flag("UseToon"),
                passes: passes
                    .into_iter()
                    .map(|(name, notes)| {
                        let script = Notes::new(raw, notes).text("Script").unwrap_or_default();
                        Pass { name, buffer: script.replace(' ', "").to_lowercase().contains("draw=buffer") }
                    })
                    .collect(),
                script: script(&notes.text("Script").unwrap_or_default()),
                valid: true,
                known: true,
            }
        })
        .collect()
}

/// Порядок эффекта и имя техники из `STANDARDSGLOBAL`.
pub fn standards(raw: &RawEffect, parameters: &[Parameter]) -> (Order, Option<String>) {
    let Some(global) = parameters.iter().find(|p| p.semantic == "STANDARDSGLOBAL") else { return (Order::Object, None) };
    let notes = Notes::new(raw, raw.annotations_of(global));
    let word = |name: &str| notes.text(name).unwrap_or_default().to_lowercase();
    let order = match (word("ScriptClass").as_str(), word("ScriptOrder").as_str()) {
        ("scene" | "sceneorobject", "postprocess") => Order::After,
        ("scene" | "sceneorobject", "preprocess") => Order::Before,
        _ => Order::Object,
    };
    // `Technique=a;` или `Technique=Technique?a:b;` — с выбором; берётся первая.
    let script = notes.text("Script").unwrap_or_default();
    let chosen = script.split(';').find_map(|s| s.trim().strip_prefix("Technique")?.trim().strip_prefix('=').map(str::to_owned));
    let chosen = chosen.map(|c| c.rsplit('?').next().unwrap_or_default().split(':').next().unwrap_or_default().trim().to_owned());
    (order, chosen.filter(|c| !c.is_empty()))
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
        let steps =
            script("RenderColorTarget0=Buf; ClearSetColor=C; Clear=Color; Clear=Depth; ScriptExternal=Color; RenderColorTarget0=; Pass=P;");
        assert_eq!(steps.len(), 7);
        assert_eq!((&steps[0], &steps[5]), (&Step::Target(0, Some("Buf".into())), &Step::Target(0, None)));
    }
}
