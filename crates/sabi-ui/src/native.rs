//! То, что прежние виды просят прямо у Windows: окна сообщений, хозяин отдельных окон, середина экрана.
//! Без Windows и в проверках всё это молча не делается, а сообщения рисует сама программа.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

/// Главное окно программы; ноль — его нет.
static MAIN: AtomicIsize = AtomicIsize::new(0);

/// Назвать главное окно: `HWND` числом.
pub fn set_main(window: isize) {
    MAIN.store(window, Ordering::Relaxed);
    #[cfg(windows)]
    // SAFETY: главное окно создано этим же потоком, обработчик живёт всё время работы программы.
    unsafe {
        let window = windows::Win32::Foundation::HWND(window as *mut _);
        let _ = windows::Win32::UI::Shell::SetWindowSubclass(window, Some(watching), 0x5ab2, 0);
        crate::emblem::put_on(window);
    }
}

/// Какой клавишей набрали каждую цифру в последний раз: `true` — на цифровом блоке.
static ON_PAD: [AtomicBool; 10] = [const { AtomicBool::new(false) }; 10];

thread_local! {
    /// Клавиши главного окна, за которыми ещё не пришли: нажата ли и её номер в Windows с Shift, Ctrl и Alt.
    static KEYS: std::cell::RefCell<Vec<(bool, u32)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Запомнить клавишу. Если за ними никто не приходит, старые забываются.
pub fn note_key(down: bool, code: u32) {
    KEYS.with_borrow_mut(|keys| {
        if keys.len() >= 64 {
            keys.remove(0);
        }
        keys.push((down, code));
    });
}

/// Забрать клавиши, нажатые с прошлого раза. Здесь есть и те, о которых молчит egui, и цифровой блок отличим.
pub fn take_keys() -> Vec<(bool, u32)> {
    KEYS.take()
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

/// Пока это живо, окна программы не просят перерисовки. Windows показывает окно с вопросом, только когда в очереди
/// пусто, а winit, занятый кадром, повторяет просьбу без конца: вопрос так и остался бы невидимым.
#[cfg(windows)]
struct Hush(Vec<windows::Win32::Foundation::HWND>);

#[cfg(windows)]
impl Hush {
    const ID: usize = 0x5ab1;

    fn new() -> Self {
        use windows::Win32::UI::Shell::SetWindowSubclass;
        let mut own = own_windows();
        // SAFETY: это окна этого же потока, обработчик живёт всё время работы программы.
        own.retain(|w| unsafe { SetWindowSubclass(*w, Some(hushed), Self::ID, 0) }.as_bool());
        Self(own)
    }
}

#[cfg(windows)]
unsafe extern "system" fn hushed(
    window: windows::Win32::Foundation::HWND,
    message: u32,
    w: windows::Win32::Foundation::WPARAM,
    l: windows::Win32::Foundation::LPARAM,
    _: usize,
    _: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Graphics::Gdi::ValidateRect;
    use windows::Win32::UI::{Shell::DefSubclassProc, WindowsAndMessaging::WM_PAINT};
    // SAFETY: окно и параметры сообщения прислала сама Windows.
    unsafe {
        if message == WM_PAINT {
            let _ = ValidateRect(Some(window), None);
            return Default::default();
        }
        DefSubclassProc(window, message, w, l)
    }
}

#[cfg(windows)]
impl Drop for Hush {
    fn drop(&mut self) {
        use windows::Win32::Graphics::Gdi::InvalidateRect;
        use windows::Win32::UI::Shell::RemoveWindowSubclass;
        for window in &self.0 {
            // SAFETY: номера окон этого потока; у закрывшегося вызовы просто не удадутся.
            unsafe {
                let _ = RemoveWindowSubclass(*window, Some(hushed), Self::ID);
                let _ = InvalidateRect(Some(*window), None, false);
            }
        }
    }
}

/// Кнопки окна сообщения. Подписывает их сама Windows, на своём языке.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Buttons {
    Ok,
    OkCancel,
    YesNo,
}

/// Значок слева от текста.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sign {
    None,
    Question,
    Warning,
}

