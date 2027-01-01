//! Кадр с эффектами: сцена из моделей и аксессуаров, тени, сторонние цели и обработка картинки.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use glam::{Mat4, Vec3, Vec4};
use rayon::prelude::*;

use pmx_render::{Lens, LineVertex, MaterialDesc, MeshVertex, Sun, TextureImage, TextureKey};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D9::*;
use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;
use windows::core::{HRESULT, Interface};

use crate::compile::Compiler;
use crate::d3dx::{D3dx, Kind, Parameter};
use crate::fx::{self, Animated, Color, Effect, Notes, Order, Role, Slot, Stage, Step, Target, Technique};

/// `D3DERR_DEVICELOST` и `D3DERR_DEVICENOTRESET`.
const LOST: [HRESULT; 2] = [HRESULT(0x8876_0868_u32 as i32), HRESULT(0x8876_0869_u32 as i32)];
/// Сторона карты теней.
const SHADOW: u32 = 2048;
/// Сколько раз сценарию можно повторить цикл: ошибка в эффекте не должна подвесить окно.
const LOOPS: usize = 256;
/// В какой ячейке вершины лежит её номер: эффекты просят его под именем `_INDEX`.
const INDEX_SLOT: u8 = 8;
/// Масштаб, который MME называет у аксессуара, которого в сцене нет.
const NOWHERE: f32 = 10.0;
/// Так эффект аксессуара зовёт кость, к которой тот привязан.
const ATTACHED_BONE: &str = "(AttachedBone)";

/// Почему кадра нет.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Видеокарта сброшена (блокировка экрана, сон): движок надо создать заново.
    Lost,
    Problem(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Lost => "видеокарта сейчас занята другой программой",
            Self::Problem(message) => message,
        })
    }
}

impl From<windows::core::Error> for Failure {
    fn from(e: windows::core::Error) -> Self {
        if LOST.contains(&e.code()) { Self::Lost } else { Self::Problem(crate::d3dx::explain(e.code())) }
    }
}

/// Какие техники эффекта годятся.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Check {
    /// Любые.
    #[default]
    Any,
    /// Как в MME: те, за которые берётся видеокарта.
    Device,
    /// «Skip Device Validation» в MME: видеокарта должна знать только сами шейдеры.
    Shaders,
}

impl Check {
    fn passes(self, technique: &Technique) -> bool {
        match self {
            Self::Any => true,
            Self::Device => technique.valid,
            Self::Shaders => technique.known,
        }
    }
}

/// Видеокарта и её шейдеры теми же строками, что в журнале MME.
pub fn about_device() -> Option<String> {
    let mut about = D3DADAPTER_IDENTIFIER9::default();
    let mut caps = D3DCAPS9::default();
    // SAFETY: обе структуры живут до конца вызовов.
    unsafe {
        let d3d = Direct3DCreate9(D3D_SDK_VERSION)?;
        d3d.GetAdapterIdentifier(0, 0, &mut about).ok()?;
        d3d.GetDeviceCaps(0, D3DDEVTYPE_HAL, &mut caps).ok()?;
    }
    let name: Vec<u8> = about.Description.iter().map(|c| *c as u8).take_while(|c| *c != 0).collect();
    let version = about.DriverVersion;
    let [a, b, c, d] = [version >> 48, version >> 32, version >> 16, version].map(|n| n & 0xFFFF);
    let shader = |version: u32| format!("{}_{}", version >> 8 & 0xFF, version & 0xFF);
    Some(format!(
        "Device: HAL: {} (driver: {a}.{b}.{c}.{d})\nShaderVersion: vs_{}, ps_{}\n",
        crate::d3dx::decode(&name),
        shader(caps.VertexShaderVersion),
        shader(caps.PixelShaderVersion)
    ))
}

/// Указатель мыши: место от −1 до 1 и для каждой кнопки — где и когда нажата.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pointer {
    pub at: [f32; 2],
    /// Левая, средняя, правая: место, нажата ли сейчас (0 или 1), время нажатия.
    pub buttons: [[f32; 4]; 3],
}

/// Что объект сообщает эффектам о своей части: `CONTROLOBJECT` с `item`.
#[derive(Clone, Copy, Debug)]
pub enum Control {
    /// Кость: её точка и матрица.
    Bone(Mat4),
    Number(f32),
    Numbers([f32; 3]),
}

/// Чем рисовать объект.
#[derive(Clone, Default)]
pub enum Paint {
    /// Как в MMD.
    #[default]
    Plain,
    One(Rc<Effect>),
    /// Своё у каждого материала.
    Each(Vec<Option<Rc<Effect>>>),
}

impl Paint {
    fn of(&self, material: usize) -> Option<&Rc<Effect>> {
        match self {
            Self::Plain => None,
            Self::One(effect) => Some(effect),
            Self::Each(list) => list.get(material)?.as_ref(),
        }
    }

    /// Разные эффекты, по одному разу каждый.
    pub fn effects(&self) -> Vec<&Rc<Effect>> {
        let mut out: Vec<&Rc<Effect>> = Vec::new();
        let list = match self {
            Self::Plain => &[],
            Self::One(effect) => return vec![effect],
            Self::Each(list) => &list[..],
        };
        for effect in list.iter().flatten() {
            if !out.iter().any(|e| Rc::ptr_eq(e, effect)) {
                out.push(effect);
            }
        }
        out
    }
}

/// Модель или аксессуар в кадре.
pub struct Object<'a> {
    /// Номер сетки, отданной движку.
    pub mesh: u32,
    /// Имя файла: по нему эффекты узнают объект.
    pub name: &'a str,
    pub accessory: bool,
    pub shown: bool,
    /// Место в сцене; вершины моделей уже стоят на своих местах.
    pub world: Mat4,
    /// В самом кадре объекта нет, а в сторонних кадрах эффектов он остаётся.
    pub away: bool,
    /// Материалы, скрытые везде.
    pub hidden: &'a [bool],
    /// Материалы, скрытые только в самом кадре.
    pub masked: &'a [bool],
    pub additive: bool,
    pub ground_shadow: bool,
    pub cast_shadow: bool,
    pub paint: Paint,
    /// Эффект всего кадра. Сам объект тогда не рисуется.
    pub scene: Option<Rc<Effect>>,
    pub control: &'a dyn Fn(&str) -> Option<Control>,
    /// К чему привязан аксессуар: место модели в списке объектов и матрица кости.
    pub attached: Option<(usize, Mat4)>,
}

/// Картинка позади сцены: номер отданной движку, место и величина в точках кадра.
#[derive(Clone, Copy, Debug)]
pub struct Cloth {
    pub slot: usize,
    pub at: [f32; 2],
    pub size: [f32; 2],
}

/// Чем рисовать объект в одном кадре и каких материалов там нет: у каждого кадра эффекта список свой.
#[derive(Clone, Default)]
pub struct Look {
    pub paint: Paint,
    pub hidden: Vec<bool>,
}

/// Чем рисовать объект в сторонний кадр: владелец кадра, имя цели, объект.
/// `None` — как велит сам эффект, `Some(None)` — не рисовать.
pub type Aside<'a> = dyn Fn(usize, &str, usize) -> Option<Option<Look>> + 'a;

/// Чем рисуется контур материалов с эффектом.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EdgeSource {
    /// Как в MME: техникой эффекта, а без неё — обычным контуром.
    #[default]
    Mme,
    /// Всегда обычным контуром, если эффект не отключил его пустой техникой.
    Usual,
    /// Только техникой эффекта.
    Effect,
}

pub struct Frame<'a> {
    pub width: u32,
    pub height: u32,
    pub lens: Lens,
    pub background: [f32; 3],
    pub cloths: &'a [Cloth],
    /// Сетка и оси.
    pub lines: &'a [LineVertex],
    pub light_direction: Vec3,
    pub light_color: [f32; 3],
    /// Камера карты теней. `None` — собственных теней нет.
    pub shadow: Option<Sun>,
    /// Цвет тени на полу.
    pub ground_shadow: Option<[f32; 4]>,
    /// Сглаживать края.
    pub smooth: bool,
    /// Грани объектов рисуются одними рёбрами.
    pub wireframe: bool,
    /// Кадры идут подряд: можно отдать предыдущий, не дожидаясь этого.
    pub late: bool,
    pub edges: bool,
    /// Модели полупрозрачны, пока их правят: эффекты узнают об этом из `transp`.
    pub ghost: bool,
    pub edge_source: EdgeSource,
    pub edge_scale: f32,
    /// Часы и время движения, секунды, и сколько прошло с прошлого кадра.
    pub time: f32,
    pub elapsed: f32,
    pub motion_time: f32,
    pub motion_elapsed: f32,
    pub pointer: Pointer,
    pub objects: &'a [Object<'a>],
    /// Столько первых объектов рисуется до тени на полу.
    pub before_ground: usize,
    pub aside: &'a Aside<'a>,
}

struct Geometry {
    vertices: IDirect3DVertexBuffer9,
    /// Те же вершины, раздутые на толщину контура.
    edges: IDirect3DVertexBuffer9,
    /// Дополнительные развёртки со второй по четвёртую и номер вершины.
    more: IDirect3DVertexBuffer9,
    indices: IDirect3DIndexBuffer9,
    vertex_count: u32,
    index_count: u32,
}

/// Дополнительные развёртки вершины со второй по четвёртую.
pub type MoreUv = [[f32; 4]; 3];

#[repr(C)]
#[derive(Clone, Copy)]
struct MoreVertex {
    uv: MoreUv,
    index: f32,
}

/// Сетка одного объекта.
#[derive(Default)]
struct Mesh {
    geometry: Option<Geometry>,
    /// Вершины последней позы: из них считается контур.
    posed: Vec<MeshVertex>,
    index_copy: Vec<u32>,
    materials: Vec<MaterialDesc>,
    /// Картинка и цвет её нижнего края.
    textures: HashMap<TextureKey, (IDirect3DTexture9, [f32; 3])>,
}

impl Mesh {
    fn texture(&self, key: Option<TextureKey>) -> Option<&(IDirect3DTexture9, [f32; 3])> {
        self.textures.get(&key?)
    }

    fn shown(&self, object: &Object, masked: &[bool]) -> Vec<usize> {
        let covered = |list: &[bool], i: usize| list.get(i).copied().unwrap_or(false);
        let seen = |i: &usize| {
            let m = &self.materials[*i];
            // Аксессуары эффектов часто сами прозрачны: их точки красит эффект.
            m.index_count > 0 && (m.diffuse[3] > 0.0 || object.accessory) && !covered(object.hidden, *i) && !covered(masked, *i)
        };
        (0..self.materials.len()).filter(seen).collect()
    }
}

/// Матрицы, с которыми рисуется сейчас.
#[derive(Clone, Copy)]
struct Scene {
    world: Mat4,
    view: Mat4,
    projection: Mat4,
    light_view: Mat4,
    light_projection: Mat4,
}

