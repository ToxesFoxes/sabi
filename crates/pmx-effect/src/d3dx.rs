//! Вызовы библиотеки D3DX 9. Готовых описаний для Rust у неё нет, поэтому
//! объект эффекта вызывается по номерам методов из `d3dx9effect.h`. Сама
//! библиотека ставится вместе с DirectX 9 (без неё не запускается и MMD), так
//! что она ищется при работе, а не требуется для запуска программы.

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;
use std::ptr::{NonNull, null, null_mut};

use mmd_format::text::decode_sjis;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D9::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{HRESULT, Interface, PCWSTR, s, w};

pub type Handle = *const c_char;
pub type Raw = *mut c_void;

/// Старые эффекты пишут то, что новый компилятор считает ошибкой.
const BACKWARDS_COMPATIBLE: u32 = 1 << 12;
const FILTER_NONE: u32 = 1;
const DEFAULT: u32 = u32::MAX;

type CompilerFromMemory = unsafe extern "system" fn(*const c_void, u32, *const c_void, Raw, u32, *mut Raw, *mut Raw) -> HRESULT;
type EffectFromMemory = unsafe extern "system" fn(Raw, *const c_void, u32, *const c_void, Raw, u32, Raw, *mut Raw, *mut Raw) -> HRESULT;
type TextureFromFile = unsafe extern "system" fn(
    Raw,
    PCWSTR,
    u32,
    u32,
    u32,
    u32,
    D3DFORMAT,
    D3DPOOL,
    u32,
    u32,
    u32,
    *mut c_void,
    *mut c_void,
    *mut Raw,
) -> HRESULT;
type OtherFromFile = unsafe extern "system" fn(Raw, PCWSTR, *mut Raw) -> HRESULT;
type Disassemble = unsafe extern "system" fn(Raw, i32, *mut Raw) -> HRESULT;
type SurfaceFromSurface = unsafe extern "system" fn(Raw, *const c_void, *const RECT, Raw, *const c_void, *const RECT, u32, u32) -> HRESULT;

pub struct D3dx {
    effect_memory: EffectFromMemory,
    texture_file: TextureFromFile,
    cube_file: OtherFromFile,
    volume_file: OtherFromFile,
    surface: SurfaceFromSurface,
    disassemble: Disassemble,
    /// Общие значения эффектов.
    pool: Raw,
}

impl Drop for D3dx {
    fn drop(&mut self) {
        release(self.pool);
    }
}

/// Замены, которые MME делает в тексте эффекта. Номера вершины у Direct3D 9 нет: он лежит в девятой развёртке.
struct Macros([*const c_char; 4]);
// SAFETY: внутри только указатели на строки, живущие всегда.
unsafe impl Sync for Macros {}
static MACROS: Macros = Macros([c"_INDEX".as_ptr(), c"TEXCOORD8".as_ptr(), null(), null()]);

macro_rules! call {
    ($this:expr, $slot:expr, ($($kind:ty),*) $(-> $result:ty)?, $($value:expr),*) => {{
        let this: Raw = $this;
        // SAFETY: у COM-объекта первым лежит указатель на таблицу методов; номер и вид метода взяты из заголовка D3DX.
        #[allow(unused_unsafe, reason = "вызывается и из небезопасных функций")]
        unsafe {
            let table = *this.cast::<*const *const c_void>();
            let method: unsafe extern "system" fn(Raw, $($kind),*) $(-> $result)? = std::mem::transmute(*table.add($slot));
            method(this, $($value),*)
        }
    }};
}

fn release(raw: Raw) {
    if !raw.is_null() {
        call!(raw, 2, () -> u32,);
    }
}

fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain([0]).collect()
}

/// Содержимое буфера D3DX; сам он освобождается.
fn bytes(buffer: Raw) -> Vec<u8> {
    let start = call!(buffer, 3, () -> *const u8,);
    let length = call!(buffer, 4, () -> u32,) as usize;
    // SAFETY: память принадлежит объекту, который ещё жив.
    let out = unsafe { std::slice::from_raw_parts(start, length) }.to_vec();
    release(buffer);
    out
}

/// Чем плох ответ видеокарты. Для кодов Direct3D 9 у системы слов нет, тогда остаётся сам код.
pub(crate) fn explain(code: HRESULT) -> String {
    let words = code.message();
    if words.is_empty() { format!("Direct3D 9 ответил ошибкой {:08X}", code.0) } else { words }
}

