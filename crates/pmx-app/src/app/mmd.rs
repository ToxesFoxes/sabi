//! Отправка в запущенный MikuMikuDance: файл «бросают» в его окно, как это делает
//! мышь. Так же работал старый редактор: MMD сам решает, что это — модель,
//! поза или движение.

use std::collections::HashMap;

use mmd_format::text::FixedText;
use mmd_format::vmd::{BoneKey, CameraKey, MorphKey, Vmd};

use super::*;

/// Что отправлять. Положения флажков сохраняются между отправками.
pub(super) struct SendTools {
    pub shown: bool,
    model: bool,
    pose: bool,
    bones: bool,
    morphs: bool,
    camera: bool,
    /// Записывать в кости цепочек и поворот, который им дал IK.
    solved: bool,
}

impl Default for SendTools {
    fn default() -> Self {
        Self { shown: false, model: false, pose: true, bones: false, morphs: false, camera: false, solved: false }
    }
}

/// Линейная кривая сглаживания: так MMD записывает ключ, который никто не настраивал.
fn straight() -> [u8; 64] {
    let mut curve = std::array::from_fn(|i| {
        // Каждая следующая строка — та же, но сдвинутая на байт влево.
        match i / 16 + i % 16 {
            0..8 => 20,
            8..16 => 107,
            16 => 1,
            _ => 0,
        }
    });
    // Здесь MMD держит признак физики.
    curve[2] = 0;
    curve[3] = 0;
    curve
}

/// Что отправить в MMD.
#[derive(Default)]
pub(super) struct Parcel {
    pub model: bool,
    /// Поза файлом VPD: `true` — все кости, `false` — только сдвинутые.
    pub pose: Option<bool>,
    pub bones: bool,
    pub morphs: bool,
    pub camera: bool,
    /// Кости IK, чьи цепочки записываются уже повёрнутыми.
    pub chains: Vec<usize>,
    /// Наименьшая пауза после каждого файла, миллисекунды.
    pub wait: u64,
}

impl App {
    /// Повороты звеньев этих костей IK вместе с тем, что добавил IK.
    fn solved_turns(&self, chains: &[usize]) -> HashMap<usize, Quat> {
        let (Some(model), Some(pose)) = (&self.model, self.playback.as_ref().and_then(|p| p.pose.as_ref())) else {
            return HashMap::new();
        };
        let bones = &model.doc.pmx().bones;
        let links = chains.iter().filter_map(|b| bones.get(*b)).flat_map(|b| b.ik.links.iter());
        links
            .filter_map(|link| {
                let index = usize::try_from(link.bone).ok()?;
                let own = pose.global.get(index)?;
                let parent = usize::try_from(bones.get(index)?.parent).ok().and_then(|p| pose.global.get(p));
                let parent = parent.map_or(Quat::IDENTITY, |m| Quat::from_mat4(m).normalize());
                Some((index, (parent.inverse() * Quat::from_mat4(own).normalize()).normalize()))
            })
            .collect()
    }

    /// Нынешняя поза одним кадром движения; у костей из `turns` поворот берётся оттуда.
    pub fn pose_motion(&self, bones: bool, morphs: bool, turns: &HashMap<usize, Quat>) -> Option<Vmd> {
        let model = self.model.as_ref()?;
        let pmx = model.doc.pmx();
        let mut vmd = Vmd { model_name: FixedText::<20>::new(&pmx.info.name).0.to_vec(), ..Vmd::default() };
        if bones && let Some(playback) = &self.playback {
            let tracks = Track::all(pmx.bones.iter().map(|b| b.name.as_str()));
            for (index, bone) in pmx.bones.iter().enumerate() {
                let sample = playback.sample(index, &tracks[index]);
                let (shift, turn) = sample.map_or((Vec3::ZERO, Quat::IDENTITY), |s| (s.translation, s.rotation));
                let turn = turns.get(&index).copied().unwrap_or(turn);
                if shift.length_squared() < 1e-12 && turn.w.abs() > 1.0 - 1e-7 {
                    continue;
                }
                vmd.bones.push(BoneKey {
                    name: FixedText::cut(&bone.name),
                    frame: 0,
                    position: shift.into(),
                    rotation: turn.into(),
                    interpolation: straight(),
                });
            }
        }
        if morphs {
            for (morph, weight) in pmx.morphs.iter().zip(&model.morph_weights).filter(|(_, w)| **w != 0.0) {
                vmd.morphs.push(MorphKey { name: FixedText::cut(&morph.name), frame: 0, weight: *weight });
            }
        }
        Some(vmd)
    }