pub struct Engine {
    compiler: Arc<Compiler>,
    device: IDirect3DDevice9,
    /// Какие техники эффектов брать.
    pub check: Check,
    basic: Effect,
    mesh_layout: IDirect3DVertexDeclaration9,
    quad_layout: IDirect3DVertexDeclaration9,
    line_layout: IDirect3DVertexDeclaration9,
    meshes: HashMap<u32, Mesh>,
    cloths: HashMap<usize, IDirect3DTexture9>,
    white: IDirect3DTexture9,
    main: Option<Main>,
    /// Глубина для сторонних кадров, по размеру.
    depths: RefCell<HashMap<(u32, u32), Target>>,
    /// Цели, общие для нескольких эффектов (`shared`).
    shared: RefCell<HashMap<String, Target>>,
    /// Копия готового кадра для текстур, на которых он виден.
    shot: Option<(IDirect3DTexture9, (u32, u32))>,
    shadow: Target,
    shadow_depth: Target,
    /// Куда рисовать следующему проходу. Устройству это сообщается перед самим рисованием.
    place: RefCell<Option<Place>>,
    moved: Cell<bool>,
    smooth: Cell<bool>,
    /// Свет для объекта, который рисуется: окружающий, прямой и цвет бликов.
    lit: Cell<[Vec3; 3]>,
    /// Чем очищен кадр: этим же очищает сценарий, который не назвал своего цвета.
    cleared: Cell<[f32; 4]>,
    /// Цели, в которые рисуют сейчас: сглаженные ещё надо свести.
    drawn: RefCell<Vec<Target>>,
    // Библиотека хранит общие значения эффектов и потому уходит последней.
    d3dx: D3dx,
}

/// Общее для сценариев техники и её проходов: куда возвращаться и чем очищать.
struct Course<'a> {
    effect: &'a Effect,
    home: Place,
    color: Cell<[f32; 4]>,
    depth: Cell<f32>,
}

/// Цели рисования: до четырёх картинок сразу и глубина к ним.
#[derive(Clone)]
struct Place {
    colors: [Option<Target>; 4],
    depth: Target,
}

struct Main {
    size: (u32, u32),
    smooth: bool,
    color: Target,
    depth: Target,
    /// Кадры, которые видеокарта переписывает в обычную память, и какой из них отправлен последним.
    memory: [IDirect3DSurface9; 2],
    sent: Cell<Option<usize>>,
}

fn element(stream: u16, offset: u16, kind: D3DDECLTYPE, usage: D3DDECLUSAGE, index: u8) -> D3DVERTEXELEMENT9 {
    D3DVERTEXELEMENT9 { Stream: stream, Offset: offset, Type: kind.0 as u8, Method: 0, Usage: usage.0 as u8, UsageIndex: index }
}

const LAST: D3DVERTEXELEMENT9 = D3DVERTEXELEMENT9 { Stream: 0xFF, Offset: 0, Type: 17, Method: 0, Usage: 0, UsageIndex: 0 };

/// Вызов, который отдаёт объект через указатель.
pub(crate) fn made<T>(make: impl FnOnce(*mut Option<T>) -> windows::core::Result<()>) -> Result<T, Failure> {
    let mut out = None;
    make(&mut out)?;
    out.ok_or_else(|| Failure::Problem("Direct3D не создал объект".to_owned()))
}

fn color(c: [f32; 4]) -> u32 {
    let byte = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    byte(c[3]) << 24 | byte(c[0]) << 16 | byte(c[1]) << 8 | byte(c[2])
}

/// Устройство Direct3D 9, которое рисует только в память.
pub(crate) fn device() -> Result<IDirect3DDevice9, Failure> {
    // SAFETY: параметры живут до конца вызова.
    unsafe {
        let d3d = Direct3DCreate9(D3D_SDK_VERSION).ok_or_else(|| Failure::Problem("Direct3D 9 не запустился".to_owned()))?;
        let window = GetDesktopWindow();
        // В окно ничего не выводится: устройству просто нужно какое-нибудь.
        let mut present = D3DPRESENT_PARAMETERS {
            BackBufferWidth: 1,
            BackBufferHeight: 1,
            BackBufferFormat: D3DFMT_UNKNOWN,
            BackBufferCount: 1,
            SwapEffect: D3DSWAPEFFECT_DISCARD,
            hDeviceWindow: window,
            Windowed: true.into(),
            ..Default::default()
        };
        let flags = D3DCREATE_HARDWARE_VERTEXPROCESSING | D3DCREATE_FPU_PRESERVE | D3DCREATE_MULTITHREADED | D3DCREATE_NOWINDOWCHANGES;
        // Оверлей записи NVIDIA падает, если устройства создаются сразу в нескольких потоках.
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        made(|out| d3d.CreateDevice(0, D3DDEVTYPE_HAL, window, flags as u32, &mut present, out))
    }
}

// SAFETY для всех блоков ниже: вызываются методы живых COM-объектов одного устройства с указателями на локальные
// данные, живущие до конца вызова; запись в буферы идёт в пределах размера, с которым они созданы.
impl Engine {
    /// Движок со своим сборщиком эффектов, который ничего не хранит на диске.
    pub fn new() -> Result<Self, String> {
        Self::with(Compiler::new(None)?).map_err(|f| f.to_string())
    }

    pub fn with(compiler: Arc<Compiler>) -> Result<Self, Failure> {
        let d3dx = D3dx::load().map_err(Failure::Problem)?;
        unsafe {
            let device = device()?;
            let uv = D3DDECLUSAGE_TEXCOORD;
            let mesh = [
                element(0, 0, D3DDECLTYPE_FLOAT3, D3DDECLUSAGE_POSITION, 0),
                element(0, 12, D3DDECLTYPE_FLOAT3, D3DDECLUSAGE_NORMAL, 0),
                element(0, 24, D3DDECLTYPE_FLOAT2, uv, 0),
                element(0, 32, D3DDECLTYPE_FLOAT4, uv, 1),
                element(1, 0, D3DDECLTYPE_FLOAT4, uv, 2),
                element(1, 16, D3DDECLTYPE_FLOAT4, uv, 3),
                element(1, 32, D3DDECLTYPE_FLOAT4, uv, 4),
                // Номер вершины: `_INDEX` в эффектах.
                element(1, 48, D3DDECLTYPE_FLOAT1, uv, INDEX_SLOT),
                LAST,
            ];
            let quad = [element(0, 0, D3DDECLTYPE_FLOAT4, D3DDECLUSAGE_POSITION, 0), element(0, 16, D3DDECLTYPE_FLOAT2, uv, 0), LAST];
            let line = [element(0, 0, D3DDECLTYPE_FLOAT3, D3DDECLUSAGE_POSITION, 0), element(0, 12, D3DDECLTYPE_FLOAT4, uv, 0), LAST];
            let shadow_texture = made(|out| {
                device.CreateTexture(
                    SHADOW,
                    SHADOW,
                    1,
                    D3DUSAGE_RENDERTARGET as u32,
                    D3DFMT_R32F,
                    D3DPOOL_DEFAULT,
                    out,
                    std::ptr::null_mut(),
                )
            })?;
            let shadow = Target {
                surface: shadow_texture.GetSurfaceLevel(0)?,
                texture: Some(shadow_texture.cast()?),
                faces: Vec::new(),
                deep: None,
                smooth: None,
                mips: false,
                size: (SHADOW, SHADOW),
            };
            let raw = d3dx.effect_from_source(&device, include_str!("basic.fx")).map_err(Failure::Problem)?;
            let surface = depth_surface(&device, (SHADOW, SHADOW), D3DFMT_D24X8, D3DMULTISAMPLE_NONE)?;
            let shadow_depth =
                Target { texture: None, surface, faces: Vec::new(), smooth: None, deep: None, mips: false, size: (SHADOW, SHADOW) };
            let engine = Self {
                compiler,
                check: Check::Any,
                mesh_layout: device.CreateVertexDeclaration(mesh.as_ptr())?,
                quad_layout: device.CreateVertexDeclaration(quad.as_ptr())?,
                basic: understand(&d3dx, &device, raw, Path::new("basic.fx"), None, Check::Any),
                line_layout: device.CreateVertexDeclaration(line.as_ptr())?,
                meshes: HashMap::new(),
                cloths: HashMap::new(),
                white: upload(&device, 1, 1, &[[255u8; 4]])?,
                main: None,
                depths: RefCell::default(),
                shared: RefCell::default(),
                shot: None,
                shadow,
                shadow_depth,
                place: RefCell::default(),
                moved: Cell::new(false),
                smooth: Cell::new(true),
                lit: Cell::new([Vec3::ONE, Vec3::ZERO, Vec3::ONE]),
                cleared: Cell::new([0.0; 4]),
                drawn: RefCell::default(),
                d3dx,
                device,
            };
            Ok(engine)
        }
    }

    /// Прочитать и собрать эффект. Текст ошибки — от компилятора, со строкой и столбцом.
    pub fn load(&self, path: &Path) -> Result<Rc<Effect>, String> {
        let raw = open(&self.d3dx, &self.device, &self.compiler, path, self.check)?;
        Ok(Rc::new(understand(&self.d3dx, &self.device, raw, path, Some(&self.compiler), self.check)))
    }

    /// Код собранного эффекта словами.
    pub fn disassemble(&self, effect: &Effect) -> Option<String> {
        self.d3dx.disassemble(&effect.raw)
    }

    /// Забыть общие картинки эффектов: их создадут заново.
    pub fn forget_shared(&mut self) {
        self.shared.borrow_mut().clear();
        self.depths.borrow_mut().clear();
    }

    /// Задать сетку объекта. `more` — развёртки со второй по четвёртую, по одной записи на вершину.
    pub fn set_geometry(&mut self, id: u32, vertices: &[MeshVertex], more: &[MoreUv], indices: &[u32]) -> Result<(), Failure> {
        let mesh = self.meshes.entry(id).or_default();
        mesh.geometry = None;
        mesh.index_copy = indices.to_vec();
        if vertices.is_empty() || indices.is_empty() {
            return Ok(());
        }
        let size = size_of_val(vertices) as u32;
        let extra = (vertices.len() * size_of::<MoreVertex>()) as u32;
        let none = std::ptr::null_mut;
        unsafe {
            let still = D3DUSAGE_WRITEONLY as u32;
            // Каждую позу эффекты рисуют много раз. Буфер, который меняют с флагом DYNAMIC, лежит в обычной памяти,
            // и видеокарта тянула бы вершины через шину в каждом проходе; управляемый переписывается к ней один раз.
            let buffer = |size| made(|out| self.device.CreateVertexBuffer(size, still, 0, D3DPOOL_MANAGED, out, none()));
            let geometry = Geometry {
                vertices: buffer(size)?,
                edges: buffer(size)?,
                more: buffer(extra)?,
                indices: made(|out| {
                    let usage = D3DUSAGE_WRITEONLY as u32;
                    self.device.CreateIndexBuffer(size_of_val(indices) as u32, usage, D3DFMT_INDEX32, D3DPOOL_DEFAULT, out, none())
                })?,
                vertex_count: vertices.len() as u32,
                index_count: indices.len() as u32,
            };
            let padded: Vec<MoreVertex> =
                (0..vertices.len()).map(|i| MoreVertex { uv: more.get(i).copied().unwrap_or_default(), index: i as f32 }).collect();
            fill(&geometry.more, &padded, 0)?;
            let mut at = std::ptr::null_mut();
            geometry.indices.Lock(0, 0, &mut at, 0)?;
            std::ptr::copy_nonoverlapping(indices.as_ptr(), at.cast(), indices.len());
            geometry.indices.Unlock()?;
            mesh.geometry = Some(geometry);
        }
        self.pose(id, vertices)
    }

