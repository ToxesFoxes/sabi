//! Кадр с эффектами: модель, тени, сторонние цели и обработка картинки.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::Path;
use std::rc::Rc;

use glam::{Mat4, Vec3, Vec4};
use pmx_render::{Camera, MaterialDesc, MeshVertex, TextureImage, TextureKey};
use windows::Win32::Graphics::Direct3D9::*;
use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;
use windows::core::{HRESULT, Interface};

use crate::d3dx::{D3dx, Kind, Parameter};
use crate::fx::{self, Animated, Color, Effect, Notes, Offscreen, Order, Role, Slot, Stage, Step, Target, Technique};

/// `D3DERR_DEVICELOST` и `D3DERR_DEVICENOTRESET`.
const LOST: [HRESULT; 2] = [HRESULT(0x8876_0868_u32 as i32), HRESULT(0x8876_0869_u32 as i32)];
/// Сторона карты теней.
const SHADOW: u32 = 2048;
/// Сколько раз сценарию можно повторить цикл: ошибка в эффекте не должна подвесить окно.
const LOOPS: usize = 256;

/// Почему кадра нет.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Видеокарта сброшена (блокировка экрана, сон): движок надо создать заново.
    Lost,
    Problem(String),
}

impl From<windows::core::Error> for Failure {
    fn from(e: windows::core::Error) -> Self {
        if LOST.contains(&e.code()) { Self::Lost } else { Self::Problem(e.message()) }
    }
}

/// Указатель мыши: место от −1 до 1 и для каждой кнопки — где и когда нажата.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pointer {
    pub at: [f32; 2],
    /// Левая, средняя, правая: место, нажата ли сейчас (0 или 1), время нажатия.
    pub buttons: [[f32; 4]; 3],
}

/// Где сейчас кость: её точка и перенос вершин за ней.
#[derive(Clone, Copy, Debug)]
pub struct BoneAt {
    pub position: Vec3,
    pub matrix: Mat4,
}

pub struct Frame<'a> {
    pub width: u32,
    pub height: u32,
    pub camera: &'a Camera,
    pub background: [f32; 3],
    pub light_direction: Vec3,
    pub light_color: [f32; 3],
    pub self_shadow: bool,
    pub ground_shadow: bool,
    pub edges: bool,
    pub edge_scale: f32,
    /// Скрытые материалы.
    pub hidden: &'a [bool],
    /// Габариты модели: по ним ставится камера света.
    pub bounds: (Vec3, Vec3),
    /// Часы, прошло с прошлого кадра и время движения, секунды.
    pub time: f32,
    pub elapsed: f32,
    pub motion_time: f32,
    pub pointer: Pointer,
    /// Имя файла модели: по нему эффекты узнают её в `CONTROLOBJECT`.
    pub model_name: &'a str,
    pub bone: &'a dyn Fn(&str) -> Option<BoneAt>,
    pub morph: &'a dyn Fn(&str) -> Option<f32>,
}

/// Чем рисовать: эффект каждого материала и обработка кадра по порядку.
#[derive(Clone, Default)]
pub struct Assignment {
    pub materials: Vec<Option<Rc<Effect>>>,
    pub scene: Vec<Rc<Effect>>,
}

struct Geometry {
    vertices: IDirect3DVertexBuffer9,
    /// Те же вершины, раздутые на толщину контура.
    edges: IDirect3DVertexBuffer9,
    /// Дополнительные развёртки со второй по четвёртую.
    more: IDirect3DVertexBuffer9,
    indices: IDirect3DIndexBuffer9,
    vertex_count: u32,
    index_count: u32,
}

/// Матрицы и размер цели, с которыми рисуется сейчас.
#[derive(Clone, Copy)]
struct Scene {
    world: Mat4,
    view: Mat4,
    projection: Mat4,
    light_view: Mat4,
    light_projection: Mat4,
}

pub struct Engine {
    device: IDirect3DDevice9,
    d3dx: D3dx,
    basic: Effect,
    mesh_layout: IDirect3DVertexDeclaration9,
    quad_layout: IDirect3DVertexDeclaration9,
    geometry: Option<Geometry>,
    /// Вершины последней позы: из них считается контур.
    posed: Vec<MeshVertex>,
    index_copy: Vec<u32>,
    materials: Vec<MaterialDesc>,
    textures: HashMap<TextureKey, (IDirect3DTexture9, [f32; 3])>,
    main: Option<Main>,
    shadow: Target,
    shadow_depth: IDirect3DSurface9,
    /// Цель, которую сценарии считают основной, и её размер.
    current: RefCell<Option<Target>>,
    current_depth: RefCell<Option<IDirect3DSurface9>>,
    viewport: Cell<(u32, u32)>,
}

struct Main {
    size: (u32, u32),
    samples: D3DMULTISAMPLE_TYPE,
    color: IDirect3DSurface9,
    depth: IDirect3DSurface9,
    /// Без сглаживания: отсюда кадр читается.
    flat: IDirect3DSurface9,
    memory: IDirect3DSurface9,
}

fn element(stream: u16, offset: u16, kind: D3DDECLTYPE, usage: D3DDECLUSAGE, index: u8) -> D3DVERTEXELEMENT9 {
    D3DVERTEXELEMENT9 { Stream: stream, Offset: offset, Type: kind.0 as u8, Method: 0, Usage: usage.0 as u8, UsageIndex: index }
}

