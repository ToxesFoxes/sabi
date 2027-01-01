//! Картинка, которую видно, пока программа запускается: окно без рамки посреди экрана, как у старых программ.

use std::sync::atomic::{AtomicIsize, Ordering};

/// Окно с картинкой; ноль — его нет.
static SHOWN: AtomicIsize = AtomicIsize::new(0);

/// Показать картинку в точках RGBA. Окно живёт в своём потоке: главный в это время занят запуском.
#[cfg(windows)]
pub fn show(width: u32, height: u32, rgba: &[u8]) {
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    if rgba.len() != width as usize * height as usize * 4 {
        return;
    }
    // Windows хранит точки как BGRA.
    let pixels = rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    // SAFETY: у вызова нет условий. То же самое winit сделал бы позже, но решать это надо до первого окна.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let (ready, opened) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new().name("заставка".to_owned()).spawn(move || win::run(width as i32, height as i32, pixels, &ready));
    SHOWN.store(opened.recv().unwrap_or(0), Ordering::Relaxed);
}

#[cfg(not(windows))]
pub fn show(_: u32, _: u32, _: &[u8]) {}

/// Убрать картинку: программа уже видна.
pub fn close() {
    let window = SHOWN.swap(0, Ordering::Relaxed);
    #[cfg(windows)]
    if window != 0 {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
        // SAFETY: если окна уже нет, вызов просто не удастся.
        let _ = unsafe { PostMessageW(Some(HWND(window as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
    #[cfg(not(windows))]
    let _ = window;
}

#[cfg(windows)]
mod win {
    use std::cell::RefCell;
    use std::sync::mpsc::Sender;

    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, HALFTONE, HDC, PAINTSTRUCT, SRCCOPY, SetStretchBltMode,
        StretchDIBits,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::GetDpiForSystem;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetSystemMetrics, IDC_ARROW, LoadCursorW, MSG, PostQuitMessage,
        RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, SW_SHOWNOACTIVATE, ShowWindow, WM_DESTROY, WM_PAINT, WNDCLASSW, WS_EX_TOOLWINDOW,
        WS_POPUP,
    };
    use windows::core::w;

    /// Сама картинка и размер окна, в который она растянута.
    pub struct Picture {
        pub size: [i32; 2],
        pub pixels: Vec<u8>,
        pub shown: [i32; 2],
    }

    thread_local! {
        static PICTURE: RefCell<Option<Picture>> = const { RefCell::new(None) };
    }

    pub fn run(width: i32, height: i32, pixels: Vec<u8>, ready: &Sender<isize>) {
        // SAFETY: у вызовов нет условий.
        let (dpi, screen) = unsafe { (GetDpiForSystem() as i32, [GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)]) };
        let shown = [width, height].map(|side| side * dpi / 96);
        PICTURE.set(Some(Picture { size: [width, height], pixels, shown }));
        let name = w!("SabiSplash");
        // SAFETY: имя класса постоянное, обработчик живёт всё время работы программы, окно принадлежит этому потоку.
        unsafe {
            let Ok(module) = GetModuleHandleW(None) else { return };
            let class = WNDCLASSW {
                lpfnWndProc: Some(answer),
                hInstance: module.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: name,
                ..Default::default()
            };
            RegisterClassW(&class);
            let [x, y] = [(screen[0] - shown[0]) / 2, (screen[1] - shown[1]) / 2];
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                name,
                w!("Sabi"),
                WS_POPUP,
                x,
                y,
                shown[0],
                shown[1],
                None,
                None,
                Some(module.into()),
                None,
            );
            let Ok(window) = window else { return };
            // Фокуса картинка ни у кого не отбирает.
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            let _ = ready.send(window.0 as isize);
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&message);
            }
        }
    }

    unsafe extern "system" fn answer(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        // SAFETY: окно и параметры сообщения прислала сама Windows.
        unsafe {
            match message {
                WM_PAINT => {
                    let mut paint = PAINTSTRUCT::default();
                    let canvas = BeginPaint(window, &mut paint);
                    PICTURE.with_borrow(|picture| picture.iter().for_each(|p| draw(canvas, p)));
                    let _ = EndPaint(window, &paint);
                    LRESULT(0)
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    LRESULT(0)
                }
                _ => DefWindowProcW(window, message, w, l),
            }
        }
    }

    pub fn draw(canvas: HDC, picture: &Picture) {
        let ([width, height], [wide, high]) = (picture.size, picture.shown);
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Строки идут сверху вниз.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let pixels = picture.pixels.as_ptr().cast();
        // SAFETY: точек ровно столько, сколько сказано в заголовке: это проверено при показе.
        unsafe {
            SetStretchBltMode(canvas, HALFTONE);
            StretchDIBits(canvas, 0, 0, wide, high, 0, 0, width, height, Some(pixels), &info, DIB_RGB_COLORS, SRCCOPY);
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetPixel, ReleaseDC, SelectObject,
    };

    use super::win::{Picture, draw};

    /// Рисуется в память: окна при проверке не появляется.
    #[test]
    fn the_picture_is_drawn_upright_and_stretched_to_the_window() {
        // Сверху красная точка и зелёная, снизу синяя и белая; порядок — BGRA.
        let pixels = [[0, 0, 255, 255], [0, 255, 0, 255], [255, 0, 0, 255], [255; 4]].concat();
        let picture = Picture { size: [2, 2], pixels, shown: [40, 20] };
        // SAFETY: всё созданное здесь же и освобождается.
        let found = unsafe {
            let screen = GetDC(None);
            let (canvas, map) = (CreateCompatibleDC(Some(screen)), CreateCompatibleBitmap(screen, 40, 20));
            let old = SelectObject(canvas, map.into());
            draw(canvas, &picture);
            let found = [(2, 2), (37, 2), (2, 17), (37, 17)].map(|(x, y)| GetPixel(canvas, x, y).0);
            SelectObject(canvas, old);
            let _ = (DeleteObject(map.into()), DeleteDC(canvas), ReleaseDC(None, screen));
            found
        };
        assert_eq!(found, [0x0000ff, 0x00ff00, 0xff0000, 0xffffff]);
    }
}