/// Сообщение компилятора; объект с ним освобождается.
fn message(errors: Raw, code: HRESULT) -> String {
    if errors.is_null() {
        return explain(code);
    }
    let text = decode(&bytes(errors));
    text.trim_end_matches('\0').trim().to_owned()
}

/// Строки эффектов — в Shift-JIS, а у новых бывают в UTF-8.
pub fn decode(bytes: &[u8]) -> String {
    std::str::from_utf8(bytes).map_or_else(|_| decode_sjis(bytes), str::to_owned)
}

fn text(start: *const c_char) -> String {
    // SAFETY: D3DX отдаёт строки с нулём на конце, живущие вместе с эффектом.
    if start.is_null() { String::new() } else { decode(unsafe { CStr::from_ptr(start) }.to_bytes()) }
}

const MISSING: &str = "не найдена библиотека d3dx9_43.dll: её ставит DirectX End-User Runtime от Microsoft";

/// Компилятор эффектов: ему не нужна видеокарта, и работать он может в любом потоке.
pub struct Builder {
    compiler: CompilerFromMemory,
}

impl Builder {
    pub fn load() -> Result<Self, String> {
        // SAFETY: загружается системная библиотека, и функция описана так же, как в заголовке.
        unsafe {
            let library = LoadLibraryExW(w!("d3dx9_43.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|_| MISSING)?;
            let compiler = GetProcAddress(library, s!("D3DXCreateEffectCompiler")).ok_or(MISSING)?;
            Ok(Self { compiler: std::mem::transmute::<unsafe extern "system" fn() -> isize, CompilerFromMemory>(compiler) })
        }
    }

    /// Собрать текст эффекта в код. `look` видит параметры и аннотации; `include` — объект `ID3DXInclude`.
    pub fn build(&self, source: &[u8], include: Raw, look: impl FnOnce(&RawEffect)) -> Result<Vec<u8>, String> {
        let (mut compiler, mut errors) = (null_mut(), null_mut());
        let macros = MACROS.0.as_ptr().cast();
        // SAFETY: все указатели живут до конца вызова.
        let code = unsafe {
            let (text, length) = (source.as_ptr().cast(), source.len() as u32);
            (self.compiler)(text, length, macros, include, BACKWARDS_COMPATIBLE, &mut compiler, &mut errors)
        };
        // Начало таблицы методов у компилятора и эффекта общее: описания читаются одинаково.
        let compiler = finish(code, compiler, errors)?;
        look(&compiler);
        let (mut binary, mut errors) = (null_mut(), null_mut());
        let code = call!(compiler.raw(), 59, (u32, *mut Raw, *mut Raw) -> HRESULT, BACKWARDS_COMPATIBLE, &mut binary, &mut errors);
        if binary.is_null() || code.is_err() {
            release(binary);
            return Err(message(errors, code));
        }
        release(errors);
        Ok(bytes(binary))
    }
}

impl D3dx {
    pub fn load() -> Result<Self, String> {
        let missing = MISSING;
        // SAFETY: загружается системная библиотека, и её функции описаны выше так же, как в заголовках.
        unsafe {
            let library = LoadLibraryExW(w!("d3dx9_43.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|_| missing)?;
            macro_rules! function {
                ($name:literal, $kind:ty) => {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $kind>(GetProcAddress(library, s!($name)).ok_or(missing)?)
                };
            }
            let make_pool = function!("D3DXCreateEffectPool", unsafe extern "system" fn(*mut Raw) -> HRESULT);
            let mut pool = null_mut();
            let _ = make_pool(&mut pool);
            Ok(Self {
                pool,
                effect_memory: function!("D3DXCreateEffect", EffectFromMemory),
                texture_file: function!("D3DXCreateTextureFromFileExW", TextureFromFile),
                cube_file: function!("D3DXCreateCubeTextureFromFileW", OtherFromFile),
                volume_file: function!("D3DXCreateVolumeTextureFromFileW", OtherFromFile),
                surface: function!("D3DXLoadSurfaceFromSurface", SurfaceFromSurface),
                disassemble: function!("D3DXDisassembleEffect", Disassemble),
            })
        }
    }

    /// Эффект из кода, который отдал [`Builder`].
    pub fn effect_from_code(&self, device: &IDirect3DDevice9, code: &[u8]) -> Result<RawEffect, String> {
        let (mut effect, mut errors) = (null_mut(), null_mut());
        // SAFETY: все указатели живут до конца вызова.
        let code = unsafe {
            (self.effect_memory)(
                device.as_raw(),
                code.as_ptr().cast(),
                code.len() as u32,
                null(),
                null_mut(),
                0,
                self.pool,
                &mut effect,
                &mut errors,
            )
        };
        finish(code, effect, errors)
    }

    pub fn effect_from_source(&self, device: &IDirect3DDevice9, source: &str) -> Result<RawEffect, String> {
        let (mut effect, mut errors) = (null_mut(), null_mut());
        // SAFETY: все указатели живут до конца вызова.
        let code = unsafe {
            (self.effect_memory)(
                device.as_raw(),
                source.as_ptr().cast(),
                source.len() as u32,
                null(),
                null_mut(),
                0,
                null_mut(),
                &mut effect,
                &mut errors,
            )
        };
        finish(code, effect, errors)
    }

    /// Картинка с диска. `levels` = 0 — со всеми уровнями детализации.
    pub fn texture(&self, device: &IDirect3DDevice9, path: &Path, levels: u32) -> Result<IDirect3DTexture9, String> {
        let (name, mut texture) = (wide(path), null_mut());
        // SAFETY: все указатели живут до конца вызова; удачный вызов отдаёт владение текстурой.
        unsafe {
            (self.texture_file)(
                device.as_raw(),
                PCWSTR(name.as_ptr()),
                DEFAULT,
                DEFAULT,
                levels,
                0,
                D3DFMT_UNKNOWN,
                D3DPOOL_MANAGED,
                DEFAULT,
                DEFAULT,
                0,
                null_mut(),
                null_mut(),
                &mut texture,
            )
            .ok()
            .map_err(|e| explain(e.code()))?;
            Ok(IDirect3DTexture9::from_raw(texture))
        }
    }

    /// Кубическая или объёмная картинка.
    pub fn deep_texture(&self, device: &IDirect3DDevice9, path: &Path, cube: bool) -> Result<IDirect3DBaseTexture9, String> {
        let (name, mut texture) = (wide(path), null_mut());
        // SAFETY: как выше; оба вида текстур — наследники базовой.
        unsafe {
            let load = if cube { self.cube_file } else { self.volume_file };
            load(device.as_raw(), PCWSTR(name.as_ptr()), &mut texture).ok().map_err(|e| explain(e.code()))?;
            Ok(IDirect3DBaseTexture9::from_raw(texture))
        }
    }

    /// Код эффекта словами: состояния проходов и команды шейдеров.
    pub fn disassemble(&self, effect: &RawEffect) -> Option<String> {
        let mut buffer = null_mut();
        // SAFETY: эффект жив, а удачный вызов отдаёт владение буфером.
        let code = unsafe { (self.disassemble)(effect.raw(), 0, &mut buffer) };
        if buffer.is_null() || code.is_err() {
            release(buffer);
            return None;
        }
        Some(decode(&bytes(buffer)).trim_end_matches('\0').to_owned())
    }

    /// Переписать картинку в поверхность другого вида.
    pub fn convert(&self, from: &IDirect3DSurface9, to: &IDirect3DSurface9) -> Result<(), String> {
        // SAFETY: обе поверхности живы.
        unsafe { (self.surface)(to.as_raw(), null(), null(), from.as_raw(), null(), null(), FILTER_NONE, 0) }
            .ok()
            .map_err(|e| explain(e.code()))
    }
}

fn finish(code: HRESULT, effect: Raw, errors: Raw) -> Result<RawEffect, String> {
    match NonNull::new(effect) {
        Some(effect) if code.is_ok() => {
            // Удачная сборка тоже может принести предупреждения: они не нужны.
            release(errors);
            Ok(RawEffect(effect))
        }
        _ => Err(message(errors, code)),
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EffectDesc {
    creator: *const c_char,
    parameters: u32,
    techniques: u32,
    functions: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ParameterDesc {
    name: *const c_char,
    semantic: *const c_char,
    class: u32,
    kind: u32,
    rows: u32,
    columns: u32,
    elements: u32,
    annotations: u32,
    struct_members: u32,
    flags: u32,
    bytes: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TechniqueDesc {
    name: *const c_char,
    passes: u32,
    annotations: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PassDesc {
    name: *const c_char,
    annotations: u32,
    vertex: *const u32,
    pixel: *const u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bool,
    Number,
    Matrix,
    Text,
    Texture,
    CubeTexture,
    VolumeTexture,
    Other,
}

/// Типы значений D3DX, которые MME различает.
pub mod code {
    pub const BOOL: u32 = 1;
    pub const INT: u32 = 2;
    pub const FLOAT: u32 = 3;
    pub const TEXTURE: u32 = 5;
    pub const TEXTURE_2D: u32 = 7;
    pub const CUBE: u32 = 9;
}

/// Параметр эффекта или аннотация.
#[derive(Clone, Debug)]
pub struct Parameter {
    pub handle: Handle,
    pub name: String,
    pub semantic: String,
    pub kind: Kind,
    /// Тип, как его называет D3DX: см. [`code`].
    pub code: u32,
    /// Сколько чисел в одном значении и сколько всего вместе с элементами массива.
    pub columns: u32,
    pub numbers: u32,
    /// Значение общее у всех эффектов, где есть параметр с таким именем.
    pub shared: bool,
    pub(crate) annotations: u32,
}

/// Собранный эффект.
pub struct RawEffect(NonNull<c_void>);

impl Drop for RawEffect {
    fn drop(&mut self) {
        release(self.0.as_ptr());
    }
}

impl RawEffect {
    fn raw(&self) -> Raw {
        self.0.as_ptr()
    }

    fn describe(&self, handle: Handle) -> Option<Parameter> {
        if handle.is_null() {
            return None;
        }
        // SAFETY: описание — простая структура, нули для неё допустимы.
        let mut d: ParameterDesc = unsafe { std::mem::zeroed() };
        call!(self.raw(), 4, (Handle, *mut ParameterDesc) -> HRESULT, handle, &mut d).ok().ok()?;
        Some(Parameter {
            handle,
            name: text(d.name),
            semantic: text(d.semantic).to_uppercase(),
            kind: match (d.class, d.kind) {
                (2 | 3, _) => Kind::Matrix,
                (_, 1) => Kind::Bool,
                (_, 2 | 3) => Kind::Number,
                (_, 4) => Kind::Text,
                (_, 5..=7) => Kind::Texture,
                (_, 8) => Kind::VolumeTexture,
                (_, 9) => Kind::CubeTexture,
                _ => Kind::Other,
            },
            code: d.kind,
            columns: d.columns,
            numbers: d.rows * d.columns * d.elements.max(1),
            shared: d.flags & 1 != 0,
            annotations: d.annotations,
        })
    }

    fn counts(&self) -> (u32, u32) {
        // SAFETY: как выше.
        let mut d: EffectDesc = unsafe { std::mem::zeroed() };
        let code = call!(self.raw(), 3, (*mut EffectDesc) -> HRESULT, &mut d);
        if code.is_ok() { (d.parameters, d.techniques) } else { (0, 0) }
    }

    pub fn parameters(&self) -> Vec<Parameter> {
        (0..self.counts().0).filter_map(|i| self.describe(call!(self.raw(), 8, (Handle, u32) -> Handle, null(), i))).collect()
    }

    pub fn parameter(&self, name: &str) -> Option<Parameter> {
        let name = CString::new(name).ok()?;
        self.describe(call!(self.raw(), 9, (Handle, *const c_char) -> Handle, null(), name.as_ptr()))
    }

    fn annotations(&self, owner: Handle, count: u32) -> Vec<Parameter> {
        (0..count).filter_map(|i| self.describe(call!(self.raw(), 18, (Handle, u32) -> Handle, owner, i))).collect()
    }

    pub fn annotations_of(&self, parameter: &Parameter) -> Vec<Parameter> {
        self.annotations(parameter.handle, parameter.annotations)
    }

    /// Техники: ручка, имя, аннотации и проходы — имя и аннотации каждого.
    #[allow(clippy::type_complexity, reason = "разбирается в одном месте")]
    pub fn techniques(&self) -> Vec<(Handle, String, Vec<Parameter>, Vec<(String, Vec<Parameter>)>)> {
        (0..self.counts().1)
            .filter_map(|i| {
                let handle = call!(self.raw(), 12, (u32) -> Handle, i);
                // SAFETY: простые структуры из чисел и указателей.
                let mut d: TechniqueDesc = unsafe { std::mem::zeroed() };
                call!(self.raw(), 5, (Handle, *mut TechniqueDesc) -> HRESULT, handle, &mut d).ok().ok()?;
                let passes = (0..d.passes)
                    .map(|n| {
                        let pass = call!(self.raw(), 14, (Handle, u32) -> Handle, handle, n);
                        // SAFETY: как выше.
                        let mut p: PassDesc = unsafe { std::mem::zeroed() };
                        let _ = call!(self.raw(), 6, (Handle, *mut PassDesc) -> HRESULT, pass, &mut p);
                        (text(p.name), self.annotations(pass, p.annotations))
                    })
                    .collect();
                Some((handle, text(d.name), self.annotations(handle, d.annotations), passes))
            })
            .collect()
    }

    /// Берётся ли за технику видеокарта.
    pub fn is_valid(&self, technique: Handle) -> bool {
        call!(self.raw(), 60, (Handle) -> HRESULT, technique).is_ok()
    }

    /// Самая новая модель шейдеров в технике: вершинных и точечных.
    pub fn shaders(&self, technique: Handle) -> [u32; 2] {
        // SAFETY: простые структуры из чисел и указателей.
        let mut d: TechniqueDesc = unsafe { std::mem::zeroed() };
        let _ = call!(self.raw(), 5, (Handle, *mut TechniqueDesc) -> HRESULT, technique, &mut d);
        (0..d.passes).fold([0; 2], |most, i| {
            let pass = call!(self.raw(), 14, (Handle, u32) -> Handle, technique, i);
            // SAFETY: как выше.
            let mut p: PassDesc = unsafe { std::mem::zeroed() };
            let _ = call!(self.raw(), 6, (Handle, *mut PassDesc) -> HRESULT, pass, &mut p);
            // SAFETY: код шейдера живёт вместе с эффектом и начинается со своей версии.
            let version = |code: *const u32| if code.is_null() { 0 } else { 0xFFFF & unsafe { *code } };
            [most[0].max(version(p.vertex)), most[1].max(version(p.pixel))]
        })
    }

    pub fn string(&self, handle: Handle) -> String {
        let mut start = null();
        let _ = call!(self.raw(), 51, (Handle, *mut *const c_char) -> HRESULT, handle, &mut start);
        text(start)
    }

    pub fn numbers(&self, parameter: &Parameter) -> Vec<f32> {
        let mut out = vec![0f32; parameter.numbers as usize];
        let _ = call!(self.raw(), 33, (Handle, *mut f32, u32) -> HRESULT, parameter.handle, out.as_mut_ptr(), parameter.numbers);
        out
    }

    /// Записать числа: лишние отбрасываются, недостающие остаются прежними.
    pub fn set(&self, parameter: &Parameter, values: &[f32]) {
        let count = parameter.numbers.min(values.len() as u32);
        let _ = call!(self.raw(), 32, (Handle, *const f32, u32) -> HRESULT, parameter.handle, values.as_ptr(), count);
    }

    pub fn set_flag(&self, parameter: &Parameter, on: bool) {
        let _ = call!(self.raw(), 22, (Handle, i32) -> HRESULT, parameter.handle, i32::from(on));
    }

    /// Матрица в порядке Direct3D: строка за строкой, вектор умножается слева.
    pub fn set_matrix(&self, parameter: &Parameter, rows: &[f32; 16]) {
        let _ = call!(self.raw(), 38, (Handle, *const [f32; 16]) -> HRESULT, parameter.handle, rows);
    }

    pub fn set_texture(&self, parameter: &Parameter, texture: Option<&IDirect3DBaseTexture9>) {
        let raw = texture.map_or(null_mut(), Interface::as_raw);
        let _ = call!(self.raw(), 52, (Handle, Raw) -> HRESULT, parameter.handle, raw);
    }

    /// Выполнить `draw` с состояниями прохода; прежние состояния потом возвращаются.
    pub fn with_pass(&self, technique: Handle, pass: usize, draw: impl FnOnce()) {
        let mut passes = 0u32;
        let ready = call!(self.raw(), 58, (Handle) -> HRESULT, technique).is_ok()
            && call!(self.raw(), 63, (*mut u32, u32) -> HRESULT, &mut passes, 0).is_ok();
        if !ready {
            return;
        }
        if call!(self.raw(), 64, (u32) -> HRESULT, pass as u32).is_ok() {
            draw();
            let _ = call!(self.raw(), 66, () -> HRESULT,);
        }
        let _ = call!(self.raw(), 67, () -> HRESULT,);
    }
}