    /// Нынешняя камера одним кадром движения камеры.
    pub fn camera_motion(&self) -> Vmd {
        let camera = &self.camera;
        let key = CameraKey {
            frame: 0,
            // У MMD расстояние отрицательное, а вращение камеры — это вращение сцены. Наклон кадра у него в другую сторону.
            distance: -camera.distance,
            position: camera.target.into(),
            rotation: [-camera.pitch, camera.yaw, -camera.roll],
            interpolation: std::array::from_fn(|i| [20, 107, 20, 107][i % 4]),
            fov: camera.fov_y.to_degrees().round().max(1.0) as u32,
            orthographic: u8::from(camera.is_flat()),
        };
        Vmd { model_name: FixedText::<20>::new("カメラ・照明").0.to_vec(), cameras: Some(vec![key]), ..Vmd::default() }
    }

    /// Подготовить файлы и бросить их в окно MMD.
    pub(super) fn send_to_mmd(&self, parcel: &Parcel) -> Result<usize, String> {
        let window = find_window().ok_or_else(|| t!("Программа MMD не запущена.").to_owned())?;
        let turns = self.solved_turns(&parcel.chains);
        let mut files = Vec::new();
        if parcel.model {
            if self.is_dirty() {
                return Err(t!("Сначала сохраните модель: MMD читает её с диска").to_owned());
            }
            let path = self.document().and_then(Document::path).ok_or_else(|| t!("Сначала сохраните модель: MMD читает её с диска"))?;
            files.push(path.to_owned());
        }
        let folder = std::env::temp_dir().join("Sabi");
        std::fs::create_dir_all(&folder).map_err(|e| t!("не удалось записать {}: {}", folder.display(), e))?;
        let write = |name: &str, bytes: Vec<u8>| {
            let path = folder.join(name);
            std::fs::write(&path, bytes).map_err(|e| t!("не удалось записать {}: {}", path.display(), e)).map(|()| path)
        };
        if let Some(all) = parcel.pose
            && let Some(vpd) = self.vpd_with(all, &turns)
        {
            files.push(write("pose.vpd", vpd.to_bytes())?);
        }
        if (parcel.bones || parcel.morphs)
            && let Some(vmd) = self.pose_motion(parcel.bones, parcel.morphs, &turns)
        {
            files.push(write("pose.vmd", vmd.to_bytes())?);
        }
        if parcel.camera {
            files.push(write("camera.vmd", self.camera_motion().to_bytes())?);
        }
        let count = files.len();
        let pause = Duration::from_millis(parcel.wait);
        // Окно редактора живёт, пока MMD разбирает файлы.
        std::thread::spawn(move || {
            for (at, path) in files.iter().enumerate() {
                if at > 0 && !settle(window, pause) {
                    return;
                }
                drop_file(window, path);
            }
        });
        Ok(count)
    }

