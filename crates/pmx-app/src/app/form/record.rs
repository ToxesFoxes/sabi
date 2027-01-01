//! «Запись визуализации»: кадры проигрывателя в файлы BMP или в AVI.

use std::fs::File;
use std::io::BufWriter;

use pmx_render::RenderTarget;
#[cfg(windows)]
use sabi_avi::vfw::{Choice, Packer};
use sabi_avi::{Avi, Coding};

use super::tool::tool;
use super::*;

const SIZES: [[u32; 2]; 14] = [
    [512, 384],
    [512, 288],
    [640, 480],
    [640, 360],
    [800, 600],
    [800, 450],
    [1024, 768],
    [1024, 576],
    [1280, 960],
    [1280, 720],
    [1600, 1200],
    [1600, 900],
    [1920, 1440],
    [1920, 1080],
];
/// Больше этого одна часть AVI не бывает.
const PART: u64 = 2_000_000_000;

/// Поля окна.
#[derive(Clone)]
pub(in crate::app) struct Plan {
    pub path: String,
    pub size: [i32; 2],
    pub fps: u32,
    pub ends: [i32; 2],
}

/// Окно и то, что оно сейчас пишет.
pub(in crate::app) struct Record {
    pub plan: Plan,
    pub avi: bool,
    pub split: bool,
    pub clear: bool,
    pub bare: bool,
    shape: Option<usize>,
    /// Выбирают, чем сжать.
    choosing: bool,
    raw: bool,
    run: Option<Run>,
}

enum Out {
    Pictures,
    /// Файл, номер части и чем сжат.
    Video(Option<Box<Avi<BufWriter<File>>>>, u32, Pack),
}

/// Чем сжимать кадры.
pub(in crate::app) enum Pack {
    Own(Coding),
    /// Кодек, выбранный в окне Windows.
    #[cfg(windows)]
    Codec(Packer),
}

impl Pack {
    /// Начать файл или следующую его часть.
    fn begin(&mut self, out: BufWriter<File>, size: [u32; 2], fps: u32) -> std::io::Result<Avi<BufWriter<File>>> {
        match self {
            Pack::Own(coding) => Avi::new(out, size, fps, *coding, None),
            #[cfg(windows)]
            Pack::Codec(packer) => Avi::packed(out, size, fps, packer.begin()?, None),
        }
    }

    fn put(&mut self, file: &mut Avi<BufWriter<File>>, image: &image::RgbaImage) -> std::io::Result<()> {
        match self {
            Pack::Own(_) => file.frame(image),
            #[cfg(windows)]
            Pack::Codec(packer) => {
                let (data, key) = packer.frame(image)?;
                file.ready(&data, key)
            }
        }
    }
}

struct Run {
    target: RenderTarget,
    out: Out,
    /// Сколько кадров записано и сколько всего.
    done: u32,
    whole: u32,
    fast: bool,
    names: bool,
    fps_shown: bool,
    stop: bool,
}

fn part_path(path: &Path, part: u32) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{stem}_{part:03}.avi"))
}

#[cfg(windows)]
fn free_space(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let folder: Vec<u16> = path.parent()?.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: путь заканчивается нулём, а место для ответа — обычная переменная; остальные ответы не нужны.
    let done = unsafe { GetDiskFreeSpaceExW(folder.as_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), &mut free) };
    (done != 0).then_some(free)
}

#[cfg(not(windows))]
fn free_space(_: &Path) -> Option<u64> {
    None
}

impl App {
    pub(in crate::app) fn open_record(&mut self) {
        let size = self.view_rect.size();
        let p = self.pl();
        let usual = Plan { path: String::new(), size: [size.x as i32, size.y as i32], fps: 30, ends: p.ends };
        let plan = p.windows.plan.clone().unwrap_or(usual);
        let w = &mut p.windows;
        (w.settings, w.edge, w.ik) = (false, false, false);
        w.record = Some(Box::new(Record {
            plan,
            avi: true,
            split: true,
            clear: false,
            bare: true,
            shape: None,
            choosing: false,
            raw: true,
            run: None,
        }));
        self.st().form.motions = false;
    }