    /// Записать вершины в новой позе.
    pub fn pose(&mut self, id: u32, vertices: &[MeshVertex]) -> Result<(), Failure> {
        let mesh = self.meshes.entry(id).or_default();
        mesh.posed.clear();
        mesh.posed.extend_from_slice(vertices);
        match &mesh.geometry {
            Some(g) if g.vertex_count as usize == vertices.len() => Ok(fill(&g.vertices, vertices, 0)?),
            _ => Ok(()),
        }
    }

    /// Материалы с границами в том же списке граней.
    pub fn set_materials(&mut self, id: u32, materials: &[MaterialDesc]) {
        self.meshes.entry(id).or_default().materials = materials.to_vec();
    }

    pub fn has_texture(&self, id: u32, key: TextureKey) -> bool {
        self.meshes.get(&id).is_some_and(|m| m.textures.contains_key(&key))
    }

    /// Каких сеток больше нет в сцене.
    pub fn keep(&mut self, wanted: impl Fn(u32) -> bool) {
        self.meshes.retain(|id, _| wanted(*id));
    }

    pub fn set_texture(&mut self, id: u32, key: TextureKey, image: &TextureImage) -> Result<(), Failure> {
        let texture = upload(&self.device, image.width, image.height, &image.mips)?;
        // Цвет тени toon — его нижний край.
        let last = image.mips.first().and_then(|m| m.get(m.len().saturating_sub(image.width as usize * 4)..));
        let toon = last.and_then(|row| row.get(..3)).map_or([1.0; 3], |c| [c[0], c[1], c[2]].map(|b| f32::from(b) / 255.0));
        self.meshes.entry(id).or_default().textures.insert(key, (texture, toon));
        Ok(())
    }

    /// Запомнить середину нарисованного кадра. Копия не покидает видеокарту: через обычную память она стоила бы
    /// дороже самого кадра.
    pub fn keep_shot(&mut self, width: u32) -> Result<(), Failure> {
        let Some(main) = &self.main else { return Ok(()) };
        let size = (width.clamp(1, main.size.0), main.size.1);
        if self.shot.as_ref().is_none_or(|s| s.1 != size) {
            let none = std::ptr::null_mut();
            let usage = D3DUSAGE_RENDERTARGET as u32;
            // Без прозрачности: эффекты оставляют в кадре свою.
            let texture =
                made(|out| unsafe { self.device.CreateTexture(size.0, size.1, 1, usage, D3DFMT_X8R8G8B8, D3DPOOL_DEFAULT, out, none) })?;
            self.shot = Some((texture, size));
        }
        let Some((texture, _)) = &self.shot else { return Ok(()) };
        let left = ((main.size.0 - size.0) / 2) as i32;
        let part = RECT { left, top: 0, right: left + size.0 as i32, bottom: size.1 as i32 };
        // SAFETY: обе поверхности живы, а кусок не выходит за кадр.
        unsafe {
            let to = texture.GetSurfaceLevel(0)?;
            self.device.StretchRect(&main.color.surface, &part, &to, std::ptr::null(), D3DTEXF_NONE)?;
        }
        Ok(())
    }

    /// Дать фигуре текстуру с запомненным кадром.
    pub fn show_shot(&mut self, id: u32, key: TextureKey) {
        if let Some((texture, _)) = &self.shot {
            self.meshes.entry(id).or_default().textures.insert(key, (texture.clone(), [1.0; 3]));
        }
    }

    /// Картинка позади сцены: точки RGBA. Без точек место освобождается.
    pub fn set_cloth(&mut self, slot: usize, size: (u32, u32), pixels: &[u8]) -> Result<(), Failure> {
        if pixels.is_empty() {
            self.cloths.remove(&slot);
        } else {
            self.cloths.insert(slot, upload(&self.device, size.0, size.1, &[pixels])?);
        }
        Ok(())
    }

    /// Нарисовать кадр: точки BGRA, строка за строкой. При `frame.late` отдаётся предыдущий, уже готовый:
    /// процессор не ждёт видеокарту, и они работают одновременно.
    pub fn render(&mut self, frame: &Frame) -> Result<Vec<u8>, Failure> {
        unsafe { self.device.TestCooperativeLevel()? };
        let size = (frame.width.clamp(1, 8192), frame.height.clamp(1, 8192));
        // Один и тот же эффект может стоять на многих материалах, а кадровые значения ему нужны один раз.
        let mut used: Vec<(usize, Rc<Effect>)> = Vec::new();
        for (i, object) in frame.objects.iter().enumerate().filter(|(_, o)| o.shown) {
            for effect in object.scene.iter().filter(|_| !object.away).chain(object.paint.effects()) {
                if !used.iter().any(|(_, e)| Rc::ptr_eq(e, effect)) {
                    used.push((i, effect.clone()));
                }
            }
        }
        self.smooth.set(frame.smooth);
        if self.main.as_ref().is_none_or(|m| m.size != size || m.smooth != frame.smooth) {
            self.main = None;
            self.main = Some(self.targets(size, frame.smooth)?);
        }
        if frame.edges {
            for object in frame.objects.iter().filter(|o| o.shown) {
                self.write_edges(frame, object)?;
            }
        }
        let Some(main) = &self.main else { return Err(Failure::Lost) };
        let sun = frame.shadow.unwrap_or_else(|| Sun::around(frame.light_direction, Vec3::ZERO, 50.0));
        let (light_view, light_projection) = (sun.view, sun.projection);
        let scene = Scene { world: Mat4::IDENTITY, view: frame.lens.view, projection: frame.lens.projection, light_view, light_projection };

        unsafe { self.device.BeginScene()? };
        let result = self.draw_frame(main, frame, &used, &scene).and_then(|()| self.settle());
        unsafe { self.device.EndScene()? };
        *self.place.borrow_mut() = None;
        self.drawn.borrow_mut().clear();
        result?;

        unsafe {
            let previous = main.sent.get();
            let now = previous.map_or(0, |i| 1 - i);
            self.device.GetRenderTargetData(&main.color.surface, &main.memory[now])?;
            main.sent.set(Some(now));
            let memory = &main.memory[previous.filter(|_| frame.late).unwrap_or(now)];
            read(memory, size, 4)
        }
    }

    fn targets(&self, size: (u32, u32), smooth: bool) -> Result<Main, Failure> {
        let target = |samples| color_surface(&self.device, size, D3DFMT_A8R8G8B8, samples);
        let color = Target {
            texture: None,
            surface: target(D3DMULTISAMPLE_NONE)?,
            faces: Vec::new(),
            smooth: smooth.then(|| target(D3DMULTISAMPLE_4_SAMPLES).ok()).flatten(),
            deep: None,
            mips: false,
            size,
        };
        Ok(Main {
            size,
            smooth,
            color,
            depth: self.make_depth(size, D3DFMT_D24S8)?,
            memory: [memory_surface(&self.device, size, D3DFMT_A8R8G8B8)?, memory_surface(&self.device, size, D3DFMT_A8R8G8B8)?],
            sent: Cell::new(None),
        })
    }

    fn make_depth(&self, size: (u32, u32), format: D3DFORMAT) -> Result<Target, Failure> {
        let surface = depth_surface(&self.device, size, format, D3DMULTISAMPLE_NONE)?;
        Ok(Target { texture: None, surface, faces: Vec::new(), smooth: None, deep: Some((format, Rc::default())), mips: false, size })
    }

    /// Контур MMD — оболочка, раздутая на постоянную толщину в точках экрана.
    fn write_edges(&self, frame: &Frame, object: &Object) -> Result<(), Failure> {
        let Some(mesh) = self.meshes.get(&object.mesh) else { return Ok(()) };
        let Some(geometry) = &mesh.geometry else { return Ok(()) };
        if !mesh.materials.iter().any(|m| m.edge) {
            return Ok(());
        }
        let mut thickness = vec![0f32; mesh.posed.len()];
        for m in mesh.materials.iter().filter(|m| m.edge) {
            let range = m.index_start as usize..(m.index_start + m.index_count) as usize;
            for i in mesh.index_copy.get(range).into_iter().flatten() {
                if let Some(t) = thickness.get_mut(*i as usize) {
                    *t = m.edge_size;
                }
            }
        }
        let away = frame.lens.view_projection().row(3);
        let pixels = (frame.height as f32 / 900.0).max(1.0) * frame.edge_scale;
        let per_pixel = 2.0 / (frame.lens.projection.y_axis.y * frame.height.max(1) as f32) * pixels;
        let grown: Vec<MeshVertex> = mesh
            .posed
            .par_iter()
            .zip(&thickness)
            .with_min_len(2048)
            .map(|(v, t)| {
                let at = Vec3::from(v.position);
                let away = away.dot(at.extend(1.0)).max(0.0);
                MeshVertex { position: (at + Vec3::from(v.normal) * (t * v.edge_scale * away * per_pixel)).into(), ..*v }
            })
            .collect();
        if grown.len() == geometry.vertex_count as usize {
            fill(&geometry.edges, &grown, 0)?;
        }
        Ok(())
    }

    fn draw_frame(&self, main: &Main, frame: &Frame, used: &[(usize, Rc<Effect>)], scene: &Scene) -> Result<(), Failure> {
        let [r, g, b] = frame.background;
        self.cleared.set([r, g, b, 0.0]);
        self.usual_states()?;
        self.hollow(false)?;
        self.set_frame(&self.basic, frame, scene)?;
        // Сначала цели с описанием, потом ссылки на них: эффекты стоят в любом порядке.
        for (_, effect) in used {
            self.prepare_targets(effect, main.size)?;
        }
        for (_, effect) in used {
            self.prepare_links(effect, main.size)?;
            self.set_frame(effect, frame, scene)?;
        }
        let look = |o: &Object| Look { paint: o.paint.clone(), hidden: o.masked.to_vec() };
        let looks: Vec<Option<Look>> = frame.objects.iter().map(|o| (o.shown && o.scene.is_none() && !o.away).then(|| look(o))).collect();
        if frame.shadow.is_some() {
            self.hollow(frame.wireframe)?;
            self.draw_shadow_map(frame, &looks, scene)?;
            self.hollow(false)?;
        }
        for (owner, effect) in used {
            for plan in effect.plans.iter().filter(|p| p.offscreen.is_some()) {
                self.draw_aside(frame, *owner, effect, plan, scene)?;
            }
        }
        self.aim(&main.color, &main.depth);
        self.clear(D3DCLEAR_TARGET | D3DCLEAR_ZBUFFER, self.cleared.get(), 1.0)?;
        let of = |order: Order| -> Vec<(usize, &Rc<Effect>)> {
            let all = frame.objects.iter().enumerate().filter(|(_, o)| o.shown && !o.away);
            all.filter_map(|(i, o)| Some((i, o.scene.as_ref().filter(|e| e.order == order)?))).collect()
        };
        let (first, after) = (of(Order::Before), of(Order::After));
        self.draw_stage(&after, &first, frame, &looks, scene)
    }