    pub(super) fn send_ui(&mut self, ctx: &egui::Context) {
        if self.legacy() {
            return self.send_window(ctx);
        }
        let mut open = self.send.shown;
        if !open {
            return;
        }
        let (posing, mut go) = (self.playback.is_some(), false);
        crate::pane::Window::new(t!("Отправить в MMD")).open(&mut open).resizable(false).default_pos(egui::pos2(480.0, 160.0)).show(
            ctx,
            |ui| {
                let tools = &mut self.send;
                ui.weak(t!("Выбранное попадёт в открытую сцену MMD, как если бы файл бросили в его окно."));
                ui.add_space(4.0);
                ui.checkbox(&mut tools.model, t!("Сама модель"));
                ui.add_enabled(posing, egui::Checkbox::new(&mut tools.pose, t!("Поза (VPD)")));
                ui.add_enabled(posing, egui::Checkbox::new(&mut tools.bones, t!("Кости кадром движения (VMD)")));
                ui.indent("ik в mmd", |ui| {
                    ui.add_enabled(posing && tools.bones, egui::Checkbox::new(&mut tools.solved, t!("вместе с поворотами от IK")));
                });
                ui.checkbox(&mut tools.morphs, t!("Морфы кадром движения (VMD)"));
                ui.checkbox(&mut tools.camera, t!("Камера"));
                if tools.camera {
                    ui.weak(t!("Камеру MMD примет, только если в нём выбрана камера, а не модель."));
                }
                if !posing {
                    ui.weak(t!("Позы сейчас нет: включите режим позы или откройте движение."));
                }
                ui.add_space(4.0);
                let any = tools.model || tools.morphs || tools.camera || (posing && (tools.pose || tools.bones));
                go = ui.add_enabled(any, egui::Button::new(t!("Отправить"))).clicked();
            },
        );
        self.send.shown = open;
        if go {
            let tools = &self.send;
            let heads = |model: &OpenModel| {
                let bones = model.doc.pmx().bones.iter().enumerate();
                bones.filter(|(_, b)| b.flags.contains(pmx::BoneFlags::IK)).map(|(i, _)| i).collect()
            };
            let parcel = Parcel {
                model: tools.model,
                pose: (posing && tools.pose).then_some(false),
                bones: posing && tools.bones,
                morphs: tools.morphs,
                camera: tools.camera,
                chains: self.model.as_ref().filter(|_| tools.solved).map(heads).unwrap_or_default(),
                wait: 500,
            };
            match self.send_to_mmd(&parcel) {
                Ok(count) => self.say(t!("Отправлено в MMD файлов: {}", count)),
                Err(message) => self.error = Some(message),
            }
        }
    }
}

/// Главное окно запущенного MMD.
#[cfg(windows)]
fn find_window() -> Option<isize> {
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsWindowVisible};

    unsafe extern "system" fn visit(window: HWND, found: LPARAM) -> i32 {
        let mut process = 0u32;
        let mut name = [0u16; 1024];
        let mut length = name.len() as u32;
        // SAFETY: все указатели ведут в переменные этой функции, а `found` — в переменную `find_window`,
        // которая живёт, пока идёт перебор.
        unsafe {
            if IsWindowVisible(window) == 0 || !GetWindow(window, GW_OWNER).is_null() {
                return 1;
            }
            GetWindowThreadProcessId(window, &mut process);
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
            if handle.is_null() {
                return 1;
            }
            let known = QueryFullProcessImageNameW(handle, 0, name.as_mut_ptr(), &mut length) != 0;
            CloseHandle(handle);
            let path = String::from_utf16_lossy(&name[..length as usize]);
            let own = Path::new(&path).file_stem().is_some_and(|s| s.eq_ignore_ascii_case("MikuMikuDance"));
            if known && own {
                *(found as *mut isize) = window as isize;
                return 0;
            }
        }
        1
    }
    let mut found = 0isize;
    // SAFETY: `visit` пишет только в `found`, перебор заканчивается до выхода из функции.
    unsafe { EnumWindows(Some(visit), &raw mut found as LPARAM) };
    (found != 0).then_some(found)
}