    pub(in crate::app) fn record_ui(&mut self, ctx: &egui::Context) {
        let Some(mut r) = self.pl().windows.record.take() else { return };
        let (mut open, mut start, mut cancel, mut browse) = (true, false, false, false);
        let last = self.pl().last;
        let idle = r.run.is_none() && !r.choosing && self.messages.is_empty();
        tool(ctx, t!("Запись визуализации"), vec2(381.0, 276.0), &mut open, |f| {
            f.when(idle, |f| {
                if f.toggle(20.0, 12.0, 50.0, 22.0, "BMP", !r.avi) {
                    r.avi = false;
                }
                if f.toggle(76.0, 12.0, 50.0, 22.0, "AVI", r.avi) {
                    r.avi = true;
                }
                f.when(r.avi, |f| {
                    if f.check(181.0, 16.0, 104.0, t!("Разделять AVI"), r.split) {
                        r.split ^= true;
                    }
                    if f.check(286.0, 16.0, 92.0, t!("Прозр. фон"), r.clear) {
                        r.clear ^= true;
                    }
                });
                let kind = if r.avi {
                    t!("Путь - [Имя файла].avi")
                } else {
                    t!("Путь - [имя файла]_F[FPS]_[[Начал_Конеч]]_[####].bmp")
                };
                f.label(9.0, 44.0, 360.0, kind);
                if let Some(path) = f.line(t!("Путь записи"), 20.0, 59.0, 321.0, &r.plan.path) {
                    r.plan.path = path;
                }
                browse = f.press(347.0, 59.0, 24.0, 19.0, "...");
                f.label(19.0, 97.0, 50.0, t!("Ширина:"));
                f.label(19.0, 122.0, 50.0, t!("Высота:"));
                for (n, (y, name)) in [(94.0, t!("Ширина записи")), (119.0, t!("Высота записи"))].into_iter().enumerate()
                {
                    if let Some(v) = f.int(name, 71.0, y, 65.0, r.plan.size[n]) {
                        r.plan.size[n] = v;
                    }
                }
                f.label(164.0, 97.0, 60.0, t!("Шаблоны:"));
                let names = SIZES.map(|[w, h]| format!("{w} x {h}"));
                if let Some(n) = f.combo(t!("Шаблоны размера"), 226.0, 93.0, 119.0, &names, r.shape) {
                    (r.shape, r.plan.size) = (Some(n), SIZES[n].map(|v| v as i32));
                }
                f.label(164.0, 122.0, 60.0, "FPS:");
                let rates = ["30", "60"].map(str::to_owned);
                if let Some(n) = f.combo(t!("Кадров в секунду"), 226.0, 119.0, 79.0, &rates, Some(usize::from(r.plan.fps == 60)))
                {
                    r.plan.fps = [30, 60][n];
                }
                f.label(19.0, 156.0, 72.0, t!("Начал. кадр:"));
                f.label(181.0, 156.0, 71.0, t!("Конеч. кадр:"));
                for (n, (x, name)) in [(91.0, t!("Начальный кадр записи")), (252.0, t!("Конечный кадр записи"))].into_iter().enumerate()
                {
                    if let Some(v) = f.int(name, x, 153.0, 65.0, r.plan.ends[n]) {
                        r.plan.ends[n] = v;
                    }
                }
                if f.press(325.0, 151.0, 50.0, 23.0, t!("Конец")) {
                    r.plan.ends[1] = last as i32;
                }
                if f.check(12.0, 195.0, 150.0, t!("Скрыть FPS/VMD"), r.bare) {
                    r.bare ^= true;
                }
            });
            let (done, whole) = r.run.as_ref().map_or((0, 0), |run| (run.done, run.whole));
            f.write(f.at(175.0, 202.0, 200.0, 13.0), &format!("{done}/{whole}"), Align2::RIGHT_CENTER, 11.5);
            let bar = f.at(11.0, 217.0, 364.0, 23.0);
            let painter = f.c.ui.painter();
            painter.rect(bar, 0.0, Color32::from_gray(230), Stroke::new(1.0, Color32::from_gray(188)), StrokeKind::Inside);
            if whole > 0 {
                let part = done as f32 / whole as f32;
                let full = Rect::from_min_size(bar.min + vec2(1.0, 1.0), vec2((bar.width() - 2.0) * part, bar.height() - 2.0));
                painter.rect_filled(full, 0.0, Color32::from_rgb(6, 176, 37));
            }
            f.when(idle, |f| start = f.press(217.0, 246.0, 75.0, 23.0, t!("Пуск")));
            f.when(r.run.is_some(), |f| cancel = f.press(298.0, 246.0, 75.0, 23.0, t!("Отмена")));
        });
        if browse {
            let (title, end) = if r.avi { (t!("Файлы AVI"), "avi") } else { (t!("Файлы BMP"), "bmp") };
            if let Some(path) = self.dialog_here().add_filter(title, &[end]).add_filter(t!("Все файлы"), &["*"]).save_file() {
                r.plan.path = path.display().to_string();
            }
        }
        if r.choosing {
            self.coding_window(ctx, &mut r);
        }
        if r.run.is_some() {
            self.go_on_recording(ctx, &mut r);
        }
        let closing = !open && r.run.is_none();
        self.pl().windows.plan = Some(r.plan.clone());
        if closing {
            let frame = self.pl().frame;
            return self.player_seek(frame);
        }
        self.pl().windows.record = Some(r);
        if start {
            self.check_record(ctx);
        }
        if cancel {
            self.confirm(t!("Отменить?"), ctx, |a, _| {
                if let Some(run) = a.pl().windows.record.as_mut().and_then(|r| r.run.as_mut()) {
                    run.stop = true;
                }
            });
        }
    }