const LAST: D3DVERTEXELEMENT9 = D3DVERTEXELEMENT9 { Stream: 0xFF, Offset: 0, Type: 17, Method: 0, Usage: 0, UsageIndex: 0 };

/// Вызов, который отдаёт объект через указатель.
fn made<T>(make: impl FnOnce(*mut Option<T>) -> windows::core::Result<()>) -> Result<T, Failure> {
    let mut out = None;
    make(&mut out)?;
    out.ok_or_else(|| Failure::Problem("Direct3D не создал объект".to_owned()))
}

fn color(c: [f32; 4]) -> u32 {
    let byte = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    byte(c[3]) << 24 | byte(c[0]) << 16 | byte(c[1]) << 8 | byte(c[2])
}

// SAFETY для всех блоков ниже: вызываются методы живых COM-объектов одного устройства с указателями на локальные
// данные, живущие до конца вызова; запись в буферы идёт в пределах размера, с которым они созданы.
impl Engine {
    pub fn new() -> Result<Self, String> {
        Self::create().map_err(|f| match f {
            Failure::Lost => "видеокарта сейчас занята другой программой".to_owned(),
            Failure::Problem(message) => message,
        })
    }

    fn create() -> Result<Self, Failure> {
        let d3dx = D3dx::load().map_err(Failure::Problem)?;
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
            let device = made(|out| d3d.CreateDevice(0, D3DDEVTYPE_HAL, window, flags as u32, &mut present, out))?;

            let uv = D3DDECLUSAGE_TEXCOORD;
            let mesh = [
                element(0, 0, D3DDECLTYPE_FLOAT3, D3DDECLUSAGE_POSITION, 0),
                element(0, 12, D3DDECLTYPE_FLOAT3, D3DDECLUSAGE_NORMAL, 0),
                element(0, 24, D3DDECLTYPE_FLOAT2, uv, 0),
                element(0, 32, D3DDECLTYPE_FLOAT4, uv, 1),
                element(1, 0, D3DDECLTYPE_FLOAT4, uv, 2),
                element(1, 16, D3DDECLTYPE_FLOAT4, uv, 3),
                element(1, 32, D3DDECLTYPE_FLOAT4, uv, 4),
                LAST,
            ];
            let quad = [element(0, 0, D3DDECLTYPE_FLOAT4, D3DDECLUSAGE_POSITION, 0), element(0, 16, D3DDECLTYPE_FLOAT2, uv, 0), LAST];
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
            let shadow = Target { surface: shadow_texture.GetSurfaceLevel(0)?, texture: Some(shadow_texture), size: (SHADOW, SHADOW) };
            let raw = d3dx.effect_from_source(&device, include_str!("basic.fx")).map_err(Failure::Problem)?;
            let shadow_depth = depth_surface(&device, (SHADOW, SHADOW), D3DFMT_D24X8, D3DMULTISAMPLE_NONE)?;
            let engine = Self {
                mesh_layout: device.CreateVertexDeclaration(mesh.as_ptr())?,
                quad_layout: device.CreateVertexDeclaration(quad.as_ptr())?,
                basic: understand(&d3dx, &device, raw, Path::new("basic.fx"), true),
                geometry: None,
                posed: Vec::new(),
                index_copy: Vec::new(),
                materials: Vec::new(),
                textures: HashMap::new(),
                main: None,
                shadow,
                shadow_depth,
                current: RefCell::default(),
                current_depth: RefCell::default(),
                viewport: Cell::new((1, 1)),
                d3dx,
                device,
            };
            Ok(engine)
        }
    }

    /// Прочитать и собрать эффект. Текст ошибки — от компилятора, со строкой и столбцом.
    pub fn load(&self, path: &Path) -> Result<Rc<Effect>, String> {
        let raw = self.d3dx.effect_from_file(&self.device, path)?;
        Ok(Rc::new(understand(&self.d3dx, &self.device, raw, path, false)))
    }

    /// Задать сетку. `more` — развёртки со второй по четвёртую, по одной записи на вершину.
    pub fn set_geometry(&mut self, vertices: &[MeshVertex], more: &[[[f32; 4]; 3]], indices: &[u32]) -> Result<(), Failure> {
        self.geometry = None;
        self.index_copy = indices.to_vec();
        if vertices.is_empty() || indices.is_empty() {
            return Ok(());
        }
        let size = size_of_val(vertices) as u32;
        let extra = (vertices.len() * size_of::<[[f32; 4]; 3]>()) as u32;
        let none = std::ptr::null_mut;
        unsafe {
            let changing = (D3DUSAGE_DYNAMIC | D3DUSAGE_WRITEONLY) as u32;
            let buffer = |size, usage| made(|out| self.device.CreateVertexBuffer(size, usage, 0, D3DPOOL_DEFAULT, out, none()));
            let geometry = Geometry {
                vertices: buffer(size, changing)?,
                edges: buffer(size, changing)?,
                more: buffer(extra, D3DUSAGE_WRITEONLY as u32)?,
                indices: made(|out| {
                    let usage = D3DUSAGE_WRITEONLY as u32;
                    self.device.CreateIndexBuffer(size_of_val(indices) as u32, usage, D3DFMT_INDEX32, D3DPOOL_DEFAULT, out, none())
                })?,
                vertex_count: vertices.len() as u32,
                index_count: indices.len() as u32,
            };
            let mut padded = more.to_vec();
            padded.resize(vertices.len(), [[0.0; 4]; 3]);
            fill(&geometry.more, &padded, 0)?;
            let mut at = std::ptr::null_mut();
            geometry.indices.Lock(0, 0, &mut at, 0)?;
            std::ptr::copy_nonoverlapping(indices.as_ptr(), at.cast(), indices.len());
            geometry.indices.Unlock()?;
            self.geometry = Some(geometry);
        }
        self.pose(vertices)
    }

    /// Записать вершины в новой позе.
    pub fn pose(&mut self, vertices: &[MeshVertex]) -> Result<(), Failure> {
        self.posed = vertices.to_vec();
        match &self.geometry {
            Some(g) if g.vertex_count as usize == vertices.len() => Ok(fill(&g.vertices, vertices, D3DLOCK_DISCARD as u32)?),
            _ => Ok(()),
        }
    }

    /// Материалы с границами в том же списке граней.
    pub fn set_materials(&mut self, materials: &[MaterialDesc]) {
        self.materials = materials.to_vec();
    }

    pub fn has_texture(&self, key: TextureKey) -> bool {
        self.textures.contains_key(&key)
    }

    pub fn forget_textures(&mut self) {
        self.textures.clear();
    }

    pub fn set_texture(&mut self, key: TextureKey, image: &TextureImage) -> Result<(), Failure> {
        let texture = upload(&self.device, image.width, image.height, &image.mips)?;
        // Цвет тени toon — его нижний край.
        let last = image.mips.first().and_then(|m| m.get(m.len().saturating_sub(image.width as usize * 4)..));
        let toon = last.and_then(|row| row.get(..3)).map_or([1.0; 3], |c| [c[0], c[1], c[2]].map(|b| f32::from(b) / 255.0));
        self.textures.insert(key, (texture, toon));
        Ok(())
    }

    /// Нарисовать кадр: точки BGRA, строка за строкой.
    pub fn render(&mut self, frame: &Frame, with: &Assignment) -> Result<Vec<u8>, Failure> {
        unsafe { self.device.TestCooperativeLevel()? };
        let size = (frame.width.clamp(1, 8192), frame.height.clamp(1, 8192));
        // Обработка кадра читает картинку, а сглаженную поверхность прочитать нельзя.
        let scripted = with.materials.iter().flatten().any(|e| e.techniques.iter().any(|t| !t.script.is_empty()));
        let samples = if with.scene.is_empty() && !scripted { D3DMULTISAMPLE_4_SAMPLES } else { D3DMULTISAMPLE_NONE };
        if self.main.as_ref().is_none_or(|m| m.size != size || m.samples != samples) {
            self.main = None;
            self.main = Some(self.targets(size, samples).or_else(|_| self.targets(size, D3DMULTISAMPLE_NONE))?);
        }
        if frame.edges {
            self.write_edges(frame)?;
        }
        let Some(main) = &self.main else { return Err(Failure::Lost) };

        // Один и тот же эффект может стоять на многих материалах, а кадровые значения ему нужны один раз.
        let mut used: Vec<&Rc<Effect>> = Vec::new();
        for effect in with.materials.iter().flatten().chain(&with.scene) {
            if !used.iter().any(|e| Rc::ptr_eq(e, effect)) {
                used.push(effect);
            }
        }
        let aspect = size.0 as f32 / size.1 as f32;
        let (light_view, light_projection) = light(frame);
        let scene = Scene {
            world: Mat4::IDENTITY,
            view: frame.camera.view(),
            projection: frame.camera.projection(aspect),
            light_view,
            light_projection,
        };

        unsafe { self.device.BeginScene()? };
        let result = self.draw_frame(main, frame, with, &used, &scene);
        unsafe { self.device.EndScene()? };
        *self.current.borrow_mut() = None;
        *self.current_depth.borrow_mut() = None;
        result?;

        unsafe {
            self.device.StretchRect(&main.color, std::ptr::null(), &main.flat, std::ptr::null(), D3DTEXF_NONE)?;
            self.device.GetRenderTargetData(&main.flat, &main.memory)?;
            read(&main.memory, size, 4)
        }
    }

    fn targets(&self, size: (u32, u32), samples: D3DMULTISAMPLE_TYPE) -> Result<Main, Failure> {
        let none = std::ptr::null_mut;
        let target = |samples| {
            made(|out| unsafe { self.device.CreateRenderTarget(size.0, size.1, D3DFMT_A8R8G8B8, samples, 0, false, out, none()) })
        };
        Ok(Main {
            size,
            samples,
            color: target(samples)?,
            depth: depth_surface(&self.device, size, D3DFMT_D24S8, samples)?,
            flat: target(D3DMULTISAMPLE_NONE)?,
            memory: memory_surface(&self.device, size, D3DFMT_A8R8G8B8)?,
        })
    }

    /// Контур MMD — оболочка, раздутая на постоянную толщину в точках экрана.
    fn write_edges(&self, frame: &Frame) -> Result<(), Failure> {
        let Some(geometry) = &self.geometry else { return Ok(()) };
        let mut thickness = vec![0f32; self.posed.len()];
        for m in self.materials.iter().filter(|m| m.edge) {
            let range = m.index_start as usize..(m.index_start + m.index_count) as usize;
            for i in self.index_copy.get(range).into_iter().flatten() {
                if let Some(t) = thickness.get_mut(*i as usize) {
                    *t = m.edge_size;
                }
            }
        }
        let forward = frame.camera.view().row(2);
        let pixels = (frame.height as f32 / 900.0).max(1.0) * frame.edge_scale;
        let per_pixel = 2.0 * (frame.camera.fov_y * 0.5).tan() / frame.height.max(1) as f32 * pixels;
        let grown: Vec<MeshVertex> = self
            .posed
            .iter()
            .zip(&thickness)
            .map(|(v, t)| {
                let at = Vec3::from(v.position);
                let away = forward.dot(at.extend(1.0)).max(0.0);
                MeshVertex { position: (at + Vec3::from(v.normal) * (t * v.edge_scale * away * per_pixel)).into(), ..*v }
            })
            .collect();
        if grown.len() == geometry.vertex_count as usize {
            fill(&geometry.edges, &grown, D3DLOCK_DISCARD as u32)?;
        }
        Ok(())
    }

    fn draw_frame(&self, main: &Main, frame: &Frame, with: &Assignment, used: &[&Rc<Effect>], scene: &Scene) -> Result<(), Failure> {
        self.usual_states()?;
        self.set_frame(&self.basic, frame, scene)?;
        for effect in used {
            self.prepare_targets(effect, main.size)?;
            self.set_frame(effect, frame, scene)?;
        }
        if frame.self_shadow {
            self.draw_shadow_map(frame, with)?;
        }
        // Сторонние кадры: в них модель рисуют другие эффекты.
        for effect in used {
            for plan in &effect.plans {
                let Some(aside) = &plan.offscreen else { continue };
                let Some(target) = effect.targets.borrow().get(&plan.parameter.name).cloned() else { continue };
                let how = aside.rules.iter().find(|r| {
                    (r.pattern.eq_ignore_ascii_case("self") && effect.order == Order::Object) || fx::matches(&r.pattern, frame.model_name)
                });
                let depth = depth_surface(&self.device, target.size, D3DFMT_D24S8, D3DMULTISAMPLE_NONE)?;
                self.aim(&target, &depth)?;
                self.clear(D3DCLEAR_TARGET | D3DCLEAR_ZBUFFER, aside.clear, aside.depth)?;
                let only = match how.map(|r| &r.how) {
                    Some(Offscreen::Hidden) => continue,
                    Some(Offscreen::With(inner)) => {
                        self.prepare_targets(inner, target.size)?;
                        self.set_frame(inner, frame, scene)?;
                        vec![Some(inner.clone()); self.materials.len()]
                    }
                    Some(Offscreen::Basic) | None => Vec::new(),
                };
                self.draw_model(frame, &Assignment { materials: only, scene: Vec::new() }, scene)?;
            }
        }
        let back = Target { texture: None, surface: main.color.clone(), size: main.size };
        self.aim(&back, &main.depth)?;
        let [r, g, b] = frame.background;
        self.clear(D3DCLEAR_TARGET | D3DCLEAR_ZBUFFER, [r, g, b, 1.0], 1.0)?;
        for effect in with.scene.iter().filter(|e| e.order == Order::Before) {
            self.run_scene(effect, &|| Ok(()))?;
        }
        let after: Vec<&Rc<Effect>> = with.scene.iter().filter(|e| e.order == Order::After).collect();
        self.draw_stage(&after, frame, with, scene)
    }

    /// Последний эффект списка обрабатывает то, что нарисовали предыдущие.
    fn draw_stage(&self, after: &[&Rc<Effect>], frame: &Frame, with: &Assignment, scene: &Scene) -> Result<(), Failure> {
        match after.split_last() {
            None => self.draw_model(frame, with, scene),
            Some((effect, inner)) => self.run_scene(effect, &|| self.draw_stage(inner, frame, with, scene)),
        }
    }

    fn run_scene(&self, effect: &Effect, external: &dyn Fn() -> Result<(), Failure>) -> Result<(), Failure> {
        let Some(technique) = effect.techniques.first() else { return external() };
        self.run(effect, technique, external, &|_| Ok(()))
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
        ];
        for (state, value) in states {
            unsafe { self.device.SetRenderState(state, value)? };
        }
        Ok(())
    }

    fn cull(&self, mode: D3DCULL) -> Result<(), Failure> {
        unsafe { self.device.SetRenderState(D3DRS_CULLMODE, mode.0 as u32)? };
        Ok(())
    }

    fn clear(&self, what: i32, with: [f32; 4], depth: f32) -> Result<(), Failure> {
        unsafe { self.device.Clear(0, std::ptr::null(), what as u32, color(with), depth, 0)? };
        Ok(())
    }

    /// Рисовать теперь сюда. Эту цель сценарии называют пустым именем.
    fn aim(&self, target: &Target, depth: &IDirect3DSurface9) -> Result<(), Failure> {
        unsafe {
            for i in 1..4 {
                self.device.SetRenderTarget(i, None)?;
            }
            // Глубина снимается первой: старая может не подойти к новой цели по размеру.
            self.device.SetDepthStencilSurface(None)?;
            self.device.SetRenderTarget(0, &target.surface)?;
            self.device.SetDepthStencilSurface(depth)?;
        }
        *self.current.borrow_mut() = Some(target.clone());
        *self.current_depth.borrow_mut() = Some(depth.clone());
        self.viewport.set(target.size);
        Ok(())
    }

    fn draw_shadow_map(&self, frame: &Frame, with: &Assignment) -> Result<(), Failure> {
        self.aim(&self.shadow, &self.shadow_depth)?;
        self.clear(D3DCLEAR_TARGET | D3DCLEAR_ZBUFFER, [1.0; 4], 1.0)?;
        self.cull(D3DCULL_NONE)?;
        for i in self.shown(frame) {
            if self.materials[i].cast_shadow {
                self.draw_part(with, i, Stage::Depth)?;
            }
        }
        self.cull(D3DCULL_CCW)
    }

    fn shown(&self, frame: &Frame) -> Vec<usize> {
        let empty = |m: &MaterialDesc| m.index_count == 0;
        (0..self.materials.len()).filter(|i| !empty(&self.materials[*i]) && !frame.hidden.get(*i).copied().unwrap_or(false)).collect()
    }

    /// Модель целиком: тень на полу, поверхность, контур.
    fn draw_model(&self, frame: &Frame, with: &Assignment, scene: &Scene) -> Result<(), Failure> {
        self.usual_states()?;
        let shown = self.shown(frame);
        let direction = frame.light_direction.normalize_or(Vec3::NEG_Y);
        if frame.ground_shadow && direction.y < -0.05 && frame.camera.eye().y > 0.0 {
            let flat =
                Mat4::from_cols(Vec4::X, Vec4::new(-direction.x / direction.y, 0.0, -direction.z / direction.y, 0.0), Vec4::Z, Vec4::W);
            self.each_effect(with, |e| self.set_matrices(e, &Scene { world: flat, ..*scene }));
            self.cull(D3DCULL_NONE)?;
            for i in shown.iter().filter(|i| self.materials[**i].ground_shadow) {
                self.draw_part(with, *i, Stage::GroundShadow)?;
            }
            self.each_effect(with, |e| self.set_matrices(e, scene));
        }
        for i in &shown {
            let m = &self.materials[*i];
            self.cull(if m.double_sided { D3DCULL_NONE } else { D3DCULL_CCW })?;
            let shadowed = frame.self_shadow && m.receive_shadow;
            self.draw_part(with, *i, if shadowed { Stage::ObjectShadowed } else { Stage::Object })?;
        }
        self.cull(D3DCULL_CW)?;
        for i in shown.iter().filter(|i| frame.edges && self.materials[**i].edge) {
            self.draw_part(with, *i, Stage::Edge)?;
        }
        self.cull(D3DCULL_CCW)
    }

    fn each_effect(&self, with: &Assignment, act: impl Fn(&Effect)) {
        act(&self.basic);
        with.materials.iter().flatten().for_each(|e| act(e));
    }

    /// Один материал: техникой его эффекта, а если подходящей нет — как в MMD.
    fn draw_part(&self, with: &Assignment, index: usize, stage: Stage) -> Result<(), Failure> {
        let Some(geometry) = &self.geometry else { return Ok(()) };
        let m = &self.materials[index];
        let own = with.materials.get(index).and_then(Option::as_deref);
        let has = |key: Option<TextureKey>| key.is_some_and(|k| self.textures.contains_key(&k));
        let fits = |wanted: Option<bool>, present: bool| wanted.is_none_or(|w| w == present);
        let suitable = |t: &&Technique| {
            t.stage == stage
                && t.covers(index)
                && fits(t.texture, has(m.texture))
                && fits(t.sphere, has(m.sphere))
                && fits(t.toon, has(m.toon))
        };
        let found = own.and_then(|e| Some((e, e.techniques.iter().find(suitable)?)));
        let Some((effect, technique)) = found.or_else(|| Some((&self.basic, self.basic.techniques.iter().find(suitable)?))) else {
            return Ok(());
        };
        self.set_material(effect, m);
        self.set_viewport(effect);
        // Толщину, которую эффект считает сам, нельзя добавить дважды.
        let grown = stage == Stage::Edge && !effect.sizes_edges();
        let bind = || unsafe {
            self.device.SetVertexDeclaration(&self.mesh_layout)?;
            self.device.SetStreamSource(0, if grown { &geometry.edges } else { &geometry.vertices }, 0, size_of::<MeshVertex>() as u32)?;
            self.device.SetStreamSource(1, &geometry.more, 0, 48)?;
            self.device.SetIndices(&geometry.indices)
        };
        let count = m.index_count.min(geometry.index_count.saturating_sub(m.index_start)) / 3;
        self.run(effect, technique, &|| Ok(()), &|_| unsafe {
            bind()?;
            // Карта теней MMD лежит в первой ячейке: многие эффекты берут её оттуда.
            if stage == Stage::ObjectShadowed && self.basic_slot_free(effect) {
                let map = self.shadow.texture.as_ref().map(base).transpose()?;
                self.device.SetTexture(0, map.as_ref())?;
            }
            Ok(self.device.DrawIndexedPrimitive(D3DPT_TRIANGLELIST, 0, 0, geometry.vertex_count, m.index_start, count)?)
        })
    }

    /// Просит ли эффект карту теней по номеру ячейки, а не параметром.
    fn basic_slot_free(&self, effect: &Effect) -> bool {
        !effect.roles.iter().any(|(_, r)| *r == Role::Texture(Slot::Shadow))
    }

    /// Выполнить технику: по сценарию или просто все проходы подряд.
    fn run(
        &self,
        effect: &Effect,
        technique: &Technique,
        external: &dyn Fn() -> Result<(), Failure>,
        geometry: &dyn Fn(usize) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let pass = |i: usize| {
            let mut result = Ok(());
            effect.raw.with_pass(technique.handle, i, || {
                result = if technique.passes[i].buffer { self.draw_quad() } else { geometry(i) };
            });
            result
        };
        if technique.script.is_empty() {
            return (0..technique.passes.len()).try_for_each(pass);
        }
        let home = self.current.borrow().clone();
        let home_depth = self.current_depth.borrow().clone();
        let (Some(home), Some(home_depth)) = (home, home_depth) else { return Ok(()) };
        let number = |name: &str| effect.raw.parameter(name).map(|p| effect.raw.numbers(&p)).unwrap_or_default();
        let (mut clear_color, mut clear_depth) = ([1.0; 4], 1.0);
        let mut loops: Vec<(usize, usize, usize)> = Vec::new();
        let mut at = 0;
        while let Some(step) = technique.script.get(at) {
            at += 1;
            match step {
                Step::Target(slot, name) => {
                    let target = name.as_ref().and_then(|n| effect.targets.borrow().get(n).cloned());
                    let target = if *slot == 0 { Some(target.unwrap_or_else(|| home.clone())) } else { target };
                    unsafe { self.device.SetRenderTarget(*slot as u32, target.as_ref().map(|t| &t.surface))? };
                    if let Some(target) = target.filter(|_| *slot == 0) {
                        self.viewport.set(target.size);
                        self.set_viewport(effect);
                        *self.current.borrow_mut() = Some(target);
                    }
                }
                Step::Depth(name) => {
                    let depth = name.as_ref().and_then(|n| effect.targets.borrow().get(n).map(|t| t.surface.clone()));
                    let depth = depth.unwrap_or_else(|| home_depth.clone());
                    unsafe { self.device.SetDepthStencilSurface(&depth)? };
                    *self.current_depth.borrow_mut() = Some(depth);
                }
                Step::ClearColorFrom(name) => {
                    if let Some(c) = number(name).get(..4).and_then(|c| c.try_into().ok()) {
                        clear_color = c;
                    }
                }
                Step::ClearDepthFrom(name) => clear_depth = number(name).first().copied().unwrap_or(1.0),
                Step::ClearColor => self.clear(D3DCLEAR_TARGET, clear_color, 1.0)?,
                Step::ClearDepth => self.clear(D3DCLEAR_ZBUFFER, [0.0; 4], clear_depth)?,
                Step::External => {
                    external()?;
                    self.usual_states()?;
                    self.set_viewport(effect);
                }
                Step::Pass(name) => {
                    if let Some(i) = technique.passes.iter().position(|p| p.name == *name) {
                        pass(i)?;
                    }
                }
                Step::LoopBy(name) => {
                    let count = number(name).first().map_or(0, |n| *n as usize).min(LOOPS);
                    if count == 0 {
                        // Пустой цикл пропускается вместе с вложенными.
                        let mut depth = 1;
                        while let Some(step) = technique.script.get(at).filter(|_| depth > 0) {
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
        self.aim(&home, &home_depth)
    }

    fn draw_quad(&self) -> Result<(), Failure> {
        let corner = |x: f32, y: f32| [x, y, 0.0, 1.0, (x + 1.0) * 0.5, (1.0 - y) * 0.5];
        let quad = [corner(-1.0, 1.0), corner(1.0, 1.0), corner(-1.0, -1.0), corner(1.0, -1.0)];
        unsafe {
            self.device.SetVertexDeclaration(&self.quad_layout)?;
            Ok(self.device.DrawPrimitiveUP(D3DPT_TRIANGLESTRIP, 2, quad.as_ptr().cast(), 24)?)
        }
    }

    /// Создать цели эффекта под размер кадра и раздать их параметрам.
    fn prepare_targets(&self, effect: &Effect, frame: (u32, u32)) -> Result<(), Failure> {
        for plan in &effect.plans {
            let (name, size) = (&plan.parameter.name, plan.size.of(frame));
            if effect.targets.borrow().get(name).is_some_and(|t| t.size == size) {
                continue;
            }
            let target = if plan.depth {
                Target { texture: None, surface: depth_surface(&self.device, size, plan.format, D3DMULTISAMPLE_NONE)?, size }
            } else {
                let usage = D3DUSAGE_RENDERTARGET | if plan.levels == 1 { 0 } else { D3DUSAGE_AUTOGENMIPMAP };
                let levels = u32::from(plan.levels == 1);
                let make = |format| {
                    made(|out| unsafe {
                        let pool = D3DPOOL_DEFAULT;
                        self.device.CreateTexture(size.0, size.1, levels, usage as u32, format, pool, out, std::ptr::null_mut())
                    })
                };
                // Редкий вид точек видеокарта может не уметь.
                let texture = make(plan.format).or_else(|_| make(D3DFMT_A8R8G8B8))?;
                let surface = unsafe { texture.GetSurfaceLevel(0)? };
                unsafe { self.device.ColorFill(&surface, std::ptr::null(), 0)? };
                effect.raw.set_texture(&plan.parameter, Some(&base(&texture)?));
                Target { texture: Some(texture), surface, size }
            };
            effect.targets.borrow_mut().insert(name.clone(), target);
        }
        Ok(())
    }

    fn set_matrices(&self, effect: &Effect, scene: &Scene) {
        for (parameter, role) in &effect.roles {
            if let Role::Matrix { light, .. } = role {
                let (view, projection) = if *light { (scene.light_view, scene.light_projection) } else { (scene.view, scene.projection) };
                effect.raw.set_matrix(parameter, &fx::matrix(role, scene.world, view, projection));
            }
        }
    }

    fn set_viewport(&self, effect: &Effect) {
        let (w, h) = self.viewport.get();
        for (parameter, _) in effect.roles.iter().filter(|(_, r)| *r == Role::Viewport) {
            effect.raw.set(parameter, &[w as f32, h as f32]);
        }
    }

    /// Значения, одинаковые для всего кадра.
    fn set_frame(&self, effect: &Effect, frame: &Frame, scene: &Scene) -> Result<(), Failure> {
        self.set_matrices(effect, scene);
        let raw = &effect.raw;
        let direction = frame.light_direction.normalize_or(Vec3::NEG_Y);
        let [r, g, b] = frame.light_color;
        for (parameter, role) in &effect.roles {
            let point = |v: Vec3, w: f32| raw.set(parameter, &[v.x, v.y, v.z, w]);
            match role {
                Role::Position { light: false } => point(frame.camera.eye(), 1.0),
                Role::Position { light: true } => point(direction * -1e20, 1.0),
                Role::Direction { light: false } => point((frame.camera.target - frame.camera.eye()).normalize_or(Vec3::Z), 0.0),
                Role::Direction { light: true } => point(direction, 0.0),
                Role::Color { what: Color::Diffuse, light: true } => raw.set(parameter, &[0.0, 0.0, 0.0, 1.0]),
                Role::Color { what: Color::Ambient | Color::Specular, light: true } => raw.set(parameter, &[r, g, b, 1.0]),
                Role::Color { what: Color::GroundShadow, .. } => {
                    let [r, g, b] = frame.background.map(|c| c * 0.6);
                    raw.set(parameter, &[r, g, b, 1.0]);
                }
                Role::Viewport => raw.set(parameter, &[frame.width as f32, frame.height as f32]),
                Role::Time { elapsed: true, .. } => raw.set(parameter, &[frame.elapsed]),
                Role::Time { motion, .. } => raw.set(parameter, &[if *motion { frame.motion_time } else { frame.time }]),
                Role::Pointer => raw.set(parameter, &frame.pointer.at),
                Role::Button(i) => raw.set(parameter, &frame.pointer.buttons[*i]),
                Role::Control { object, item } => control(effect, parameter, object, item, frame),
                Role::Texture(Slot::Shadow) => raw.set_texture(parameter, self.shadow.texture.as_ref().map(base).transpose()?.as_ref()),
                Role::Fixed(name) => match name.as_str() {
                    "parthf" => raw.set_flag(parameter, frame.camera.is_flat()),
                    "transp" | "opadd" | "vcol" => raw.set_flag(parameter, false),
                    "VertexCount" => raw.set(parameter, &[self.posed.len() as f32]),
                    "SubsetCount" => raw.set(parameter, &[self.materials.len() as f32]),
                    _ => {}
                },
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

    fn set_material(&self, effect: &Effect, m: &MaterialDesc) {
        let raw = &effect.raw;
        let texture = |key: Option<TextureKey>| key.and_then(|k| self.textures.get(&k));
        let [r, g, b, _] = m.diffuse;
        let solid = |c: [f32; 3]| [c[0], c[1], c[2], 1.0];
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
                        Color::Toon => solid(texture(m.toon).map_or([1.0; 3], |t| t.1)),
                        Color::Edge => m.edge_color,
                        Color::EdgeSize => [m.edge_size; 4],
                        Color::MulTexture => m.tints[0],
                        Color::AddTexture => m.tints[1],
                        Color::MulSphere => m.tints[2],
                        Color::AddSphere => m.tints[3],
                        Color::GroundShadow => continue,
                    };
                    raw.set(parameter, &value);
                }
                Role::Texture(slot) => {
                    let picture = match slot {
                        Slot::Material => m.texture,
                        Slot::Sphere => m.sphere,
                        Slot::Toon => m.toon,
                        Slot::Shadow => continue,
                    };
                    raw.set_texture(parameter, texture(picture).and_then(|t| base(&t.0).ok()).as_ref());
                }
                Role::Fixed(name) => {
                    let on = match name.as_str() {
                        "use_texture" => texture(m.texture).is_some(),
                        "use_spheremap" => texture(m.sphere).is_some(),
                        "use_toon" => texture(m.toon).is_some(),
                        "spadd" => m.sphere_mode == 2,
                        "subtex" | "use_subtexture" => m.sphere_mode == 3,
                        _ => continue,
                    };
                    raw.set_flag(parameter, on);
                }
                _ => {}
            }
        }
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

fn depth_surface(
    device: &IDirect3DDevice9,
    size: (u32, u32),
    format: D3DFORMAT,
    samples: D3DMULTISAMPLE_TYPE,
) -> Result<IDirect3DSurface9, Failure> {
    let none = std::ptr::null_mut();
    made(|out| unsafe { device.CreateDepthStencilSurface(size.0, size.1, format, samples, 0, false, out, none) })
}

fn memory_surface(device: &IDirect3DDevice9, size: (u32, u32), format: D3DFORMAT) -> Result<IDirect3DSurface9, Failure> {
    let none = std::ptr::null_mut();
    made(|out| unsafe { device.CreateOffscreenPlainSurface(size.0, size.1, format, D3DPOOL_SYSTEMMEM, out, none) })
}

/// Прочитать поверхность из памяти без отступов между строками.
fn read(surface: &IDirect3DSurface9, size: (u32, u32), pixel: usize) -> Result<Vec<u8>, Failure> {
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
fn upload(device: &IDirect3DDevice9, width: u32, height: u32, mips: &[Vec<u8>]) -> Result<IDirect3DTexture9, Failure> {
    let none = std::ptr::null_mut();
    let levels = mips.len().max(1) as u32;
    let texture = made(|out| unsafe { device.CreateTexture(width, height, levels, 0, D3DFMT_A8R8G8B8, D3DPOOL_MANAGED, out, none) })?;
    for (level, pixels) in mips.iter().enumerate() {
        let row = (width >> level).max(1) as usize * 4;
        let mut locked = D3DLOCKED_RECT::default();
        // SAFETY: уровень создан этого размера; строк пишется не больше, чем в нём есть.
        unsafe {
            texture.LockRect(level as u32, &mut locked, std::ptr::null(), 0)?;
            for (y, line) in pixels.chunks_exact(row).take((height >> level).max(1) as usize).enumerate() {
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

/// Камера света: охватывает модель с запасом, как карта теней обычного вида.
fn light(frame: &Frame) -> (Mat4, Mat4) {
    let direction = frame.light_direction.normalize_or(Vec3::NEG_Y);
    let (min, max) = frame.bounds;
    let (middle, reach) = ((min + max) * 0.5, min.distance(max).max(0.1) * 0.65);
    let right = direction.cross(if direction.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y }).normalize();
    let up = right.cross(direction);
    let row = |axis: Vec3| axis.extend(-axis.dot(middle));
    let view = Mat4::from_cols(row(right), row(up), row(direction), Vec4::W).transpose();
    let scale = Mat4::from_scale(Vec3::new(1.0 / reach, 1.0 / reach, 0.5 / reach));
    (view, Mat4::from_translation(Vec3::new(0.0, 0.0, 0.5)) * scale)
}

/// Значение из другого объекта сцены. В редакторе есть только сама модель:
/// аксессуары и контроллеры считаются не загруженными.
fn control(effect: &Effect, parameter: &Parameter, object: &str, item: &str, frame: &Frame) {
    let raw = &effect.raw;
    let ours = ["(self)", "(OffscreenOwner)"].contains(&object) || object.eq_ignore_ascii_case(frame.model_name);
    let bone = (frame.bone)(item).filter(|_| ours && !item.is_empty());
    match parameter.kind {
        Kind::Bool => raw.set_flag(parameter, ours),
        Kind::Matrix => raw.set_matrix(parameter, &bone.map_or(Mat4::IDENTITY, |b| b.matrix).to_cols_array()),
        _ => match (bone, item) {
            (Some(b), _) if parameter.columns >= 3 => raw.set(parameter, &[b.position.x, b.position.y, b.position.z, 1.0]),
            // Размер и непрозрачность аксессуара по умолчанию — единица.
            (_, "Si" | "Tr") => raw.set(parameter, &[1.0]),
            (_, "") if parameter.columns == 1 => raw.set(parameter, &[1.0]),
            _ if parameter.columns == 1 => raw.set(parameter, &[(frame.morph)(item).filter(|_| ours).unwrap_or(0.0)]),
            _ => raw.set(parameter, &[0.0, 0.0, 0.0, 1.0]),
        },
    }
}

/// Разобрать собранный эффект и загрузить его картинки. `nested` — эффект
/// для стороннего кадра: свои сторонние кадры ему уже не положены.
fn understand(d3dx: &D3dx, device: &IDirect3DDevice9, raw: crate::d3dx::RawEffect, path: &Path, nested: bool) -> Effect {
    let parameters = raw.parameters();
    let (order, chosen) = fx::standards(&raw, &parameters);
    let mut techniques = fx::techniques(&raw);
    if let Some(at) = chosen.and_then(|name| techniques.iter().position(|t| t.name == name)) {
        techniques.swap(0, at);
    }
    let (mut roles, mut plans, mut animated, mut problems) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for parameter in parameters {
        let notes = Notes::new(&raw, raw.annotations_of(&parameter));
        let mut open = |name: &str| {
            if nested {
                return None;
            }
            let path = fx::beside(path, name);
            match d3dx.effect_from_file(device, &path) {
                Ok(raw) => Some(Rc::new(understand(d3dx, device, raw, &path, true))),
                Err(message) => {
                    problems.push(format!("{name}: {message}"));
                    None
                }
            }
        };
        if let Some(plan) = fx::target(&parameter, &notes, &mut open) {
            plans.push(plan);
            continue;
        }
        if let Some(role) = fx::role(&parameter, &notes) {
            roles.push((parameter, role));
            continue;
        }
        let Some(name) = notes.text("ResourceName").filter(|n| !n.is_empty()) else { continue };
        let file = fx::beside(path, &name);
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
            d3dx.texture(device, &file, levels).and_then(|t| t.cast().map_err(|e| e.message()))
        };
        match loaded {
            Ok(texture) => raw.set_texture(&parameter, Some(&texture)),
            Err(message) => problems.push(format!("{name}: {message}")),
        }
    }
    Effect { raw, path: path.to_owned(), order, roles, techniques, plans, targets: RefCell::default(), animated, problems }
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
