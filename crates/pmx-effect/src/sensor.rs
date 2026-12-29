//! Датчик Kinect через `DxOpenNI.dll` — библиотеку, которую просит MMD. Она рисует глубину в текстуру
//! Direct3D 9 и отдаёт суставы человека, поэтому устройство для неё создаётся здесь.

use std::ffi::{c_char, c_void};
use std::mem::transmute;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::Globalization::{CP_ACP, WideCharToMultiByte};
use windows::Win32::Graphics::Direct3D9::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{Interface, PCSTR, PCWSTR, s};

use crate::d3dx::D3dx;
use crate::engine;

/// Функция, о которой известно только имя.
type Found = unsafe extern "system" fn() -> isize;
type Init = unsafe extern "system" fn(isize, bool, *mut c_void, *const u16, *const c_char) -> bool;
type Clean = unsafe extern "system" fn();
type Draw = unsafe extern "system" fn(bool);
type Texture = unsafe extern "system" fn(*mut *mut c_void);
type Joint = unsafe extern "system" fn(i32, *mut [f32; 3]);
type Tracking = unsafe extern "system" fn(*mut bool);
type Version = unsafe extern "system" fn(*mut f32);

/// Почему датчик не заработал. О каждом случае MMD говорит своими словами.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refusal {
    /// Библиотека не загрузилась: обычно не установлен OpenNI.
    Broken,
    /// В библиотеке нет нужных функций.
    Old,
    /// Версия не 1.30, 1.40 и не 1.50.
    Version,
    /// Библиотека сама отказалась и сама об этом сказала.
    Silent,
}

pub struct Sensor {
    library: HMODULE,
    clean: Clean,
    draw: Draw,
    texture: Texture,
    joint: Joint,
    tracking: Tracking,
    /// 13, 14 или 15: чем новее, тем больше суставов.
    pub version: u8,
    device: IDirect3DDevice9,
    d3dx: D3dx,
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

/// Путь в кодировке системы: другого библиотека не понимает.
fn narrow(path: &Path) -> Vec<u8> {
    let wide = wide(path);
    // SAFETY: первый вызов только считает длину, второй пишет в буфер этой длины.
    unsafe {
        let size = WideCharToMultiByte(CP_ACP, 0, &wide, None, PCSTR::null(), None);
        let mut out = vec![0u8; size.max(1) as usize];
        WideCharToMultiByte(CP_ACP, 0, &wide, Some(&mut out), PCSTR::null(), None);
        out
    }
}

/// Библиотека, которая выгружается, если до датчика дело не дошло.
struct Loaded(HMODULE);

impl Drop for Loaded {
    fn drop(&mut self) {
        // SAFETY: модуль загружен здесь же, и его функции больше никто не зовёт.
        let _ = unsafe { FreeLibrary(self.0) };
    }
}

impl Sensor {
    /// Включить датчик или запись `.oni`. `folder` — папка программы, `window` — её главное окно.
    pub fn open(library: &Path, folder: &Path, oni: Option<&Path>, window: isize, english: bool) -> Result<Self, Refusal> {
        // SAFETY: функции берутся по именам, в которых записаны их параметры; указатели живут до конца вызовов.
        unsafe {
            let loaded = Loaded(LoadLibraryW(PCWSTR(wide(library).as_ptr())).map_err(|_| Refusal::Broken)?);
            let find = |name: PCSTR| GetProcAddress(loaded.0, name).ok_or(Refusal::Old);
            let init = transmute::<Found, Init>(find(s!("?OpenNIInit@@YG_NPAUHWND__@@_NPAUIDirect3DDevice9@@PA_WPAD@Z"))?);
            let clean = transmute::<Found, Clean>(find(s!("?OpenNIClean@@YGXXZ"))?);
            let draw = transmute::<Found, Draw>(find(s!("?OpenNIDrawDepthMap@@YGX_N@Z"))?);
            let texture = transmute::<Found, Texture>(find(s!("?OpenNIDepthTexture@@YGXPAPAUIDirect3DTexture9@@@Z"))?);
            let joint = transmute::<Found, Joint>(find(s!("?OpenNIGetSkeltonJointPosition@@YGXHPAUD3DXVECTOR3@@@Z"))?);
            let tracking = transmute::<Found, Tracking>(find(s!("?OpenNIIsTracking@@YGXPA_N@Z"))?);
            let version = transmute::<Found, Version>(find(s!("?OpenNIGetVersion@@YGXPAM@Z"))?);
            let mut number = 0.0;
            version(&mut number);
            let version = [(1.3, 13), (1.4, 14), (1.5, 15)].into_iter().find(|v| v.0 == number).ok_or(Refusal::Version)?.1;
            let device = engine::device().map_err(|_| Refusal::Silent)?;
            let d3dx = D3dx::load().map_err(|_| Refusal::Silent)?;
            let (folder, oni) = (wide(folder), oni.map(narrow));
            let oni = oni.as_ref().map_or(std::ptr::null(), |o| o.as_ptr().cast());
            if !init(window, english, device.as_raw(), folder.as_ptr(), oni) {
                return Err(Refusal::Silent);
            }
            let library = loaded.0;
            std::mem::forget(loaded);
            Ok(Self { library, clean, draw, texture, joint, tracking, version, device, d3dx })
        }
    }