/// Окно сообщения Windows над тем окном, где сейчас работают. `None` — главного окна нет, спросить некому.
#[cfg(windows)]
pub fn ask(title: &str, text: &str, buttons: Buttons, sign: Sign) -> Option<bool> {
    use windows::Win32::UI::WindowsAndMessaging::{
        IDOK, IDYES, MB_ICONQUESTION, MB_ICONWARNING, MB_OK, MB_OKCANCEL, MB_YESNO, MessageBoxW,
    };
    use windows::core::HSTRING;
    let modal = Modal::new()?;
    let buttons = match buttons {
        Buttons::Ok => MB_OK,
        Buttons::OkCancel => MB_OKCANCEL,
        Buttons::YesNo => MB_YESNO,
    };
    let sign = match sign {
        Sign::None => MB_OK,
        Sign::Question => MB_ICONQUESTION,
        Sign::Warning => MB_ICONWARNING,
    };
    // SAFETY: строки живут до конца вызова, окно-хозяин принадлежит этому же потоку и само за это время не закроется.
    let answer = unsafe { MessageBoxW(Some(modal.owner), &HSTRING::from(text), &HSTRING::from(title), buttons | sign) };
    Some(answer == IDOK || answer == IDYES)
}

#[cfg(not(windows))]
pub fn ask(_: &str, _: &str, _: Buttons, _: Sign) -> Option<bool> {
    None
}

/// Пока это живо, программа ждёт ответа в окне самой Windows.
#[cfg(windows)]
pub(crate) struct Modal {
    /// Окно, где сейчас работают.
    pub owner: windows::Win32::Foundation::HWND,
    _hush: Hush,
    _wait: Wait,
}

#[cfg(windows)]
impl Modal {
    /// `None` — главного окна нет.
    pub fn new() -> Option<Self> {
        use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
        let main = windows::Win32::Foundation::HWND(main()? as *mut _);
        // SAFETY: у вызова нет условий, он только называет окно этого потока.
        let active = unsafe { GetActiveWindow() };
        let owner = if active.is_invalid() { main } else { active };
        Some(Self { owner, _hush: Hush::new(), _wait: Wait::new(owner) })
    }
}

/// Показать окно самой Windows, которое ждёт ответа: `show` получает номер окна-хозяина. `None` — главного окна нет.
#[cfg(windows)]
pub fn modal<R>(show: impl FnOnce(isize) -> R) -> Option<R> {
    let modal = Modal::new()?;
    Some(show(modal.owner.0 as isize))
}

#[cfg(windows)]
impl raw_window_handle::HasWindowHandle for Modal {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        use raw_window_handle::{HandleError, RawWindowHandle, Win32WindowHandle, WindowHandle};
        let number = std::num::NonZeroIsize::new(self.owner.0 as isize).ok_or(HandleError::Unavailable)?;
        // SAFETY: окно-хозяин не закроется, пока ждёт ответа.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(number))) })
    }
}

#[cfg(windows)]
impl raw_window_handle::HasDisplayHandle for Modal {
    fn display_handle(&self) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Ok(raw_window_handle::DisplayHandle::windows())
    }
}

/// Простое сообщение; `question` — с кнопкой «Отмена».
pub fn message(title: &str, text: &str, question: bool) -> Option<bool> {
    ask(title, text, if question { Buttons::OkCancel } else { Buttons::Ok }, Sign::None)
}

/// Пока это живо, остальные окна программы не принимают щелчков. Хозяина вопроса закрывает и открывает сама Windows.
#[cfg(windows)]
struct Wait(Vec<windows::Win32::Foundation::HWND>);

