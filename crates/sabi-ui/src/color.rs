//! Выбор цвета прежнего вида: стандартное окно Windows «Цвет», которым пользовались и PMX Editor, и MMD.

use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Color32, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui};

/// Открывать окно системы. Включает его сама программа: проверки обходятся встроенным выбором.
static NATIVE: AtomicBool = AtomicBool::new(false);

pub fn use_system_window() {
    NATIVE.store(true, Ordering::Relaxed);
}

pub fn system_window() -> bool {
    cfg!(windows) && NATIVE.load(Ordering::Relaxed)
}

/// Спросить цвет в окне системы. `None` — выбор отменён.
#[cfg(windows)]
pub fn ask(now: [u8; 3]) -> Option<[u8; 3]> {
    use std::sync::Mutex;
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::UI::Controls::Dialogs::{CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;

    /// Шестнадцать своих цветов внизу окна помнятся, пока программа открыта.
    static OWN: Mutex<[COLORREF; 16]> = Mutex::new([COLORREF(0x00FF_FFFF); 16]);
    let mut own = *OWN.lock().ok()?;
    let [r, g, b] = now.map(u32::from);
    let mut question = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        // SAFETY: у вызова нет условий, он только называет окно этого потока.
        hwndOwner: unsafe { GetActiveWindow() },
        rgbResult: COLORREF(r | g << 8 | b << 16),
        lpCustColors: own.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN,
        ..Default::default()
    };
    let _hush = crate::native::Hush::new();
    // SAFETY: все указатели ведут в переменные, которые живут до конца вызова, размер указан верно.
    let chosen = unsafe { ChooseColorW(&mut question) }.as_bool();
    if let Ok(mut kept) = OWN.lock() {
        *kept = own;
    }
    let c = question.rgbResult.0;
    chosen.then_some([c as u8, (c >> 8) as u8, (c >> 16) as u8])
}

#[cfg(not(windows))]
pub fn ask(_: [u8; 3]) -> Option<[u8; 3]> {
    None
}

/// Прямоугольник цвета. Нажатие открывает выбор; `changed` у ответа — цвет стал другим.
pub fn swatch(ui: &mut Ui, id: Id, rect: Rect, on: bool, color: &mut [u8; 3]) -> Response {
    let mut response = ui.interact(rect, id, if on { Sense::click() } else { Sense::hover() });
    let [r, g, b] = *color;
    ui.painter().rect(rect, 0.0, Color32::from_rgb(r, g, b), Stroke::new(1.0, Color32::from_gray(100)), StrokeKind::Inside);
    choose(&mut response, color);
    response
}

/// Выбор цвета по нажатию на готовую кнопку или строку меню.
pub fn choose(response: &mut Response, color: &mut [u8; 3]) {
    if system_window() {
        if response.clicked()
            && let Some(next) = ask(*color).filter(|next| next != color)
        {
            *color = next;
            response.mark_changed();
        }
        return;
    }
    let mut changed = false;
    egui::Popup::menu(response).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.spacing_mut().slider_width = 200.0;
        let mut shown = Color32::from_rgb(color[0], color[1], color[2]);
        if egui::color_picker::color_picker_color32(ui, &mut shown, egui::color_picker::Alpha::Opaque) {
            let [r, g, b, _] = shown.to_array();
            (*color, changed) = ([r, g, b], true);
        }
    });
    if changed {
        response.mark_changed();
    }
}

/// Доли от нуля до единицы — в байты и обратно, как это делали старые программы.
pub fn bytes(color: [f32; 3]) -> [u8; 3] {
    color.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

pub fn shares(color: [u8; 3]) -> [f32; 3] {
    color.map(|v| f32::from(v) / 255.0)
}