    /// Проверить поля и спросить обо всём, что вызывает сомнения.
    fn check_record(&mut self, ctx: &egui::Context) {
        let Some(r) = &self.pl().windows.record else { return };
        let plan = &r.plan;
        if plan.path.trim().is_empty() {
            return self.error = Some(t!("Пустая строка пути.").to_owned());
        }
        let frames = frames(plan);
        if frames == 0 || plan.size.iter().any(|v| !(1..=16384).contains(v)) {
            return self.error = Some(t!("Ошибка вывода.").to_owned());
        }
        let need = (54 + 3 * plan.size[0] as u64 * plan.size[1] as u64) * u64::from(frames);
        if free_space(Path::new(&plan.path)).is_some_and(|free| free <= need) {
            let text = t!("На указанном диске маловато места\n\nМожет не хватить. Продолжить?");
            return self.confirm(text, ctx, |a, _| a.begin_record());
        }
        self.begin_record();
    }

    fn begin_record(&mut self) {
        let Some(r) = &mut self.pl().windows.record else { return };
        if !r.avi {
            return self.start_record(None);
        }
        #[cfg(windows)]
        {
            let (size, fps) = (r.plan.size.map(|v| v.max(1) as u32), r.plan.fps);
            // Отказ от выбора молча отменяет запись.
            if let Some(choice) = sabi_ui::native::modal(|owner| Choice::ask(owner, size)) {
                let Some(choice) = choice else { return };
                let whole = choice.is_whole();
                return self.start_record(Some(if whole { Pack::Own(Coding::Alpha) } else { Pack::Codec(Packer::new(choice, size, fps)) }));
            }
        }
        let Some(r) = &mut self.pl().windows.record else { return };
        r.choosing = true;
    }

    /// Чем сжать, когда окна Windows со списком кодеков нет.
    fn coding_window(&mut self, ctx: &egui::Context, r: &mut Record) {
        let (mut open, mut go, mut no) = (true, false, false);
        tool(ctx, t!("Сжатие видео"), vec2(291.0, 110.0), &mut open, |f| {
            f.label(12.0, 12.0, 250.0, t!("Программа сжатия:"));
            let names = [t!("Полные кадры (без сжатия)").to_owned(), "Motion JPEG".to_owned()];
            if let Some(n) = f.combo(t!("Программа сжатия"), 12.0, 32.0, 266.0, &names, Some(usize::from(!r.raw))) {
                r.raw = n == 0;
            }
            go = f.press(122.0, 74.0, 75.0, 23.0, "OK");
            no = f.press(203.0, 74.0, 75.0, 23.0, t!("Отмена"));
        });
        if go || no || !open {
            r.choosing = false;
        }
        if go {
            let coding = match (r.raw, r.clear) {
                (true, true) => Coding::Alpha,
                (true, false) => Coding::Raw,
                (false, _) => Coding::Jpeg,
            };
            self.launch(r, Some(Pack::Own(coding)));
        }
    }

    /// Начать запись; `None` — кадрами BMP.
    pub(in crate::app) fn start_record(&mut self, pack: Option<Pack>) {
        let Some(mut r) = self.pl().windows.record.take() else { return };
        self.launch(&mut r, pack);
        self.pl().windows.record = Some(r);
    }

    fn launch(&mut self, r: &mut Record, pack: Option<Pack>) {
        let [w, h] = r.plan.size.map(|v| v.max(1) as u32);
        let device = &self.gpu.device;
        let Ok(target) = pmx_render::caught(device, || RenderTarget::with(device, w, h, self.quality)) else {
            return self.error = Some(t!("Ошибка вывода.").to_owned());
        };
        let out = pack.map_or(Out::Pictures, |pack| Out::Video(None, 0, pack));
        let p = self.pl();
        let (fast, names, fps_shown) = (p.fast, p.show_names, p.show_fps);
        r.run = Some(Run { target, out, done: 0, whole: frames(&r.plan), fast, names, fps_shown, stop: false });
        (p.fast, p.recording, p.playing) = (r.plan.fps == 60, true, false);
        p.fixed &= p.fix.is_some();
        // Первый кадр считается и до записи, а тела встают по нему.
        let at = (r.plan.ends[0].max(0) as u32 * 2).min(p.last * 2);
        let goes_on = at == self.pl().frame * 2 && self.cloth_hangs();
        self.player_show(at);
        self.pass_stage(0.0);
        self.settle_bodies(goes_on);
    }