#[cfg(windows)]
impl Wait {
    fn new(owner: windows::Win32::Foundation::HWND) -> Self {
        use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled};
        use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
        let mut others = own_windows();
        // SAFETY: номера окон этого потока только что получены.
        others.retain(|w| *w != owner && unsafe { IsWindowVisible(*w).as_bool() && IsWindowEnabled(*w).as_bool() });
        for window in &others {
            // SAFETY: то же самое.
            let _ = unsafe { EnableWindow(*window, false) };
        }
        Self(others)
    }
}

#[cfg(windows)]
impl Drop for Wait {
    fn drop(&mut self) {
        use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
        for window in &self.0 {
            // SAFETY: у закрывшегося окна вызов просто не удастся.
            let _ = unsafe { EnableWindow(*window, true) };
        }
    }
}

/// Пока это живо, ни одно окно программы не принимает щелчков и клавиш: ответа ждёт окно другой программы.
pub struct Frozen {
    #[cfg(windows)]
    _wait: Wait,
}

impl Frozen {
    /// `None` — главного окна нет.
    pub fn new() -> Option<Self> {
        main()?;
        Some(Self {
            #[cfg(windows)]
            _wait: Wait::new(Default::default()),
        })
    }
}

/// Все окна верхнего уровня этого потока, и невидимые тоже.
#[cfg(windows)]
fn own_windows() -> Vec<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::EnumThreadWindows;
    use windows::core::BOOL;

    unsafe extern "system" fn gather(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: сюда приходит список, переданный ниже, и перебор кончается раньше, чем он исчезнет.
        unsafe { &mut *(list.0 as *mut Vec<HWND>) }.push(window);
        true.into()
    }
    let mut own: Vec<HWND> = Vec::new();
    // SAFETY: перебор идёт сейчас же, пока список жив.
    let _ = unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(gather), LPARAM(&raw mut own as isize)) };
    own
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

/// Набрана ли эта цифра на цифровом блоке: обычная строка цифр ему не ровня. Спрашивать у Windows, зажата ли клавиша
/// сейчас, нельзя: к началу кадра её могли уже отпустить. `None` — спросить некого, и подойдёт любая.
pub fn numpad(digit: u8) -> Option<bool> {
    let pad = ON_PAD.get(usize::from(digit))?;
    has_main().then(|| pad.load(Ordering::Relaxed))
}

/// Окна, которые программа уже узнала: у двух видов бывают окна с одним названием.
#[cfg(windows)]
static KNOWN: std::sync::Mutex<Vec<isize>> = std::sync::Mutex::new(Vec::new());

/// Номер главного окна.
pub fn main() -> Option<isize> {
    has_main().then(|| MAIN.load(Ordering::Relaxed))
}

/// Окно ещё не закрыто.
#[cfg(windows)]
pub fn is_open(window: isize) -> bool {
    use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::IsWindow};
    // SAFETY: вызов принимает любой номер.
    unsafe { IsWindow(Some(HWND(window as *mut _))) }.as_bool()
}

#[cfg(not(windows))]
pub fn is_open(_: isize) -> bool {
    false
}

/// Найти только что открытое окно по названию. Во второй раз то же окно не находится.
#[cfg(windows)]
pub fn meet(title: &str) -> Option<isize> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::Shell::SetWindowSubclass;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowTextW, ICON_BIG, ICON_SMALL, SendMessageW, WM_GETICON, WM_SETICON};
    let main = main()?;
    let wanted: Vec<u16> = title.encode_utf16().take(511).collect();
    let mut known = KNOWN.lock().ok()?;
    known.retain(|w| is_open(*w));
    let found = own_windows().into_iter().find(|w| {
        let mut text = [0u16; 512];
        let number = w.0 as isize;
        // SAFETY: размер буфера известен вызову.
        let length = unsafe { GetWindowTextW(*w, &mut text) } as usize;
        number != main && !known.contains(&number) && text[..length] == wanted[..]
    })?;
    let owner = windows::Win32::Foundation::HWND(main as *mut _);
    // SAFETY: оба окна принадлежат этому потоку; значок живёт, пока открыто главное окно, то есть дольше остальных.
    unsafe {
        let _ = SetWindowSubclass(found, Some(watching), 0x5ab2, 0);
        for size in [ICON_SMALL, ICON_BIG] {
            let icon = SendMessageW(owner, WM_GETICON, Some(WPARAM(size as usize)), None);
            if icon.0 != 0 {
                SendMessageW(found, WM_SETICON, Some(WPARAM(size as usize)), Some(LPARAM(icon.0)));
            }
        }
    }
    known.push(found.0 as isize);
    Some(found.0 as isize)
}