    /// Сторонний кадр эффекта: в нём объекты рисуют другие эффекты.
    fn draw_aside(&self, frame: &Frame, owner: usize, effect: &Rc<Effect>, plan: &fx::TargetPlan, scene: &Scene) -> Result<(), Failure> {
        let Some(aside) = &plan.offscreen else { return Ok(()) };
        let name = &plan.parameter.name;
        let Some(target) = effect.targets.borrow().get(name).cloned() else { return Ok(()) };
        let mut looks = Vec::with_capacity(frame.objects.len());
        for (i, object) in frame.objects.iter().enumerate() {
            if !object.shown || object.scene.is_some() {
                looks.push(None);
                continue;
            }
            let own = object.paint.effects().iter().any(|e| Rc::ptr_eq(e, effect));
            let paint = match aside.pick(object.name, own) {
                fx::Ruled::Hidden => None,
                fx::Ruled::With(paint) => Some(paint),
                // О том, что объект принёс с собой, знает программа: без её слова это его нынешний вид.
                fx::Ruled::Main => Some(object.paint.clone()),
            };
            let ruled = || paint.map(|paint| Look { paint, hidden: Vec::new() });
            let look = (frame.aside)(owner, name, i).unwrap_or_else(ruled);
            for inner in look.iter().flat_map(|l| l.paint.effects()) {
                self.prepare_targets(inner, target.size)?;
                self.prepare_links(inner, target.size)?;
                self.set_frame(inner, frame, scene)?;
            }
            looks.push(look);
        }
        let known = self.depths.borrow().get(&target.size).cloned();
        let depth = match known {
            Some(depth) => depth,
            None => self.make_depth(target.size, D3DFMT_D24S8)?,
        };
        self.depths.borrow_mut().insert(target.size, depth.clone());
        self.aim(&target, &depth);
        self.clear(D3DCLEAR_TARGET | D3DCLEAR_ZBUFFER, aside.clear, aside.depth)?;
        self.draw_objects(frame, Some(owner), &looks, scene)
    }

    /// Последний эффект списка обрабатывает то, что нарисовали предыдущие.
    fn draw_stage(
        &self,
        after: &[(usize, &Rc<Effect>)],
        first: &[(usize, &Rc<Effect>)],
        frame: &Frame,
        looks: &[Option<Look>],
        scene: &Scene,
    ) -> Result<(), Failure> {
        let Some(((owner, effect), inner)) = after.split_last() else {
            self.draw_cloths(frame)?;
            for (owner, effect) in first {
                self.run_scene(frame, *owner, effect, scene, &|| Ok(()))?;
            }
            self.draw_lines(frame, scene)?;
            self.hollow(frame.wireframe)?;
            self.draw_objects(frame, None, looks, scene)?;
            return self.hollow(false);
        };
        self.run_scene(frame, *owner, effect, scene, &|| self.draw_stage(inner, first, frame, looks, scene))
    }

    fn run_scene(
        &self,
        frame: &Frame,
        owner: usize,
        effect: &Effect,
        scene: &Scene,
        external: &dyn Fn() -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let Some(technique) = effect.techniques.iter().find(|t| self.check.passes(t)) else { return external() };
        let object = &frame.objects[owner];
        // Проходы на весь экран видят цвет первого материала: через него эффекты узнают «Tr» аксессуара.
        let ready = || {
            self.set_object(effect, frame, owner, None, &Scene { world: object.world, ..*scene });
            match self.meshes.get(&object.mesh).filter(|m| !m.materials.is_empty()) {
                Some(mesh) => self.set_material(effect, mesh, object, 0),
                None => Ok(()),
            }
        };
        ready()?;
        let outside = || {
            external()?;
            ready()
        };
        self.run(effect, technique, &outside, &|_| {
            let Some(mesh) = self.meshes.get(&object.mesh) else { return Ok(()) };
            for i in mesh.shown(object, &[]) {
                self.set_material(effect, mesh, object, i)?;
                self.draw_mesh(mesh, i, false)?;
            }
            Ok(())
        })
    }

    fn usual_states(&self) -> Result<(), Failure> {
        let states = [
            (D3DRS_ZENABLE, 1),
            (D3DRS_ZWRITEENABLE, 1),
            (D3DRS_ZFUNC, D3DCMP_LESSEQUAL.0 as u32),
            (D3DRS_ALPHABLENDENABLE, 1),
            (D3DRS_SRCBLEND, D3DBLEND_SRCALPHA.0 as u32),
            (D3DRS_DESTBLEND, D3DBLEND_INVSRCALPHA.0 as u32),
            // Прозрачные точки не пишут глубину: иначе они заслоняли бы то, что за ними.
            (D3DRS_ALPHATESTENABLE, 1),
            (D3DRS_ALPHAREF, 1),
            (D3DRS_ALPHAFUNC, D3DCMP_GREATEREQUAL.0 as u32),
            (D3DRS_CULLMODE, D3DCULL_CCW.0 as u32),
            (D3DRS_LIGHTING, 0),
            (D3DRS_STENCILENABLE, 0),
            (D3DRS_DEPTHBIAS, 0),
        ];
        states.into_iter().try_for_each(|(state, value)| self.state(state, value))
    }

    fn state(&self, state: D3DRENDERSTATETYPE, value: u32) -> Result<(), Failure> {
        unsafe { self.device.SetRenderState(state, value)? };
        Ok(())
    }

    /// Рисовать грани одними рёбрами или снова с заливкой.
    fn hollow(&self, hollow: bool) -> Result<(), Failure> {
        let mode = if hollow { D3DFILL_WIREFRAME } else { D3DFILL_SOLID };
        self.state(D3DRS_FILLMODE, mode.0 as u32)
    }

    fn cull(&self, mode: D3DCULL) -> Result<(), Failure> {
        self.state(D3DRS_CULLMODE, mode.0 as u32)
    }

    fn clear(&self, what: i32, with: [f32; 4], depth: f32) -> Result<(), Failure> {
        self.bind()?;
        unsafe { self.device.Clear(0, std::ptr::null(), what as u32, color(with), depth, 0)? };
        Ok(())
    }

    /// Рисовать теперь сюда. Эту цель сценарии называют пустым именем.
    fn aim(&self, target: &Target, depth: &Target) {
        *self.place.borrow_mut() = Some(Place { colors: [Some(target.clone()), None, None, None], depth: depth.clone() });
        self.moved.set(true);
    }

    fn turn(&self, change: impl FnOnce(&mut Place)) {
        if let Some(place) = self.place.borrow_mut().as_mut() {
            change(place);
            self.moved.set(true);
        }
    }

    /// Сообщить устройству, куда рисовать. Сглаживание у всех целей и глубины должно быть одинаковым.
    fn bind(&self) -> Result<(), Failure> {
        if !self.moved.replace(false) {
            return Ok(());
        }
        self.settle()?;
        let place = self.place.borrow();
        let Some(Place { colors, depth }) = place.as_ref() else { return Ok(()) };
        // Сглаженная глубина вчетверо тяжелее обычной, а нужна немногим целям: создаётся, когда до неё дошло дело.
        let wanted = self.smooth.get() && colors.iter().flatten().all(|c| c.smooth.is_some());
        let smooth = depth.deep.as_ref().filter(|_| wanted).and_then(|(format, made)| {
            made.get_or_init(|| depth_surface(&self.device, depth.size, *format, D3DMULTISAMPLE_4_SAMPLES).ok()).as_ref()
        });
        unsafe {
            for i in 1..4 {
                self.device.SetRenderTarget(i, None)?;
            }
            // Глубина снимается первой: старая может не подойти к новой цели по размеру.
            self.device.SetDepthStencilSurface(None)?;
            for (i, color) in colors.iter().enumerate() {
                let Some(color) = color else { continue };
                let surface = color.smooth.as_ref().filter(|_| smooth.is_some()).unwrap_or(&color.surface);
                self.device.SetRenderTarget(i as u32, surface)?;
            }
            self.device.SetDepthStencilSurface(smooth.unwrap_or(&depth.surface))?;
        }
        let pair = |c: &Target| Target { smooth: c.smooth.clone().filter(|_| smooth.is_some()), ..c.clone() };
        self.drawn.borrow_mut().extend(colors.iter().flatten().map(pair));
        Ok(())
    }

    /// Свести нарисованное со сглаживанием в обычные картинки.
    fn settle(&self) -> Result<(), Failure> {
        for target in self.drawn.borrow_mut().drain(..) {
            if let Some(smooth) = &target.smooth {
                unsafe { self.device.StretchRect(smooth, std::ptr::null(), &target.surface, std::ptr::null(), D3DTEXF_NONE)? };
            }
            if let Some(texture) = target.texture.as_ref().filter(|_| target.mips) {
                unsafe { texture.GenerateMipSubLevels() };
            }
        }
        Ok(())
    }

    fn draw_shadow_map(&self, frame: &Frame, looks: &[Option<Look>], scene: &Scene) -> Result<(), Failure> {
        self.aim(&self.shadow, &self.shadow_depth);
        self.clear(D3DCLEAR_TARGET | D3DCLEAR_ZBUFFER, [1.0; 4], 1.0)?;
        self.cull(D3DCULL_NONE)?;
        for (i, object) in frame.objects.iter().enumerate().filter(|(_, o)| o.cast_shadow) {
            let (Some(Look { paint, hidden }), Some(mesh)) = (&looks[i], self.meshes.get(&object.mesh)) else { continue };
            self.set_objects(paint, frame, i, None, &Scene { world: object.world, ..*scene });
            for m in mesh.shown(object, hidden) {
                if mesh.materials[m].cast_shadow {
                    self.draw_part(object, mesh, paint, m, Stage::Depth)?;
                }
            }
        }
        self.cull(D3DCULL_CCW)
    }

