//! Значок окна и кнопки на панели задач: тёмный, а при светлой панели — яркий.

/// Значок для запуска окна. В Windows пустой: настоящий ставит [`put_on`], и eframe не должен его перекрыть.
pub fn at_start(picture: impl FnOnce() -> egui::IconData) -> egui::IconData {
    if cfg!(windows) { egui::IconData::default() } else { picture() }
}

/// Светлая ли панель задач. Это отдельная настройка: окна программ могут быть светлыми при тёмной панели.
#[cfg(windows)]
fn light_taskbar() -> bool {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::w;
    let (mut light, mut size) = (0u32, 4u32);
    // SAFETY: путь и имя — постоянные строки, ответ умещается в четыре байта, как и сказано в `size`.
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&raw mut size),
        )
    };
    found.is_ok() && light != 0
}

/// Поставить окну значок под цвет панели задач. Оба лежат в .exe (version.rs); где их нет, окно остаётся как было.
#[cfg(windows)]
pub(crate) fn put_on(window: windows::Win32::Foundation::HWND) {
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, SM_CXICON, SM_CXSMICON, SendMessageW, WM_SETICON,
    };
    /// Загруженные значки: большой и малый тёмные, большой и малый яркие. С LR_SHARED оба размера вышли бы одним.
    static LOADED: [AtomicIsize; 4] = [const { AtomicIsize::new(0) }; 4];
    let light = usize::from(light_taskbar());
    for (place, (kind, side)) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)].into_iter().enumerate() {
        let kept = &LOADED[light * 2 + place];
        // SAFETY: значок живёт до конца программы, окно создано этим же потоком.
        unsafe {
            if kept.load(Ordering::Relaxed) == 0 {
                let side = GetSystemMetrics(side);
                let name = windows::core::PCWSTR((light + 1) as *const u16);
                let Ok(program) = GetModuleHandleW(None) else { return };
                let Ok(icon) = LoadImageW(Some(program.into()), name, IMAGE_ICON, side, side, LR_DEFAULTCOLOR) else { return };
                kept.store(icon.0 as isize, Ordering::Relaxed);
            }
            SendMessageW(window, WM_SETICON, Some(WPARAM(kind as usize)), Some(LPARAM(kept.load(Ordering::Relaxed))));
        }
    }
}