#[cfg(not(windows))]
pub fn meet(_: &str) -> Option<isize> {
    None
}

/// Windows закрывает вместе с окном всё, что ему принадлежит, а winit об этом не знает. Поэтому перед самым закрытием
/// окно отпускает свои дочерние. Заодно здесь видно, какой клавишей набрали цифру.
#[cfg(windows)]
unsafe extern "system" fn watching(
    window: windows::Win32::Foundation::HWND,
    message: u32,
    w: windows::Win32::Foundation::WPARAM,
    l: windows::Win32::Foundation::LPARAM,
    _: usize,
    _: usize,
) -> windows::Win32::Foundation::LRESULT {
    use std::sync::LazyLock;
    use windows::Win32::UI::Shell::DefSubclassProc;
    use windows::Win32::UI::WindowsAndMessaging::{
        GW_OWNER, GWLP_HWNDPARENT, GetForegroundWindow, GetWindow, RegisterWindowMessageW, SetForegroundWindow, SetWindowLongPtrW,
        WM_KEYDOWN, WM_KEYUP, WM_SETTINGCHANGE, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };
    use windows::core::w;
    if message == WM_KEYDOWN {
        match w.0 {
            key @ 0x30..=0x39 => ON_PAD[key - 0x30].store(false, Ordering::Relaxed),
            key @ 0x60..=0x69 => ON_PAD[key - 0x60].store(true, Ordering::Relaxed),
            _ => {}
        }
    }
    if matches!(message, WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP) && window.0 as isize == MAIN.load(Ordering::Relaxed) {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
        // SAFETY: вызов принимает любую клавишу; её состояние — на время этого сообщения.
        let held = |key: u16| u32::from(unsafe { GetKeyState(i32::from(key)) } < 0);
        let code = (w.0 as u32 & 0xFFFF) | held(VK_SHIFT.0) << 16 | held(VK_CONTROL.0) << 17 | held(VK_MENU.0) << 18;
        note_key(matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN), code);
    }
    if message == WM_SETTINGCHANGE && window.0 as isize == MAIN.load(Ordering::Relaxed) {
        crate::emblem::put_on(window);
    }
    // SAFETY: имя сообщения — постоянная строка. Этим сообщением winit просит окно закрыться.
    static LAST: LazyLock<u32> = LazyLock::new(|| unsafe { RegisterWindowMessageW(w!("Winit::DestroyMsg")) });
    // SAFETY: окно и параметры сообщения прислала сама Windows, остальные окна — этого же потока.
    unsafe {
        if message == *LAST {
            for child in own_windows() {
                if GetWindow(child, GW_OWNER).is_ok_and(|o| o == window) && !is_service(child) {
                    SetWindowLongPtrW(child, GWLP_HWNDPARENT, 0);
                }
            }
            // После выбора файла из этого окна Windows иначе выводит вперёд чужую программу.
            if GetForegroundWindow() == window
                && let Ok(owner) = GetWindow(window, GW_OWNER)
            {
                let _ = SetForegroundWindow(owner);
            }
        }
        DefSubclassProc(window, message, w, l)
    }
}

/// Окно самой Windows при нашем: ввод иероглифов, подсказки.
#[cfg(windows)]
fn is_service(window: windows::Win32::Foundation::HWND) -> bool {
    KNOWN.lock().is_ok_and(|known| !known.contains(&(window.0 as isize)))
}