    /// Всё, что стоит в сцене, по порядку. Тень на полу ложится между объектами.
    fn draw_objects(&self, frame: &Frame, owner: Option<usize>, looks: &[Option<Look>], scene: &Scene) -> Result<(), Failure> {
        self.usual_states()?;
        let split = frame.before_ground.min(looks.len());
        for (i, look) in looks.iter().enumerate().take(split) {
            self.draw_object(frame, i, owner, look.as_ref(), scene)?;
        }
        self.draw_ground(frame, owner, looks, scene)?;
        // Контуры ложатся после поверхностей всех моделей, но до аксессуаров, которые рисуются последними.
        let models = frame.objects.iter().rposition(|o| !o.accessory).map_or(split, |last| split.max(last + 1));
        for (i, look) in looks.iter().enumerate().take(models).skip(split) {
            self.draw_object(frame, i, owner, look.as_ref(), scene)?;
        }
        for (i, look) in looks.iter().enumerate().take(models) {
            self.draw_edges(frame, i, owner, look.as_ref(), scene)?;
        }
        for (i, look) in looks.iter().enumerate().skip(models) {
            self.draw_object(frame, i, owner, look.as_ref(), scene)?;
            self.draw_edges(frame, i, owner, look.as_ref(), scene)?;
        }
        Ok(())
    }

    fn draw_ground(&self, frame: &Frame, owner: Option<usize>, looks: &[Option<Look>], scene: &Scene) -> Result<(), Failure> {
        let direction = frame.light_direction.normalize_or(Vec3::NEG_Y);
        if frame.ground_shadow.is_none() || direction.y >= 0.0 {
            return Ok(());
        }
        let slope = Vec4::new(-direction.x / direction.y, 0.0, -direction.z / direction.y, 0.0);
        let flat = Mat4::from_cols(Vec4::X, slope, Vec4::Z, Vec4::W);
        // Каждая точка пола темнеет один раз: трафарет отмечает закрашенное. У чужой глубины его может не быть.
        let _ = unsafe { self.device.Clear(0, std::ptr::null(), D3DCLEAR_STENCIL as u32, 0, 1.0, 0) };
        let states = [
            (D3DRS_STENCILENABLE, 1),
            (D3DRS_STENCILREF, 0),
            (D3DRS_STENCILMASK, 0xFF),
            (D3DRS_STENCILWRITEMASK, 0xFF),
            (D3DRS_STENCILFUNC, D3DCMP_EQUAL.0 as u32),
            (D3DRS_STENCILPASS, D3DSTENCILOP_INCRSAT.0 as u32),
            (D3DRS_STENCILFAIL, D3DSTENCILOP_KEEP.0 as u32),
            (D3DRS_STENCILZFAIL, D3DSTENCILOP_KEEP.0 as u32),
            (D3DRS_DEPTHBIAS, (-2e-6f32).to_bits()),
            (D3DRS_CULLMODE, D3DCULL_NONE.0 as u32),
        ];
        states.into_iter().try_for_each(|(state, value)| self.state(state, value))?;
        for (i, object) in frame.objects.iter().enumerate().filter(|(_, o)| o.ground_shadow) {
            let (Some(Look { paint, hidden }), Some(mesh)) = (&looks[i], self.meshes.get(&object.mesh)) else { continue };
            self.set_objects(paint, frame, i, owner, &Scene { world: flat * object.world, ..*scene });
            for m in mesh.shown(object, hidden) {
                if mesh.materials[m].ground_shadow {
                    self.draw_part(object, mesh, paint, m, Stage::GroundShadow)?;
                }
            }
        }
        self.usual_states()
    }

    /// Поверхность объекта.
    fn draw_object(&self, frame: &Frame, i: usize, owner: Option<usize>, look: Option<&Look>, scene: &Scene) -> Result<(), Failure> {
        let object = &frame.objects[i];
        let (Some(Look { paint, hidden }), Some(mesh)) = (look, self.meshes.get(&object.mesh)) else { return Ok(()) };
        self.set_objects(paint, frame, i, owner, &Scene { world: object.world, ..*scene });
        let mix = if object.additive { D3DBLEND_ONE } else { D3DBLEND_INVSRCALPHA };
        self.state(D3DRS_DESTBLEND, mix.0 as u32)?;
        for m in mesh.shown(object, hidden) {
            let material = &mesh.materials[m];
            self.cull(if material.double_sided { D3DCULL_NONE } else { D3DCULL_CCW })?;
            let shadowed = frame.shadow.is_some() && material.shaded;
            self.draw_part(object, mesh, paint, m, if shadowed { Stage::ObjectShadowed } else { Stage::Object })?;
        }
        self.state(D3DRS_DESTBLEND, D3DBLEND_INVSRCALPHA.0 as u32)?;
        self.cull(D3DCULL_CCW)
    }

    /// Контур объекта. У тех, чей цвет складывается, MMD его не рисует.
    fn draw_edges(&self, frame: &Frame, i: usize, owner: Option<usize>, look: Option<&Look>, scene: &Scene) -> Result<(), Failure> {
        let object = &frame.objects[i];
        let (Some(Look { paint, hidden }), Some(mesh)) = (look, self.meshes.get(&object.mesh)) else { return Ok(()) };
        if !frame.edges || object.additive || !mesh.materials.iter().any(|m| m.edge) {
            return Ok(());
        }
        self.set_objects(paint, frame, i, owner, &Scene { world: object.world, ..*scene });
        self.cull(D3DCULL_CW)?;
        for m in mesh.shown(object, hidden).iter().filter(|m| mesh.materials[**m].edge) {
            let own = paint.of(*m).and_then(|e| e.techniques.iter().find(|t| t.stage == Stage::Edge && t.covers(*m)));
            let paint = match (frame.edge_source, own) {
                (EdgeSource::Mme, _) => paint,
                (EdgeSource::Effect, None) => continue,
                (EdgeSource::Effect, Some(_)) => paint,
                // Пустая техника контура значит «контура нет».
                (EdgeSource::Usual, Some(own)) if own.passes.is_empty() => continue,
                (EdgeSource::Usual, _) => &Paint::Plain,
            };
            self.draw_part(object, mesh, paint, *m, Stage::Edge)?;
        }
        self.cull(D3DCULL_CCW)
    }

    fn set_objects(&self, paint: &Paint, frame: &Frame, object: usize, owner: Option<usize>, scene: &Scene) {
        self.set_object(&self.basic, frame, object, owner, scene);
        paint.effects().iter().for_each(|e| self.set_object(e, frame, object, owner, scene));
    }

    /// Один материал: техникой его эффекта, а если подходящей нет — как в MMD.
    fn draw_part(&self, object: &Object, mesh: &Mesh, paint: &Paint, index: usize, stage: Stage) -> Result<(), Failure> {
        let m = &mesh.materials[index];
        let own = paint.of(index).map(Rc::as_ref);
        let fits = |wanted: Option<bool>, present: bool| wanted.is_none_or(|w| w == present);
        let suitable = |t: &&Technique| {
            t.stage == stage
                && t.covers(index)
                && fits(t.texture, mesh.texture(m.texture).is_some())
                && fits(t.sphere, mesh.texture(m.sphere).is_some())
                && fits(t.toon, !object.accessory)
        };
        let found = own.and_then(|e| Some((e, e.techniques.iter().find(|t| suitable(t) && self.check.passes(t))?)));
        let Some((effect, technique)) = found.or_else(|| Some((&self.basic, self.basic.techniques.iter().find(suitable)?))) else {
            return Ok(());
        };
        self.set_material(effect, mesh, object, index)?;
        // Толщину, которую эффект считает сам, нельзя добавить дважды.
        let grown = stage == Stage::Edge && !effect.sizes_edges();
        // Карта теней MMD лежит в первой ячейке: многие эффекты берут её оттуда. Класть её надо до прохода:
        // если первая ячейка нужна самому эффекту, в ней должна оказаться его картинка.
        let map = self.shadow.texture.as_ref().filter(|_| stage == Stage::ObjectShadowed);
        unsafe { self.device.SetTexture(0, map)? };
        self.run(effect, technique, &|| Ok(()), &|_| self.draw_mesh(mesh, index, grown))?;
        unsafe { self.device.SetTexture(0, None)? };
        Ok(())
    }

    /// Грани одного материала с теми состояниями, что уже поставлены.
    fn draw_mesh(&self, mesh: &Mesh, material: usize, grown: bool) -> Result<(), Failure> {
        let (Some(geometry), m) = (&mesh.geometry, &mesh.materials[material]) else { return Ok(()) };
        let count = m.index_count.min(geometry.index_count.saturating_sub(m.index_start)) / 3;
        if count == 0 {
            return Ok(());
        }
        unsafe {
            self.device.SetVertexDeclaration(&self.mesh_layout)?;
            self.device.SetStreamSource(0, if grown { &geometry.edges } else { &geometry.vertices }, 0, size_of::<MeshVertex>() as u32)?;
            self.device.SetStreamSource(1, &geometry.more, 0, size_of::<MoreVertex>() as u32)?;
            self.device.SetIndices(&geometry.indices)?;
            Ok(self.device.DrawIndexedPrimitive(D3DPT_TRIANGLELIST, 0, 0, geometry.vertex_count, m.index_start, count)?)
        }
    }