/// Дождаться, пока MMD разберёт файл. На модель, а иногда и на позу он отвечает окном с кнопкой «OK»:
/// пока его не закроют, главное окно выключено и следующий файл пришёл бы раньше времени.
/// `false` — MMD закрыли или ответа нет слишком долго.
#[cfg(windows)]
fn settle(window: isize, pause: Duration) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, SMTO_NORMAL, SendMessageTimeoutW, WM_NULL};

    const PATIENCE: Duration = Duration::from_secs(600);
    std::thread::sleep(pause);
    let start = Instant::now();
    let mut quiet = 0;
    while start.elapsed() < PATIENCE {
        // SAFETY: все вызовы принимают и окно, которого уже нет.
        let (alive, free) = unsafe {
            let mut answer = 0;
            let heard = SendMessageTimeoutW(window as _, WM_NULL, 0, 0, SMTO_NORMAL, 1000, &mut answer) != 0;
            (IsWindow(window as _) != 0, heard && IsWindowEnabled(window as _) != 0)
        };
        if !alive {
            return false;
        }
        // Между загрузкой и её окном главное окно на миг свободно.
        quiet = if free { quiet + 1 } else { 0 };
        if quiet == 3 {
            return true;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    false
}

#[cfg(not(windows))]
fn settle(_: isize, _: Duration) -> bool {
    false
}

/// Бросить файл в окно — сообщением `WM_DROPFILES`.
#[cfg(windows)]
fn drop_file(window: isize, path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::Memory::{GHND, GlobalAlloc, GlobalLock, GlobalUnlock};
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_DROPFILES};

    // Заголовок DROPFILES (20 байт: где начинаются имена, точка, флаги, «имена в UTF-16»), затем имя и два нуля.
    let mut bytes = Vec::from(20u32.to_le_bytes());
    bytes.extend([0; 12]);
    bytes.extend(1u32.to_le_bytes());
    bytes.extend(path.as_os_str().encode_wide().chain([0, 0]).flat_map(u16::to_le_bytes));
    // SAFETY: блок выделен ровно под `bytes`; после удачной отправки им владеет система.
    unsafe {
        let block = GlobalAlloc(GHND, bytes.len());
        if block.is_null() {
            return false;
        }
        let place = GlobalLock(block);
        if place.is_null() {
            GlobalFree(block);
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), place.cast::<u8>(), bytes.len());
        GlobalUnlock(block);
        let sent = PostMessageW(window as _, WM_DROPFILES, block as usize, 0) != 0;
        if !sent {
            GlobalFree(block);
        }
        sent
    }
}

#[cfg(not(windows))]
fn find_window() -> Option<isize> {
    None
}

#[cfg(not(windows))]
fn drop_file(_: isize, _: &Path) -> bool {
    false
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::Shell::{DragFinish, DragQueryFileW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_MESSAGE, MSG, PM_REMOVE, PeekMessageW, WM_DROPFILES,
    };

    /// Невидимое окно получает файл так же, как от мыши: система сама разбирает имя.
    #[test]
    fn a_dropped_file_arrives_with_its_name() {
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let path = Path::new("C:\\модели\\初音ミク.pmx");
        // SAFETY: окно служебное, без показа на экране, создаётся и уничтожается в этом же потоке.
        unsafe {
            let window = CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!window.is_null());
            assert!(drop_file(window as isize, path));
            let mut message: MSG = std::mem::zeroed();
            assert_ne!(PeekMessageW(&mut message, window, WM_DROPFILES, WM_DROPFILES, PM_REMOVE), 0);
            let drop = message.wParam as _;
            let mut name = [0u16; 260];
            assert_eq!(DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0), 1);
            let length = DragQueryFileW(drop, 0, name.as_mut_ptr(), 260) as usize;
            DragFinish(drop);
            DestroyWindow(window);
            assert_eq!(String::from_utf16_lossy(&name[..length]), path.to_str().unwrap());
        }
    }

    #[test]
    fn the_untouched_curve_is_linear() {
        let curve = straight();
        assert_eq!(&curve[..4], [20, 20, 0, 0]);
        assert_eq!(&curve[16..32], [20, 20, 20, 20, 20, 20, 20, 107, 107, 107, 107, 107, 107, 107, 107, 1]);
    }
}