    /// Видит ли датчик человека целиком.
    pub fn is_tracking(&self) -> bool {
        let mut on = false;
        // SAFETY: функция пишет один байт.
        unsafe { (self.tracking)(&mut on) };
        on
    }

    /// Взять следующий кадр. `wait` — дождаться нового.
    pub fn next(&self, wait: bool) {
        // SAFETY: библиотека включена, пока жив датчик.
        unsafe { (self.draw)(wait) };
    }

    /// Место сустава в миллиметрах; y = -999 — сустав потерян.
    pub fn joint(&self, index: i32) -> [f32; 3] {
        let mut at = [0.0, -999.0, 0.0];
        // SAFETY: функция пишет три числа.
        unsafe { (self.joint)(index, &mut at) };
        at
    }

    /// Картинка глубины с человеком: размер и точки RGBA. От текстуры MMD показывает 5/8 ширины и 15/16 высоты.
    pub fn picture(&self) -> Option<([usize; 2], Vec<u8>)> {
        // SAFETY: текстура принадлежит библиотеке и живёт дольше этого вызова, поверхности — свои.
        unsafe {
            let mut raw = std::ptr::null_mut();
            (self.texture)(&mut raw);
            let level = IDirect3DTexture9::from_raw_borrowed(&raw)?.GetSurfaceLevel(0).ok()?;
            let mut about = D3DSURFACE_DESC::default();
            level.GetDesc(&mut about).ok()?;
            let size = (about.Width, about.Height);
            let copy = engine::memory_surface(&self.device, size, D3DFMT_A8R8G8B8).ok()?;
            if self.d3dx.convert(&level, &copy).is_err() {
                // Текстуру в видеопамяти сперва перерисовывает видеокарта.
                let target = engine::color_surface(&self.device, size, D3DFMT_A8R8G8B8, D3DMULTISAMPLE_NONE).ok()?;
                self.device.StretchRect(&level, std::ptr::null(), &target, std::ptr::null(), D3DTEXF_NONE).ok()?;
                self.device.GetRenderTargetData(&target, &copy).ok()?;
            }
            let pixels = engine::read(&copy, size, 4).ok()?;
            let shown = [size.0 as usize * 5 / 8, size.1 as usize * 15 / 16];
            let rows = pixels.chunks_exact(size.0 as usize * 4).take(shown[1]);
            let points = rows.flat_map(|row| row[..shown[0] * 4].as_chunks::<4>().0).flat_map(|[b, g, r, a]| [*r, *g, *b, *a]);
            Some((shown, points.collect()))
        }
    }
}

impl Drop for Sensor {
    fn drop(&mut self) {
        // SAFETY: после выключения функции библиотеки больше не вызываются.
        unsafe {
            (self.clean)();
            let _ = FreeLibrary(self.library);
        }
    }
}