    /// Записать столько кадров, сколько успеется, не останавливая окно.
    fn go_on_recording(&mut self, ctx: &egui::Context, r: &mut Record) {
        let Some(mut run) = r.run.take() else { return };
        let begun = Instant::now();
        let step = if r.plan.fps == 60 { 1 } else { 2 };
        let mut failed = None;
        while run.done < run.whole && !run.stop && failed.is_none() && begun.elapsed().as_millis() < 40 {
            let end = self.pl().last * 2;
            self.player_show((r.plan.ends[0].max(0) as u32 * 2 + run.done * step).min(end));
            self.update_stage(ctx);
            self.update_bones();
            failed = self.write_frame(ctx, r, &mut run).err();
            run.done += 1;
        }
        if failed.is_none() && run.done < run.whole && !run.stop {
            r.run = Some(run);
            return ctx.request_repaint();
        }
        let closed = match run.out {
            Out::Pictures => true,
            Out::Video(file, parts, _) => finish(r, file, parts),
        };
        let p = self.pl();
        (p.fast, p.recording) = (run.fast, false);
        (p.show_names, p.show_fps) = (run.names, run.fps_shown);
        if failed.is_some() || !closed {
            self.error = Some(if r.avi { t!("Ошибка вывода.") } else { t!("Не удалось сохранить.") }.to_owned());
        } else if r.avi && !run.stop {
            self.result(t!("Завершено."));
        }
    }

    fn write_frame(&mut self, ctx: &egui::Context, r: &Record, run: &mut Run) -> Result<(), String> {
        let [w, h] = [run.target.width, run.target.height];
        let pixels = self.snap_view(&mut run.target, r.avi && r.clear)?;
        let mut image = image::RgbaImage::from_raw(w, h, pixels).ok_or("размер кадра")?;
        if !r.bare {
            self.stamp(ctx, &mut image);
        }
        let path = Path::new(r.plan.path.trim());
        let fault = |e: std::io::Error| e.to_string();
        match &mut run.out {
            Out::Pictures => {
                let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                let ([from, to], fps, n) = (r.plan.ends, r.plan.fps, run.done);
                let path = path.with_file_name(format!("{stem}_F{fps}_[{from}_{to}]_{n:06}.bmp"));
                image::DynamicImage::ImageRgba8(image).to_rgb8().save(path).map_err(|e| e.to_string())
            }
            Out::Video(file, parts, pack) => {
                // Больше этого кадр не займёт и без сжатия.
                let frame = u64::from(w) * u64::from(h) * if matches!(pack, Pack::Own(Coding::Raw | Coding::Jpeg)) { 3 } else { 4 };
                let known = current_part(r, *parts);
                let written = std::fs::metadata(&known).map_or(0, |m| m.len());
                if r.split && file.is_some() && written + frame > PART {
                    if let Some(file) = file.take() {
                        file.finish().map_err(fault)?;
                    }
                    *parts += 1;
                }
                if file.is_none() {
                    let out = BufWriter::new(File::create(current_part(r, *parts)).map_err(fault)?);
                    *file = Some(Box::new(pack.begin(out, [w, h], r.plan.fps).map_err(fault)?));
                }
                file.as_mut().map_or(Ok(()), |file| pack.put(file, &image)).map_err(fault)
            }
        }
    }
}

fn current_part(r: &Record, part: u32) -> PathBuf {
    let path = PathBuf::from(r.plan.path.trim()).with_extension("avi");
    if r.split { part_path(&path, part) } else { path }
}

/// Закрыть файл. Единственная часть получает имя без номера.
fn finish(r: &Record, file: Option<Box<Avi<BufWriter<File>>>>, parts: u32) -> bool {
    if file.is_some_and(|file| file.finish().is_err()) {
        return false;
    }
    let path = PathBuf::from(r.plan.path.trim()).with_extension("avi");
    let first = part_path(&path, 0);
    !(r.split && parts == 0 && first.is_file()) || std::fs::rename(first, path).is_ok()
}

fn frames(plan: &Plan) -> u32 {
    let count = (plan.ends[1] - plan.ends[0].max(0) + 1).max(0) as u32;
    if plan.fps == 60 { count * 2 } else { count }
}