    /// Подложка: картинки позади сцены.
    fn draw_cloths(&self, frame: &Frame) -> Result<(), Failure> {
        let (Some(technique), Some(picture)) =
            (self.basic.techniques.iter().find(|t| t.name == "Cloth"), self.basic.raw.parameter("ClothPicture"))
        else {
            return Ok(());
        };
        for cloth in frame.cloths {
            let Some(texture) = self.cloths.get(&cloth.slot) else { continue };
            self.basic.raw.set_texture(&picture, Some(&base(texture)?));
            // Середина точки в Direct3D 9 сдвинута на половину.
            let x = |x: f32| (cloth.at[0] + cloth.size[0] * x - 0.5) / frame.width as f32 * 2.0 - 1.0;
            let y = |y: f32| 1.0 - (cloth.at[1] + cloth.size[1] * y - 0.5) / frame.height as f32 * 2.0;
            let corner = |u: f32, v: f32| [x(u), y(v), 0.0, 1.0, u, v];
            let quad = [corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0)];
            self.run(&self.basic, technique, &|| Ok(()), &|_| self.draw_corners(&quad))?;
        }
        Ok(())
    }

    fn draw_lines(&self, frame: &Frame, scene: &Scene) -> Result<(), Failure> {
        let Some(technique) = self.basic.techniques.iter().find(|t| t.name == "Lines") else { return Ok(()) };
        if frame.lines.len() < 2 {
            return Ok(());
        }
        self.set_matrices(&self.basic, scene);
        self.run(&self.basic, technique, &|| Ok(()), &|_| unsafe {
            self.device.SetVertexDeclaration(&self.line_layout)?;
            let size = size_of::<LineVertex>() as u32;
            // Невидимый пол MMD: сверху он закрывает всё, что ниже сетки.
            if frame.lens.eye.y > 0.0 {
                let floor = pmx_render::floor_corners();
                self.state(D3DRS_COLORWRITEENABLE, 0)?;
                self.state(D3DRS_ALPHATESTENABLE, 0)?;
                self.cull(D3DCULL_NONE)?;
                self.device.DrawPrimitiveUP(D3DPT_TRIANGLELIST, 2, floor.as_ptr().cast(), size)?;
                self.cull(D3DCULL_CCW)?;
                self.state(D3DRS_ALPHATESTENABLE, 1)?;
                self.state(D3DRS_COLORWRITEENABLE, 15)?;
            }
            let count = frame.lines.len() as u32 / 2;
            Ok(self.device.DrawPrimitiveUP(D3DPT_LINELIST, count, frame.lines.as_ptr().cast(), size)?)
        })
    }

    /// Выполнить технику: по сценарию или просто все проходы подряд.
    fn run(
        &self,
        effect: &Effect,
        technique: &Technique,
        external: &dyn Fn() -> Result<(), Failure>,
        geometry: &dyn Fn(usize) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let draw = |i: usize, buffer: bool| {
            self.bind()?;
            let mut result = Ok(());
            effect.raw.with_pass(technique.handle, i, || result = if buffer { self.draw_quad() } else { geometry(i) });
            result
        };
        let plain = technique.script.is_empty();
        if plain && technique.passes.iter().all(|p| p.script.is_none()) {
            return (0..technique.passes.len()).try_for_each(|i| draw(i, false));
        }
        let Some(home) = self.place.borrow().clone() else { return Ok(()) };
        let course = Course { effect, home, color: Cell::new(self.cleared.get()), depth: Cell::new(1.0) };
        // Проход начинается на самом рисовании, а остальные его команды выполняются до и после.
        let pass = |i: usize| match &technique.passes[i].script {
            None => draw(i, false),
            Some(script) => self.follow(script, &course, &|step| match step {
                Step::Draw { buffer } => draw(i, *buffer),
                _ => Ok(()),
            }),
        };
        if plain {
            (0..technique.passes.len()).try_for_each(pass)?;
        } else {
            self.follow(&technique.script, &course, &|step| match step {
                Step::External => {
                    external()?;
                    self.usual_states()
                }
                Step::Pass(name) => technique.passes.iter().position(|p| p.name == *name).map_or(Ok(()), pass),
                _ => Ok(()),
            })?;
        }
        self.turn(|p| *p = course.home);
        Ok(())
    }

    /// Выполнить команды сценария. Те, что есть только у техники или только у прохода, выполняет `own`.
    fn follow(&self, script: &[Step], course: &Course, own: &dyn Fn(&Step) -> Result<(), Failure>) -> Result<(), Failure> {
        let Course { effect, home, .. } = course;
        let number = |name: &str| effect.raw.parameter(name).map(|p| effect.raw.numbers(&p)).unwrap_or_default();
        let spot = |spot: &Option<fx::Spot>| {
            let spot = spot.as_ref()?;
            effect.targets.borrow().get(&spot.name)?.at(spot.face)
        };
        let mut loops: Vec<(usize, usize, usize)> = Vec::new();
        let mut at = 0;
        while let Some(step) = script.get(at) {
            at += 1;
            match step {
                Step::Target(slot, name) => {
                    let target = spot(name);
                    let target = target.or_else(|| home.colors[*slot].clone());
                    self.turn(|p| p.colors[*slot] = target);
                }
                Step::Depth(name) => {
                    let depth = spot(name);
                    self.turn(|p| p.depth = depth.unwrap_or_else(|| home.depth.clone()));
                }
                Step::ClearColorFrom(name) => {
                    if let Some(c) = number(name).get(..4).and_then(|c| c.try_into().ok()) {
                        course.color.set(c);
                    }
                }
                Step::ClearDepthFrom(name) => course.depth.set(number(name).first().copied().unwrap_or(1.0)),
                Step::ClearColor => self.clear(D3DCLEAR_TARGET, course.color.get(), 1.0)?,
                Step::ClearDepth => self.clear(D3DCLEAR_ZBUFFER, [0.0; 4], course.depth.get())?,
                Step::External | Step::Pass(_) | Step::Draw { .. } => own(step)?,
                Step::LoopBy(name) => {
                    let count = number(name).first().map_or(0, |n| *n as usize).min(LOOPS);
                    if count == 0 {
                        // Пустой цикл пропускается вместе с вложенными.
                        let mut depth = 1;
                        while let Some(step) = script.get(at).filter(|_| depth > 0) {
                            depth = match step {
                                Step::LoopBy(_) => depth + 1,
                                Step::LoopEnd => depth - 1,
                                _ => depth,
                            };
                            at += 1;
                        }
                    } else {
                        loops.push((at, 0, count));
                    }
                }
                Step::LoopIndex(name) => {
                    if let (Some((_, i, _)), Some(p)) = (loops.last(), effect.raw.parameter(name)) {
                        effect.raw.set(&p, &[*i as f32]);
                    }
                }
                Step::LoopEnd => {
                    if let Some((begin, i, count)) = loops.pop()
                        && i + 1 < count
                    {
                        loops.push((begin, i + 1, count));
                        at = begin;
                    }
                }
            }
        }
        Ok(())
    }

    fn draw_quad(&self) -> Result<(), Failure> {
        let corner = |x: f32, y: f32| [x, y, 0.0, 1.0, (x + 1.0) * 0.5, (1.0 - y) * 0.5];
        self.draw_corners(&[corner(-1.0, 1.0), corner(1.0, 1.0), corner(-1.0, -1.0), corner(1.0, -1.0)])
    }

    /// Прямоугольник: место вершины (четыре числа) и точка картинки (два).
    fn draw_corners(&self, quad: &[[f32; 6]; 4]) -> Result<(), Failure> {
        unsafe {
            self.device.SetVertexDeclaration(&self.quad_layout)?;
            Ok(self.device.DrawPrimitiveUP(D3DPT_TRIANGLESTRIP, 2, quad.as_ptr().cast(), 24)?)
        }
    }

    /// Создать цели эффекта под размер кадра и раздать их параметрам.
    fn prepare_targets(&self, effect: &Effect, frame: (u32, u32)) -> Result<(), Failure> {
        for plan in effect.plans.iter().filter(|p| !p.link) {
            let (name, size) = (&plan.parameter.name, plan.size_of(frame));
            if effect.targets.borrow().get(name).is_some_and(|t| t.size == size) {
                continue;
            }
            let common = self.shared.borrow().get(name).filter(|t| plan.parameter.shared && t.size == size).cloned();
            let target = match common {
                Some(target) => target,
                None => self.make_target(plan, size)?,
            };
            if plan.parameter.shared {
                self.shared.borrow_mut().insert(name.clone(), target.clone());
            }
            if let Some(texture) = &target.texture {
                effect.raw.set_texture(&plan.parameter, Some(texture));
            }
            effect.targets.borrow_mut().insert(name.clone(), target);
        }
        Ok(())
    }

    /// Картинки других эффектов, на которые этот только ссылается.
    fn prepare_links(&self, effect: &Effect, frame: (u32, u32)) -> Result<(), Failure> {
        for plan in effect.plans.iter().filter(|p| p.link) {
            let name = &plan.parameter.name;
            let common = self.shared.borrow().get(name).cloned();
            let target = match common {
                Some(target) => target,
                // Хозяина нет: побочную картинку рисовать некому, а обычную эффект может завести и так.
                None if plan.parameter.semantic == "OFFSCREENRENDERTARGET" => continue,
                None => self.make_target(plan, plan.size_of(frame))?,
            };
            if effect.targets.borrow().get(name).is_some_and(|t| t.surface == target.surface) {
                continue;
            }
            if let Some(texture) = &target.texture {
                effect.raw.set_texture(&plan.parameter, Some(texture));
            }
            self.shared.borrow_mut().insert(name.clone(), target.clone());
            effect.targets.borrow_mut().insert(name.clone(), target);
        }
        Ok(())
    }

    fn make_target(&self, plan: &fx::TargetPlan, size: (u32, u32)) -> Result<Target, Failure> {
        if plan.depth {
            return self.make_depth(size, plan.format);
        }
        let usage = D3DUSAGE_RENDERTARGET | if plan.levels == 1 { 0 } else { D3DUSAGE_AUTOGENMIPMAP };
        let levels = u32::from(plan.levels == 1);
        let (pool, none) = (D3DPOOL_DEFAULT, std::ptr::null_mut);
        if plan.cube {
            let make =
                |format| made(|out| unsafe { self.device.CreateCubeTexture(size.0, levels, usage as u32, format, pool, out, none()) });
            let texture = make(plan.format).or_else(|_| make(D3DFMT_A8R8G8B8))?;
            let face = |i| unsafe { texture.GetCubeMapSurface(D3DCUBEMAP_FACES(i), 0) };
            let faces = (0..6).map(face).collect::<windows::core::Result<Vec<_>>>()?;
            for face in &faces {
                unsafe { self.device.ColorFill(face, std::ptr::null(), 0)? };
            }
            let (texture, surface) = (Some(texture.cast()?), faces[0].clone());
            return Ok(Target { texture, surface, faces, smooth: None, deep: None, mips: plan.levels != 1, size });
        }
        let make =
            |format| made(|out| unsafe { self.device.CreateTexture(size.0, size.1, levels, usage as u32, format, pool, out, none()) });
        // Редкий вид точек видеокарта может не уметь.
        let (texture, format) = match make(plan.format) {
            Ok(texture) => (texture, plan.format),
            Err(_) => (make(D3DFMT_A8R8G8B8)?, D3DFMT_A8R8G8B8),
        };
        let surface = unsafe { texture.GetSurfaceLevel(0)? };
        unsafe { self.device.ColorFill(&surface, std::ptr::null(), 0)? };
        let smooth =
            plan.smooth.unwrap_or(false).then(|| color_surface(&self.device, size, format, D3DMULTISAMPLE_4_SAMPLES).ok()).flatten();
        Ok(Target { texture: Some(texture.cast()?), surface, faces: Vec::new(), smooth, deep: None, mips: plan.levels != 1, size })
    }

    fn set_matrices(&self, effect: &Effect, scene: &Scene) {
        for (parameter, role) in &effect.roles {
            if let Role::Matrix { light, .. } = role {
                let (view, projection) = if *light { (scene.light_view, scene.light_projection) } else { (scene.view, scene.projection) };
                effect.raw.set_matrix(parameter, &fx::matrix(role, scene.world, view, projection));
            }
        }
    }

    /// Значения, одинаковые для всего кадра.
    fn set_frame(&self, effect: &Effect, frame: &Frame, scene: &Scene) -> Result<(), Failure> {
        self.set_matrices(effect, scene);
        let raw = &effect.raw;
        let direction = frame.light_direction.normalize_or(Vec3::NEG_Y);
        for (parameter, role) in &effect.roles {
            let point = |v: Vec3, w: f32| raw.set(parameter, &[v.x, v.y, v.z, w]);
            match role {
                Role::Position { light: false } => point(frame.lens.eye, 1.0),
                Role::Position { light: true } => point(-frame.light_direction, 1.0),
                Role::Direction { light: false } => point(frame.lens.forward(), 0.0),
                Role::Direction { light: true } => point(direction, 0.0),
                Role::Color { what: Color::GroundShadow, .. } => raw.set(parameter, &frame.ground_shadow.unwrap_or_default()),
                Role::Viewport => raw.set(parameter, &[frame.width as f32, frame.height as f32]),
                Role::Time { elapsed, motion } => raw.set(
                    parameter,
                    &[match (elapsed, motion) {
                        (true, true) => frame.motion_elapsed,
                        (true, false) => frame.elapsed,
                        (false, true) => frame.motion_time,
                        (false, false) => frame.time,
                    }],
                ),
                Role::Pointer => raw.set(parameter, &frame.pointer.at),
                Role::Button(i) => raw.set(parameter, &frame.pointer.buttons[*i]),
                Role::Control { object, item } if !object.starts_with('(') && !item.eq_ignore_ascii_case(ATTACHED_BONE) => {
                    control(effect, parameter, object, frame.objects.iter().find(|o| o.name.eq_ignore_ascii_case(object)), item);
                }
                Role::Texture(Slot::Shadow) => raw.set_texture(parameter, self.shadow.texture.as_ref()),
                // Собственная тень MMD и её вид 2.
                Role::Fixed(name) if name == "sabi_sun" => raw.set_flag(parameter, frame.shadow.is_some_and(|s| s.kind > 0)),
                Role::Fixed(name) if name == "parthf" => raw.set_flag(parameter, frame.shadow.is_some_and(|s| s.kind == 2)),
                Role::Fixed(name) if name == "vcol" => raw.set_flag(parameter, false),
                Role::TextureValue(name) => {
                    if let Some(values) = self.texture_value(effect, name) {
                        raw.set(parameter, &values);
                    }
                }
                _ => {}
            }
        }
        for a in &effect.animated {
            let time = a.seek.as_ref().and_then(|p| raw.numbers(p).first().copied()).unwrap_or(frame.time);
            let length = a.frames.last().map_or(0.0, |f| f.1);
            if length > 0.0 {
                let at = (a.offset + a.speed * time).rem_euclid(length);
                let now = a.frames.iter().find(|f| at < f.1).or(a.frames.last());
                raw.set_texture(&a.parameter, now.map(|f| base(&f.0)).transpose()?.as_ref());
            }
        }
        Ok(())
    }

    /// Значения объекта, который сейчас рисуется. `owner` — чей это сторонний кадр.
    fn set_object(&self, effect: &Effect, frame: &Frame, object: usize, owner: Option<usize>, scene: &Scene) {
        self.set_matrices(effect, scene);
        let (raw, now) = (&effect.raw, &frame.objects[object]);
        let light = Vec3::from(frame.light_color);
        // У аксессуаров MMD половина света идёт со всех сторон, а остальное — прямо.
        let (ambient, diffuse) = if now.accessory { (light - 77.0 / 256.0, Vec3::ONE) } else { (light, Vec3::ZERO) };
        self.lit.set([ambient, diffuse, light]);
        let solid = |v: Vec3| [v.x.min(1.0), v.y.min(1.0), v.z.min(1.0), 1.0];
        for (parameter, role) in &effect.roles {
            match role {
                Role::Color { what: Color::Diffuse, light: true } => raw.set(parameter, &solid(diffuse)),
                Role::Color { what: Color::Ambient, light: true } => raw.set(parameter, &solid(ambient)),
                Role::Color { what: Color::Specular, light: true } => raw.set(parameter, &solid(light)),
                Role::Control { object: name, item } => {
                    let attached = now.attached.filter(|_| now.accessory);
                    let who = match name.to_ascii_lowercase().as_str() {
                        "(offscreenowner)" => owner,
                        "(self)" => Some(object),
                        "(attachedmodel)" => attached.map(|a| a.0),
                        other if !other.starts_with('(') => frame.objects.iter().position(|o| o.name.eq_ignore_ascii_case(name)),
                        _ => None,
                    };
                    if item.eq_ignore_ascii_case(ATTACHED_BONE) {
                        bone(effect, parameter, attached.filter(|a| who == Some(a.0)).map(|a| a.1));
                    } else if name.starts_with('(') {
                        control(effect, parameter, name, who.map(|i| &frame.objects[i]), item);
                    }
                }
                Role::Fixed(name) => {
                    let mesh = self.meshes.get(&now.mesh);
                    match name.as_str() {
                        "opadd" => raw.set_flag(parameter, now.additive),
                        // Полупрозрачный показ при правке — только у моделей.
                        "transp" => raw.set_flag(parameter, frame.ghost && !now.accessory),
                        "VertexCount" => raw.set(parameter, &[mesh.map_or(0, |m| m.posed.len()) as f32]),
                        "SubsetCount" => raw.set(parameter, &[mesh.map_or(0, |m| m.materials.len()) as f32]),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    fn set_material(&self, effect: &Effect, mesh: &Mesh, object: &Object, index: usize) -> Result<(), Failure> {
        let (raw, m) = (&effect.raw, &mesh.materials[index]);
        let [r, g, b, _] = m.diffuse;
        let solid = |c: [f32; 3]| [c[0], c[1], c[2], 1.0];
        let [ambient, straight, shine] = self.lit.get();
        let base_color = Vec3::new(r, g, b);
        for (parameter, role) in &effect.roles {
            match role {
                Role::Color { what, light: false } => {
                    let value = match what {
                        Color::Diffuse => m.diffuse,
                        // Так заведено в MMD: рассеянный цвет материала умножается на окружающий свет.
                        Color::Ambient => solid([r, g, b]),
                        Color::Emissive => solid(m.ambient),
                        Color::Specular => solid(m.specular),
                        Color::Power => [m.specular_power; 4],
                        Color::Toon => solid(mesh.texture(m.toon).map_or([1.0; 3], |t| t.1)),
                        Color::Edge => m.edge_color,
                        Color::EdgeSize => [m.edge_size; 4],
                        Color::MulTexture => m.tints[0],
                        Color::AddTexture => m.tints[1],
                        Color::MulSphere => m.tints[2],
                        Color::AddSphere => m.tints[3],
                        Color::Shade => (base_color * ambient + Vec3::from(m.ambient)).min(Vec3::ONE).extend(m.diffuse[3]).into(),
                        // Нулевую степень MMD заменяет на 0,1.
                        Color::Gloss => {
                            let power = if m.specular_power == 0.0 { 0.1 } else { m.specular_power };
                            (Vec3::from(m.specular) * shine).extend(power).into()
                        }
                        Color::Straight => (base_color * straight).extend(1.0).into(),
                        Color::GroundShadow => continue,
                    };
                    raw.set(parameter, &value);
                }
                Role::Texture(slot) => {
                    let picture = match slot {
                        Slot::Material => mesh.texture(m.texture).map(|t| &t.0),
                        Slot::Sphere => mesh.texture(m.sphere).map(|t| &t.0),
                        // Пустая картинка читается чёрной, а материал без toon темнеть не должен.
                        Slot::Toon => Some(mesh.texture(m.toon).map_or(&self.white, |t| &t.0)),
                        Slot::Shadow => continue,
                    };
                    raw.set_texture(parameter, picture.map(base).transpose()?.as_ref());
                }
                Role::Fixed(name) => {
                    let on = match name.as_str() {
                        "use_texture" => mesh.texture(m.texture).is_some(),
                        "use_spheremap" => mesh.texture(m.sphere).is_some(),
                        "use_toon" => !object.accessory,
                        "sabi_accessory" => object.accessory,
                        "sabi_receives" => m.receive_shadow,
                        "spadd" => m.sphere_mode == 2,
                        "subtex" | "use_subtexture" => m.sphere_mode == 3,
                        _ => continue,
                    };
                    raw.set_flag(parameter, on);
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Цвета всех точек картинки эффекта числами.
    fn texture_value(&self, effect: &Effect, name: &str) -> Option<Vec<f32>> {
        let target = effect.targets.borrow().get(name).cloned()?;
        let surface = target.surface;
        unsafe {
            let mut about = D3DSURFACE_DESC::default();
            surface.GetDesc(&mut about).ok()?;
            let copy = memory_surface(&self.device, target.size, about.Format).ok()?;
            self.device.GetRenderTargetData(&surface, &copy).ok()?;
            let numbers = memory_surface(&self.device, target.size, D3DFMT_A32B32G32R32F).ok()?;
            self.d3dx.convert(&copy, &numbers).ok()?;
            let bytes = read(&numbers, target.size, 16).ok()?;
            Some(bytes.as_chunks::<4>().0.iter().map(|b| f32::from_ne_bytes(*b)).collect())
        }
    }
}

fn base(texture: &IDirect3DTexture9) -> Result<IDirect3DBaseTexture9, Failure> {
    Ok(texture.cast()?)
}

pub(crate) fn color_surface(
    device: &IDirect3DDevice9,
    size: (u32, u32),
    format: D3DFORMAT,
    samples: D3DMULTISAMPLE_TYPE,
) -> Result<IDirect3DSurface9, Failure> {
    let none = std::ptr::null_mut();
    made(|out| unsafe { device.CreateRenderTarget(size.0, size.1, format, samples, 0, false, out, none) })
}

fn depth_surface(
    device: &IDirect3DDevice9,
    size: (u32, u32),
    format: D3DFORMAT,
    samples: D3DMULTISAMPLE_TYPE,
) -> Result<IDirect3DSurface9, Failure> {
    let none = std::ptr::null_mut();
    made(|out| unsafe { device.CreateDepthStencilSurface(size.0, size.1, format, samples, 0, false, out, none) })
}

pub(crate) fn memory_surface(device: &IDirect3DDevice9, size: (u32, u32), format: D3DFORMAT) -> Result<IDirect3DSurface9, Failure> {
    let none = std::ptr::null_mut();
    made(|out| unsafe { device.CreateOffscreenPlainSurface(size.0, size.1, format, D3DPOOL_SYSTEMMEM, out, none) })
}

/// Прочитать поверхность из памяти без отступов между строками.
pub(crate) fn read(surface: &IDirect3DSurface9, size: (u32, u32), pixel: usize) -> Result<Vec<u8>, Failure> {
    let row = size.0 as usize * pixel;
    let mut out = Vec::with_capacity(row * size.1 as usize);
    let mut locked = D3DLOCKED_RECT::default();
    // SAFETY: поверхность создана этого размера, и строка в ней не короче `row`.
    unsafe {
        surface.LockRect(&mut locked, std::ptr::null(), D3DLOCK_READONLY as u32)?;
        for y in 0..size.1 as usize {
            let start = locked.pBits.cast::<u8>().add(y * locked.Pitch as usize);
            out.extend_from_slice(std::slice::from_raw_parts(start, row));
        }
        surface.UnlockRect()?;
    }
    Ok(out)
}

fn fill<T: Copy>(buffer: &IDirect3DVertexBuffer9, data: &[T], flags: u32) -> windows::core::Result<()> {
    let mut at: *mut c_void = std::ptr::null_mut();
    // SAFETY: буфер создан под столько же записей.
    unsafe {
        buffer.Lock(0, 0, &mut at, flags)?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), at.cast::<T>(), data.len());
        buffer.Unlock()
    }
}

/// Картинка RGBA со всеми уровнями в текстуру.
fn upload(device: &IDirect3DDevice9, width: u32, height: u32, mips: &[impl AsRef<[u8]>]) -> Result<IDirect3DTexture9, Failure> {
    let none = std::ptr::null_mut();
    let levels = mips.len().max(1) as u32;
    let texture = made(|out| unsafe { device.CreateTexture(width, height, levels, 0, D3DFMT_A8R8G8B8, D3DPOOL_MANAGED, out, none) })?;
    for (level, pixels) in mips.iter().enumerate() {
        let row = (width >> level).max(1) as usize * 4;
        let mut locked = D3DLOCKED_RECT::default();
        // SAFETY: уровень создан этого размера; строк пишется не больше, чем в нём есть.
        unsafe {
            texture.LockRect(level as u32, &mut locked, std::ptr::null(), 0)?;
            for (y, line) in pixels.as_ref().chunks_exact(row).take((height >> level).max(1) as usize).enumerate() {
                let start = locked.pBits.cast::<u8>().add(y * locked.Pitch as usize);
                let to = std::slice::from_raw_parts_mut(start, row);
                for (to, from) in to.as_chunks_mut::<4>().0.iter_mut().zip(line.as_chunks::<4>().0) {
                    *to = [from[2], from[1], from[0], from[3]];
                }
            }
            texture.UnlockRect(level as u32)?;
        }
    }
    Ok(texture)
}

fn place(effect: &Effect, parameter: &Parameter, at: Mat4) {
    match parameter.kind {
        Kind::Matrix => effect.raw.set_matrix(parameter, &at.to_cols_array()),
        _ => effect.raw.set(parameter, &[at.w_axis.x, at.w_axis.y, at.w_axis.z, 1.0]),
    }
}

/// Кость, к которой привязан аксессуар; `None` — он не привязан.
fn bone(effect: &Effect, parameter: &Parameter, at: Option<Mat4>) {
    match parameter.kind {
        Kind::Bool => effect.raw.set_flag(parameter, at.is_some()),
        Kind::Matrix => place(effect, parameter, at.unwrap_or(Mat4::IDENTITY)),
        _ if parameter.columns >= 3 => place(effect, parameter, at.unwrap_or(Mat4::IDENTITY)),
        _ => effect.raw.set(parameter, &[at.map_or(0.0, |m| m.x_axis.truncate().length())]),
    }
}

/// Значение объекта сцены. Для того, чего нет, — те же числа, что даёт MME.
fn control(effect: &Effect, parameter: &Parameter, name: &str, object: Option<&Object>, item: &str) {
    let raw = &effect.raw;
    let place = |m: Mat4| place(effect, parameter, m);
    if item.is_empty() {
        let size = if name.to_ascii_lowercase().ends_with(".x") { NOWHERE } else { 1.0 };
        let world = object.map_or_else(|| Mat4::from_scale(Vec3::splat(size)), |o| o.world);
        return match parameter.kind {
            Kind::Bool => raw.set_flag(parameter, object.is_some_and(|o| o.shown)),
            Kind::Matrix => place(world),
            _ if parameter.columns >= 3 => place(world),
            _ => raw.set(parameter, &[world.x_axis.truncate().length()]),
        };
    }
    match object.and_then(|o| (o.control)(item)) {
        Some(Control::Bone(m)) if parameter.columns >= 3 => place(m),
        Some(Control::Number(n)) if parameter.kind == Kind::Bool => raw.set_flag(parameter, n != 0.0),
        Some(Control::Number(n)) if parameter.columns == 1 => raw.set(parameter, &[n]),
        Some(Control::Numbers([x, y, z])) if parameter.columns >= 3 => raw.set(parameter, &[x, y, z, 1.0]),
        _ if parameter.kind == Kind::Matrix || parameter.columns >= 3 => place(Mat4::IDENTITY),
        _ => raw.set(parameter, &[0.0]),
    }
}

/// Собрать эффект. Где техники выбираются как в MME, там не годятся и эффекты, от которых он отказывается.
fn open(d3dx: &D3dx, device: &IDirect3DDevice9, compiler: &Compiler, path: &Path, check: Check) -> Result<crate::d3dx::RawEffect, String> {
    let ready = compiler.get(path);
    let code = if check == Check::Any { ready.code.as_deref().map_err(Clone::clone)? } else { ready.checked()? };
    d3dx.effect_from_code(device, code)
}

/// Разобрать собранный эффект и загрузить его картинки. Без `compiler` это
/// эффект для стороннего кадра: свои сторонние кадры ему уже не положены.
fn understand(
    d3dx: &D3dx,
    device: &IDirect3DDevice9,
    raw: crate::d3dx::RawEffect,
    path: &Path,
    compiler: Option<&Compiler>,
    check: Check,
) -> Effect {
    let parameters = raw.parameters();
    let mut remarks = fx::Remarks::default();
    let (order, listed) = fx::standards(&raw, &parameters, &mut remarks);
    let mut techniques = fx::techniques(&raw, &parameters, listed.as_deref(), &mut remarks);
    let (mut roles, mut plans, mut animated, mut problems) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    // Эффекты сторонних кадров MME загружает вслед за тем, который их просит.
    let (mut story, mut others) = (String::new(), String::new());
    for parameter in parameters {
        let notes = Notes::new(&raw, raw.annotations_of(&parameter));
        let mut open = |name: &str| {
            let compiler = compiler?;
            let path = fx::beside(path, name);
            match open(d3dx, device, compiler, &path, check) {
                Ok(raw) => {
                    let effect = understand(d3dx, device, raw, &path, None, check);
                    others += &effect.story;
                    Some(Rc::new(effect))
                }
                Err(message) => {
                    others += &failed(&path, &message);
                    problems.push(format!("{name}: {message}"));
                    None
                }
            }
        };
        if let Some(plan) = fx::target(&parameter, &notes, &mut open) {
            if plan.offscreen.is_some() {
                story += &format!("Info: new OffScreen RenderTarget: {}\n", parameter.name);
            }
            plans.push(plan);
            continue;
        }
        if let Some(role) = fx::role(&parameter, &notes) {
            roles.push((parameter, role));
            continue;
        }
        let Some(name) = notes.text("ResourceName").filter(|n| !n.is_empty()) else { continue };
        let file = fx::beside(path, &name);
        story += &format!("Loading texture file: {}\n", file.display());
        if parameter.semantic == "ANIMATEDTEXTURE" {
            match frames(device, &file) {
                Ok(frames) => animated.push(Animated {
                    offset: notes.number("Offset").unwrap_or(0.0),
                    speed: notes.number("Speed").unwrap_or(1.0),
                    seek: notes.text("SeekVariable").and_then(|n| raw.parameter(&n)),
                    parameter,
                    frames,
                }),
                Err(message) => problems.push(format!("{name}: {message}")),
            }
            continue;
        }
        let kind = notes.text("ResourceType").unwrap_or_default().to_uppercase();
        let cube = parameter.kind == Kind::CubeTexture || kind == "CUBE";
        let loaded = if cube || parameter.kind == Kind::VolumeTexture || kind == "3D" {
            d3dx.deep_texture(device, &file, cube)
        } else {
            let levels = notes.number("Miplevels").or_else(|| notes.number("Levels")).map_or(1, |n| n.max(0.0) as u32);
            d3dx.texture(device, &file, levels).and_then(|t| t.cast().map_err(|e| crate::d3dx::explain(e.code())))
        };
        match loaded {
            Ok(texture) => raw.set_texture(&parameter, Some(&texture)),
            Err(message) => problems.push(format!("{name}: {message}")),
        }
    }
    story += &remarks.warnings;
    let caps = capabilities(device);
    for technique in &mut techniques {
        let [vertex, pixel] = raw.shaders(technique.handle);
        technique.known = vertex <= caps[0] && pixel <= caps[1];
        technique.valid = raw.is_valid(technique.handle);
    }
    let unfit: String = techniques.iter().filter(|t| !check.passes(t)).map(|t| format!(" {}", t.name)).collect();
    if !unfit.is_empty() {
        story += &format!("Error: some techniques cannot run on this hardware:{unfit}\n");
    }
    story.extend(problems.iter().map(|p| format!("{p}\n")));
    let story = format!("Loading effect file: {}\n{story}done.\n\n{others}", path.display());
    let scene = fx::exposed(&techniques.iter().map(|t| t.script.as_slice()).collect::<Vec<_>>());
    for plan in &mut plans {
        plan.smooth.get_or_insert(scene.contains(&plan.parameter.name));
    }
    Effect { raw, path: path.to_owned(), order, roles, techniques, plans, targets: RefCell::default(), animated, problems, story }
}

/// Что журнал MME пишет об эффекте, который не загрузился.
pub fn failed(path: &Path, message: &str) -> String {
    format!("Loading effect file: {}\n{message}\n\n", path.display())
}

/// Самые новые шейдеры, которые знает видеокарта: вершинные и точечные.
fn capabilities(device: &IDirect3DDevice9) -> [u32; 2] {
    let mut caps = D3DCAPS9::default();
    // SAFETY: устройство живо, а структура живёт до конца вызова.
    match unsafe { device.GetDeviceCaps(&mut caps) } {
        Ok(()) => [caps.VertexShaderVersion & 0xFFFF, caps.PixelShaderVersion & 0xFFFF],
        Err(_) => [u32::MAX; 2],
    }
}

/// Кадры GIF или APNG.
fn frames(device: &IDirect3DDevice9, path: &Path) -> Result<Vec<(IDirect3DTexture9, f32)>, String> {
    use image::AnimationDecoder;
    let show = |e: &dyn std::fmt::Display| e.to_string();
    let bytes = std::fs::read(path).map_err(|e| show(&e))?;
    let source = std::io::Cursor::new(&bytes);
    let frames = if bytes.starts_with(b"GIF8") {
        image::codecs::gif::GifDecoder::new(source).map_err(|e| show(&e))?.into_frames()
    } else {
        let decoder = image::codecs::png::PngDecoder::new(source).map_err(|e| show(&e))?;
        decoder.apng().map_err(|e| show(&e))?.into_frames()
    };
    let mut end = 0.0;
    let mut out = Vec::new();
    for frame in frames {
        let frame = frame.map_err(|e| show(&e))?;
        end += std::time::Duration::from(frame.delay()).as_secs_f32().max(0.01);
        let picture = frame.into_buffer();
        let (w, h) = picture.dimensions();
        out.push((upload(device, w, h, &[picture.into_raw()]).map_err(|_| "видеокарта не приняла кадр")?, end));
    }
    if out.is_empty() { Err("в файле нет кадров".to_owned()) } else { Ok(out) }
}