/// Отдать окно хозяину: оно всегда выше него, сворачивается вместе с ним и не занимает панель задач.
#[cfg(windows)]
pub fn belong(window: isize, owner: Option<isize>) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GW_OWNER, GWLP_HWNDPARENT, GetWindow, SetWindowLongPtrW};
    let window = HWND(window as *mut _);
    let owner = owner.unwrap_or(0);
    // SAFETY: окна принадлежат этому потоку, а у закрытого вызовы просто не удадутся.
    unsafe {
        if GetWindow(window, GW_OWNER).map_or(0, |o| o.0 as isize) != owner {
            SetWindowLongPtrW(window, GWLP_HWNDPARENT, owner);
            refresh(window);
        }
    }
}

#[cfg(not(windows))]
pub fn belong(_: isize, _: Option<isize>) {}

/// Перерисовать заголовок: новый цвет сама Windows показала бы, только когда окно получит или потеряет фокус.
#[cfg(windows)]
pub fn repaint_title(window: isize) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SendMessageW, WM_NCACTIVATE};
    let window = HWND(window as *mut _);
    // SAFETY: то же, что у `belong`.
    unsafe {
        let active = usize::from(GetForegroundWindow() == window);
        for state in [1 - active, active] {
            SendMessageW(window, WM_NCACTIVATE, Some(WPARAM(state)), Some(LPARAM(0)));
        }
    }
}

#[cfg(not(windows))]
pub fn repaint_title(_: isize) {}

/// Убрать значок слева от названия, как у диалогов.
#[cfg(windows)]
pub fn plain(window: isize) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, ICON_BIG, ICON_SMALL, SendMessageW, SetWindowLongPtrW, WM_SETICON, WS_EX_DLGMODALFRAME,
    };
    let window = HWND(window as *mut _);
    // SAFETY: то же, что у `belong`.
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        let wanted = style | WS_EX_DLGMODALFRAME.0 as isize;
        if style != wanted {
            for size in [ICON_SMALL, ICON_BIG] {
                SendMessageW(window, WM_SETICON, Some(WPARAM(size as usize)), Some(LPARAM(0)));
            }
            SetWindowLongPtrW(window, GWL_EXSTYLE, wanted);
            refresh(window);
        }
    }
}

#[cfg(not(windows))]
pub fn plain(_: isize) {}

/// Windows замечает новый стиль окна только после такой просьбы.
#[cfg(windows)]
fn refresh(window: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos};
    let still = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
    // SAFETY: место и размер не меняются, а у закрытого окна вызов просто не удастся.
    let _ = unsafe { SetWindowPos(window, None, 0, 0, 0, 0, still) };
}

/// Наибольшая ширина и наибольшая высота среди мониторов. Размеры такие, какими их видит программа, которая, как MMD,
/// масштаба Windows не знает. `None` — без главного окна.
#[cfg(windows)]
pub fn largest_screen() -> Option<[f32; 2]> {
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::core::BOOL;
    unsafe extern "system" fn measure(monitor: HMONITOR, _: HDC, place: *mut RECT, most: LPARAM) -> BOOL {
        let (mut x, mut y) = (96, 96);
        // SAFETY: `place` даёт Windows, `most` — запись ниже, обе живут до конца перебора.
        unsafe {
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut x, &raw mut y);
            let (place, most) = (*place, &mut *(most.0 as *mut [f32; 2]));
            let scale = 96.0 / x.max(1) as f32;
            most[0] = most[0].max((place.right - place.left) as f32 * scale);
            most[1] = most[1].max((place.bottom - place.top) as f32 * scale);
        }
        true.into()
    }
    if !has_main() {
        return None;
    }
    let mut most = [0.0f32; 2];
    // SAFETY: перебор кончается раньше, чем пропадает `most`.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(measure), LPARAM(&raw mut most as isize)) };
    (most[0] > 0.0 && most[1] > 0.0).then_some(most)
}

#[cfg(not(windows))]
pub fn largest_screen() -> Option<[f32; 2]> {
    None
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
