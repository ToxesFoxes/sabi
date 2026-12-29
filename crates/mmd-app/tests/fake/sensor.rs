//! Поддельная `DxOpenNI.dll` для теста: те же имена функций, а вместо человека — застывшая поза.
//! Собирается самим тестом, в программу не входит.

use std::ffi::{CStr, c_char, c_void};
use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering::Relaxed};

static TEXTURE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static FRAMES: AtomicU32 = AtomicU32::new(0);

unsafe fn method<T: Copy>(object: *mut c_void, index: usize) -> T {
    unsafe { std::mem::transmute_copy(&*(*object.cast::<*const *const c_void>()).add(index)) }
}

#[unsafe(export_name = "?OpenNIInit@@YG_NPAUHWND__@@_NPAUIDirect3DDevice9@@PA_WPAD@Z")]
unsafe extern "system" fn init(_: isize, _: bool, device: *mut c_void, folder: *const u16, oni: *const c_char) -> bool {
    type Create =
        unsafe extern "system" fn(*mut c_void, u32, u32, u32, u32, u32, u32, *mut *mut c_void, *mut c_void) -> i32;
    type Lock = unsafe extern "system" fn(*mut c_void, u32, *mut (i32, *mut u8), *const c_void, u32) -> i32;
    type Unlock = unsafe extern "system" fn(*mut c_void, u32) -> i32;
    unsafe {
        if *folder == 0 || !oni.is_null() && !std::path::Path::new(CStr::from_ptr(oni).to_str().unwrap()).is_file() {
            return false;
        }
        let mut texture = std::ptr::null_mut();
        // 1024×512, A8R8G8B8, D3DPOOL_MANAGED.
        if method::<Create>(device, 23)(device, 1024, 512, 1, 0, 21, 1, &mut texture, std::ptr::null_mut()) != 0 {
            return false;
        }
        let mut locked = (0, std::ptr::null_mut());
        if method::<Lock>(texture, 19)(texture, 0, &mut locked, std::ptr::null(), 0) != 0 {
            return false;
        }
        for y in 0..512 {
            for x in 0..1024 {
                let red = [0u8, 0, 255, 200];
                locked.1.add(y * locked.0 as usize + x * 4).cast::<[u8; 4]>().write_unaligned(red);
            }
        }
        method::<Unlock>(texture, 20)(texture, 0);
        TEXTURE.store(texture, Relaxed);
    }
    FRAMES.store(0, Relaxed);
    true
}

#[unsafe(export_name = "?OpenNIClean@@YGXXZ")]
unsafe extern "system" fn clean() {
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    let texture = TEXTURE.swap(std::ptr::null_mut(), Relaxed);
    if !texture.is_null() {
        unsafe { method::<Release>(texture, 2)(texture) };
    }
}

#[unsafe(export_name = "?OpenNIDrawDepthMap@@YGX_N@Z")]
unsafe extern "system" fn draw(_: bool) {
    FRAMES.fetch_add(1, Relaxed);
}

#[unsafe(export_name = "?OpenNIDepthTexture@@YGXPAPAUIDirect3DTexture9@@@Z")]
unsafe extern "system" fn texture(out: *mut *mut c_void) {
    unsafe { *out = TEXTURE.load(Relaxed) };
}

#[unsafe(export_name = "?OpenNIIsTracking@@YGXPA_N@Z")]
unsafe extern "system" fn tracking(out: *mut bool) {
    // Человека датчик находит не сразу.
    unsafe { *out = FRAMES.load(Relaxed) > 2 };
}

#[unsafe(export_name = "?OpenNIGetVersion@@YGXPAM@Z")]
unsafe extern "system" fn version(out: *mut f32) {
    unsafe { *out = 1.5 };
}

#[unsafe(export_name = "?OpenNIGetSkeltonJointPosition@@YGXHPAUD3DXVECTOR3@@@Z")]
unsafe extern "system" fn joint(index: i32, out: *mut [f32; 3]) {
    let at = match index {
        0 => [90.0, 200.0, 0.0],
        1 => [0.0, 500.0, 0.0],
        2 => [0.0, 700.0, 0.0],
        // Плечо, локоть и кисть: одна рука поднята, другая в сторону.
        3 => [-180.0, 480.0, 0.0],
        4 => [-180.0, 760.0, 0.0],
        5 => [-180.0, 1000.0, 0.0],
        6 => [180.0, 480.0, 0.0],
        7 => [450.0, 480.0, 0.0],
        8 => [700.0, 480.0, 0.0],
        9 => [-90.0, 0.0, 0.0],
        10 => [-90.0, -400.0, 0.0],
        11 => [-90.0, -800.0, 0.0],
        12 => [90.0, 0.0, 0.0],
        13 => [90.0, -400.0, 0.0],
        14 => [90.0, -800.0, 0.0],
        15 => [0.0, 100.0, 0.0],
        _ => [0.0, -999.0, 0.0],
    };
    unsafe { *out = at };
}
