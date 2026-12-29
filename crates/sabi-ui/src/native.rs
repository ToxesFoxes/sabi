//! То, что прежние виды просят прямо у Windows: окна сообщений, хозяин отдельных окон, середина экрана.
//! Без Windows и в проверках всё это молча не делается, а сообщения рисует сама программа.

use std::sync::atomic::{AtomicIsize, Ordering};

/// Главное окно программы; ноль — его нет.
static MAIN: AtomicIsize = AtomicIsize::new(0);

/// Назвать главное окно: `HWND` числом.
pub fn set_main(window: isize) {
    MAIN.store(window, Ordering::Relaxed);
}

pub fn has_main() -> bool {
    cfg!(windows) && MAIN.load(Ordering::Relaxed) != 0
}

/// Видна ли на каком-нибудь экране полоса с названием у окна, стоящего здесь: монитор могли отключить.
#[cfg(windows)]
pub fn is_on_screen([x, y]: [f32; 2], width: f32) -> bool {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect};
    let strip = RECT { left: x as i32 + 60, top: y as i32 + 4, right: (x + width) as i32 - 60, bottom: y as i32 + 24 };
    // SAFETY: прямоугольник живёт до конца вызова.
    !unsafe { MonitorFromRect(&strip, MONITOR_DEFAULTTONULL) }.is_invalid()
}

#[cfg(not(windows))]
pub fn is_on_screen(_: [f32; 2], _: f32) -> bool {
    true
}

/// Окно сообщения Windows. `question` — с кнопкой «Отмена». `None` — главного окна нет, спросить некому.
#[cfg(windows)]
pub fn message(title: &str, text: &str, question: bool) -> Option<bool> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{IDOK, MB_OK, MB_OKCANCEL, MessageBoxW};
    use windows::core::HSTRING;
    if !has_main() {
        return None;
    }
    let owner = HWND(MAIN.load(Ordering::Relaxed) as *mut _);
    let kind = if question { MB_OKCANCEL } else { MB_OK };
    // SAFETY: строки живут до конца вызова, а главное окно — до конца программы.
    Some(unsafe { MessageBoxW(Some(owner), &HSTRING::from(text), &HSTRING::from(title), kind) } == IDOK)
}

#[cfg(not(windows))]
pub fn message(_: &str, _: &str, _: bool) -> Option<bool> {
    None
}

/// Звук Windows, как после Ctrl+S в MMD.
pub fn beep() {
    #[cfg(windows)]
    if has_main() {
        use windows::Win32::System::Diagnostics::Debug::MessageBeep;
        use windows::Win32::UI::WindowsAndMessaging::MB_OK;
        // SAFETY: у вызова нет условий.
        let _ = unsafe { MessageBeep(MB_OK) };
    }
}

/// Насколько мышь ушла от места `anchor`: указатель тут же ставится обратно, поэтому тянуть можно без конца.
/// Без `anchor` место берётся нынешнее. Возвращает место и путь; `None` — без главного окна.
#[cfg(windows)]
pub fn tug(anchor: Option<(i32, i32)>) -> Option<((i32, i32), (f32, f32))> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, SetCursorPos};
    if !has_main() {
        return None;
    }
    let mut now = POINT::default();
    // SAFETY: `now` живёт до конца вызова.
    unsafe { GetCursorPos(&raw mut now) }.ok()?;
    let Some((x, y)) = anchor else { return Some(((now.x, now.y), (0.0, 0.0))) };
    if (now.x, now.y) != (x, y) {
        // SAFETY: у вызова нет условий.
        let _ = unsafe { SetCursorPos(x, y) };
    }
    Some(((x, y), ((now.x - x) as f32, (now.y - y) as f32)))
}

#[cfg(not(windows))]
pub fn tug(_: Option<(i32, i32)>) -> Option<((i32, i32), (f32, f32))> {
    None
}

/// Нажата ли клавиша цифрового блока с этой цифрой: обычная строка цифр ему не ровня.
/// `None` — спросить некого, и подойдёт любая.
#[cfg(windows)]
pub fn numpad(digit: u8) -> Option<bool> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_NUMPAD0};
    // SAFETY: у вызова нет условий.
    has_main().then(|| unsafe { GetKeyState(i32::from(VK_NUMPAD0.0) + i32::from(digit)) } < 0)
}

#[cfg(not(windows))]
pub fn numpad(_: u8) -> Option<bool> {
    None
}

/// Сделать главное окно хозяином отдельного окна с таким заголовком: оно всегда выше главного,
/// и на панели задач его нет. Возвращает, нашлось ли окно.
#[cfg(windows)]
pub fn adopt(title: &str) -> bool {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumThreadWindows, GWL_EXSTYLE, GWLP_HWNDPARENT, GetWindowLongPtrW, GetWindowTextW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WS_EX_DLGMODALFRAME,
    };
    use windows::core::BOOL;

    struct Search {
        title: Vec<u16>,
        found: Option<HWND>,
    }
    unsafe extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: сюда приходит ссылка на `Search`, живущая до конца перебора.
        let search = unsafe { &mut *(search.0 as *mut Search) };
        let mut text = [0u16; 512];
        // SAFETY: размер буфера известен вызову.
        let length = unsafe { GetWindowTextW(window, &mut text) } as usize;
        if window.0 as isize != MAIN.load(Ordering::Relaxed) && text[..length] == search.title[..] {
            search.found = Some(window);
            return BOOL(0);
        }
        BOOL(1)
    }
    if !has_main() {
        return true;
    }
    let mut search = Search { title: title.encode_utf16().take(511).collect(), found: None };
    // SAFETY: перебор идёт сейчас же, пока `search` жив; хозяин — окно этого же потока.
    unsafe {
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(look), LPARAM(&raw mut search as isize));
        if let Some(window) = search.found {
            SetWindowLongPtrW(window, GWLP_HWNDPARENT, MAIN.load(Ordering::Relaxed));
            // У окон-диалогов нет значка слева от названия.
            SetWindowLongPtrW(window, GWL_EXSTYLE, GetWindowLongPtrW(window, GWL_EXSTYLE) | WS_EX_DLGMODALFRAME.0 as isize);
            let still = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
            let _ = SetWindowPos(window, None, 0, 0, 0, 0, still);
        }
    }
    search.found.is_some()
}

#[cfg(not(windows))]
pub fn adopt(_: &str) -> bool {
    true
}

/// Середина рабочей части экрана, на котором стоит главное окно, в точках экрана.
#[cfg(windows)]
pub fn middle() -> Option<[f32; 2]> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    if !has_main() {
        return None;
    }
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: размер записи указан, сама она живёт до конца вызова.
    let known =
        unsafe { GetMonitorInfoW(MonitorFromWindow(HWND(MAIN.load(Ordering::Relaxed) as *mut _), MONITOR_DEFAULTTONEAREST), &mut info) };
    let r = info.rcWork;
    known.as_bool().then(|| [(r.left + r.right) as f32 * 0.5, (r.top + r.bottom) as f32 * 0.5])
}

#[cfg(not(windows))]
pub fn middle() -> Option<[f32; 2]> {
    None
}
