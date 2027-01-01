//! Запись картинок и видео.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::JoinHandle;
use std::time::Instant;

use eframe::egui;
use mmd_scene::{Project, Staging};
use pmx_render::{RenderTarget, read_back};

use crate::app::App;
use crate::cast::Shown;
use crate::media::Mp4;
use crate::sheets::{Moved, Sheet};
use crate::sound::{FPS, Original, Wave};
use sabi_avi::{Avi, Coding, Pcm};

/// Нарисовать нынешнюю сцену без сетки и значков. `transparent` — пустое место остаётся прозрачным.
pub fn frame(app: &mut App, target: &RenderTarget, transparent: bool) -> Result<image::RgbaImage, String> {
    let lens = crate::cast::lens(&app.stage, &app.studio.project, target.width as f32 / target.height as f32);
    let shown = Shown {
        axes: false,
        wireframe: app.view.wireframe,
        ghost: false,
        hidden: false,
        finish: true,
        transparent,
        map: false,
        classic: app.is_legacy(),
    };
    let ctx = app.view.ctx.clone().unwrap_or_default();
    app.writing = true;
    let whole = app.effect_pixels(None, lens, [target.width, target.height], shown, &ctx);
    app.writing = false;
    let whole_image = |pixels| image::RgbaImage::from_raw(target.width, target.height, pixels).ok_or_else(|| "размер кадра".into());
    if let Some(mut pixels) = whole {
        pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
        return whole_image(pixels);
    }
    let project = &app.studio.project;
    let (device, queue) = (&app.gpu.device, &app.gpu.queue);
    let mut pixels = read_back(device, queue, target, |encoder| {
        app.cast.render(device, queue, &app.renderer, encoder, target, project, lens, shown, &app.backs, None);
    })?;
    if transparent {
        clean(&mut pixels, crate::cast::Cast::light(project, shown, &lens).background);
    }
    whole_image(pixels)
}

/// Убрать цвет фона из полупрозрачных точек: иначе на другом фоне вокруг модели была бы видна кайма.
fn clean(pixels: &mut [u8], background: [f32; 3]) {
    for [r, g, b, a] in pixels.as_chunks_mut::<4>().0 {
        if !(1..255).contains(a) {
            continue;
        }
        let part = f32::from(*a) / 255.0;
        for (c, back) in [r, g, b].into_iter().zip(background) {
            *c = ((f32::from(*c) - back * 255.0 * (1.0 - part)) / part).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// Цель отрисовки ровно такого размера: картинка мельче заказанной никому не нужна.
fn whole(app: &App, [w, h]: [u32; 2]) -> Result<RenderTarget, String> {
    let made = pmx_render::caught(&app.gpu.device, || RenderTarget::with(&app.gpu.device, w, h, app.quality));
    made.map_err(|e| t!("видеокарта не может нарисовать картинку {}×{}: {}", w, h, e))
}

pub fn picture(app: &mut App, path: &Path) -> Result<(), String> {
    let [w, h] = app.studio.project.settings.size;
    let target = whole(app, [w, h])?;
    // Как MMD: на месте фона — прозрачность, если файл её хранит.
    let image = frame(app, &target, crate::pictures::keeps_alpha(path))?;
    crate::pictures::write(image, path)
}

/// Чем сжать видео.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Mp4,
    Jpeg,
    Raw,
}

/// Кодек Windows и его настройки.
#[derive(Clone, Default)]
struct Codec {
    name: String,
    state: Vec<u8>,
}

impl Format {
    const ALL: [Self; 3] = [Self::Mp4, Self::Jpeg, Self::Raw];

    fn name(self) -> &'static str {
        match self {
            Format::Mp4 => "MP4, H.264",
            Format::Jpeg => t!("AVI, кадры JPEG"),
            Format::Raw => t!("AVI без сжатия"),
        }
    }
    fn extension(self) -> &'static str {
        if self == Format::Mp4 { "mp4" } else { "avi" }
    }
}

/// Что записать: заполняется в окне.
pub struct Plan {
    pub from: u32,
    pub to: u32,
    pub fps: f32,
    /// Частота, как её набрали в прежнем виде.
    typed: String,
    pub format: Format,
    pub sound: bool,
    /// Мегабит в секунду для MP4.
    pub rate: u32,
    /// Куда писать, если место уже выбрано.
    path: Option<PathBuf>,
    /// Прежний вид: кодеки Windows, последним — «без сжатия»; какой выбран и чем писать.
    codecs: Vec<String>,
    chosen: usize,
    codec: Option<Codec>,
    /// У выбранного кодека есть своё окно настройки.
    settings: bool,
}

impl Plan {
    pub fn new(app: &App) -> Self {
        let set = &app.studio.project.settings;
        let [w, h] = set.size;
        // Столько, чтобы мелкие узоры ткани не рассыпались на квадраты.
        let rate = (u64::from(w) * u64::from(h) * 60 / 10_000_000).clamp(8, 160) as u32;
        let to = if set.to > 0 { set.to } else { app.studio.project.last_frame() };
        // MMD каждый раз предлагает 30 кадров в секунду.
        let fps = if app.is_legacy() { 30.0 } else { 60.0 };
        let mut codecs = Vec::new();
        if app.is_legacy() {
            #[cfg(windows)]
            codecs.extend(sabi_avi::codec::names());
            codecs.push(t!("без сжатия").to_owned());
        }
        let format = if app.is_legacy() { Format::Raw } else { Format::Mp4 };
        let chosen = codecs.len().saturating_sub(1);
        let sound = app.player.is_some();
        let typed = fps.to_string();
        Self { from: set.from, to, fps, typed, format, sound, rate, path: None, codecs, chosen, codec: None, settings: false }
    }

    /// Писать в этот файл.
    pub fn aim(&mut self, path: PathBuf) {
        self.path = Some(path);
    }

    /// Выбрать кодек из списка. Ложь — кодек не работает, видео будет без сжатия, как и предупреждает MMD.
    fn choose(&mut self, i: usize) -> bool {
        self.chosen = i;
        (self.codec, self.settings) = (None, false);
        if i + 1 >= self.codecs.len() {
            return true;
        }
        let name = self.codecs[i].clone();
        #[cfg(windows)]
        {
            if !sabi_avi::codec::starts(&name) {
                return false;
            }
            self.settings = sabi_avi::codec::has_settings(&name);
        }
        self.codec = Some(Codec { name, state: Vec::new() });
        true
    }
}

/// Помещается ли картинка в MP4.
fn fits(app: &App, format: Format) -> bool {
    format != Format::Mp4 || app.studio.project.settings.size.iter().all(|s| *s <= 4096 && s % 2 == 0)
}

fn begin(app: &mut App, path: &Path, plan: &Plan) {
    // Как MMD: годится ли кодек, видно только теперь, и если нет — видео не пишется вовсе.
    #[cfg(windows)]
    if let Some(codec) = &plan.codec {
        use sabi_avi::codec::{Encoder, Fault};
        match Encoder::new(&codec.name, &codec.state, app.studio.project.settings.size, plan.fps).map(|_| ()) {
            Ok(()) => {}
            Err(Fault::Input) => return app.inform("DirectShow", t!("Кодек не принимает картинку такого размера.")),
            Err(_) => return app.inform("DirectShow", t!("Выбранный кодек использовать нельзя.")),
        }
    }
    match Export::start(app, path, plan) {
        Ok(export) => app.export = Some(export),
        Err(e) => app.fail(e),
    }
}

impl App {
    /// Спросить, куда записать видео.
    pub(crate) fn pick_video(&mut self, extensions: &[&str]) -> Option<PathBuf> {
        let name = self.path.as_ref().and_then(|p| p.file_stem()).map_or_else(|| "video".into(), |n| n.to_string_lossy().into_owned());
        self.pick_new("видео", t!("записать видео"), &format!("{name}.{}", extensions[0]), extensions)
    }
}

/// Японское окно просторнее английского.
const JAPANESE: &[Moved] = &[
    ([8.0, 19.0], [8.0, 24.0, 0.0, 0.0]),
    ([81.0, 18.0], [81.0, 23.0, 0.0, 0.0]),
    ([55.0, 16.0], [55.0, 21.0, 0.0, 0.0]),
    ([8.0, 32.0], [8.0, 42.0, 0.0, 0.0]),
    ([87.0, 32.0], [87.0, 46.0, 0.0, 0.0]),
    ([55.0, 30.0], [55.0, 40.0, 0.0, 0.0]),
    ([95.0, 30.0], [95.0, 40.0, 0.0, 0.0]),
    ([8.0, 46.0], [8.0, 61.0, 0.0, 0.0]),
    ([56.0, 46.0], [56.0, 62.0, 0.0, 0.0]),
    ([8.0, 60.0], [8.0, 80.0, 0.0, 0.0]),
    ([56.0, 60.0], [56.0, 81.0, 0.0, 0.0]),
    ([68.0, 72.0], [68.0, 93.0, 0.0, 0.0]),
    ([8.0, 88.0], [8.0, 108.0, 0.0, 0.0]),
    ([9.0, 96.0], [9.0, 119.0, 0.0, 0.0]),
    ([134.0, 111.0], [134.0, 134.0, 0.0, 0.0]),
    ([40.0, 132.0], [40.0, 152.0, 0.0, 0.0]),
    ([105.0, 132.0], [105.0, 152.0, 0.0, 0.0]),
];

/// Окно «AVI-out» прежнего вида.
pub fn sheet(app: &mut App, ui: &mut egui::Ui, plan: &mut Plan) -> bool {
    let mut s = Sheet::new(ui, 184.0, if crate::i18n::japanese() { 170.0 } else { 150.0 }).japanese(JAPANESE);
    s.text(8.0, 5.0, 45.0, t!("размер AVI"));
    s.text(84.0, 5.0, 6.0, "x");
    s.text(122.0, 5.0, 40.0, t!("точек"));
    // Размер здесь только показан: меняют его в «Вид → размер экрана».
    let size = app.studio.project.settings.size;
    for (x, name, side) in [(55.0, t!("ширина"), 0), (92.0, t!("высота"), 1)] {
        s.number_if(name, x, 2.0, 25.0, size[side] as f32, 0, false);
    }
    s.text(8.0, 19.0, 45.0, t!("частота кадров"));
    s.text(81.0, 18.0, 15.0, "fps");
    // Частота в MMD дробная и сверху ничем не ограничена. Снизу граница наша: звук одного кадра должен помещаться в память.
    if let Some(typed) = s.field(t!("частота кадров"), 55.0, 16.0, 20.0, &plan.typed)
        && let Some(fps) = crate::sheets::leading::<f32>(&typed.replace(',', ".")).filter(|v| v.is_finite() && *v > 0.0)
    {
        (plan.fps, plan.typed) = (fps.max(0.1), typed);
    }
    s.start(crate::sheets::OPENED, &plan.typed);
    s.text(8.0, 32.0, 45.0, t!("какие кадры"));
    s.text(87.0, 32.0, 8.0, "~");
    for (x, name, value) in [(55.0, t!("с кадра"), &mut plan.from), (95.0, t!("по кадр"), &mut plan.to)] {
        if let Some(v) = s.number(name, x, 30.0, 30.0, *value as f32, 0) {
            *value = v.max(0.0) as u32;
        }
    }
    let (wave, solid) = if crate::i18n::japanese() { ("WAVE出力", "3D出力") } else { ("WAVE", "3D-AVI") };
    s.text(8.0, 46.0, 45.0, wave);
    let heard = app.player.is_some();
    if s.check_if(56.0, 46.0, 100.0, t!("писать WAVE"), plan.sound && heard, heard) {
        plan.sound = !plan.sound;
    }
    // MMD сам гасит эти два флажка, если драйвер не включил NVIDIA 3D Vision, а новые его не знают.
    s.text(8.0, 60.0, 45.0, solid);
    s.check_if(56.0, 60.0, 120.0, "NVIDIA 3D Vision", false, false);
    s.check_if(68.0, 72.0, 112.0, t!("только левая половина (для Discover)"), false, false);
    s.text(8.0, 88.0, 100.0, t!("чем сжимать видео"));
    if let Some(i) = s.combo(t!("чем сжимать видео"), 9.0, 96.0, 168.0, &plan.codecs, Some(plan.chosen), true)
        && i != plan.chosen
        && !plan.choose(i)
    {
        app.inform("DirectShow", t!("Этот кодек не работает через DirectShow.\n\nВидео будет записано без сжатия."));
    }
    let tune = s.button([134.0, 111.0, 37.0, 12.0], t!("настроить"), plan.settings);
    #[cfg(windows)]
    if let Some(codec) = plan.codec.as_mut().filter(|_| tune) {
        sabi_avi::codec::settings(&codec.name, sabi_ui::native::main().unwrap_or_default(), &mut codec.state);
    }
    #[cfg(not(windows))]
    let _ = tune;
    match s.finish([40.0, 132.0], [105.0, 132.0], 38.0) {
        None => true,
        Some(false) => false,
        Some(true) if plan.to < plan.from => {
            app.inform(t!("ВНИМАНИЕ"), t!("Последний кадр раньше первого!"));
            true
        }
        Some(true) => {
            if let Some(path) = plan.path.take().or_else(|| app.pick_video(&["avi"])) {
                begin(app, &path, plan);
            }
            false
        }
    }
}

/// Окно вывода видео. Возвращает, оставить ли его открытым.
pub fn dialog(app: &mut App, ui: &mut egui::Ui, plan: &mut Plan) -> bool {
    let mut open = true;
    egui::Grid::new("вывод видео").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(t!("вид файла"));
        egui::ComboBox::from_id_salt("вид файла").selected_text(plan.format.name()).width(170.0).show_ui(ui, |ui| {
            for format in Format::ALL {
                ui.selectable_value(&mut plan.format, format, format.name());
            }
        });
        ui.end_row();
        ui.label(t!("размер картинки"));
        let size = &mut app.studio.project.settings.size;
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut size[0]).range(16..=16384));
            ui.label("×");
            ui.add(egui::DragValue::new(&mut size[1]).range(16..=16384));
        });
        ui.end_row();
        ui.label(t!("кадры"));
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut plan.from).range(0..=plan.to));
            ui.label("–");
            ui.add(egui::DragValue::new(&mut plan.to).range(plan.from..=u32::MAX));
        });
        ui.end_row();
        ui.label(t!("кадров в секунде"));
        ui.horizontal(|ui| {
            for fps in [24.0, 30.0, 60.0] {
                ui.selectable_value(&mut plan.fps, fps, fps.to_string());
            }
        });
        ui.end_row();
        if plan.format == Format::Mp4 {
            ui.label(t!("мегабит в секунду"));
            ui.add(egui::DragValue::new(&mut plan.rate).range(1..=400));
            ui.end_row();
        }
    });
    ui.add_enabled(app.player.is_some(), egui::Checkbox::new(&mut plan.sound, t!("со звуком")));
    let seconds = (plan.to - plan.from) as f32 / FPS;
    ui.weak(t!("длина: {} с", format!("{seconds:.1}")));
    let too_big = !fits(app, plan.format);
    if too_big {
        ui.label(t!("Для MP4 стороны картинки должны быть чётными и не больше 4096."));
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.add_enabled(!too_big, egui::Button::new(t!("записать…"))).clicked()
            && let Some(path) = app.pick_video(&[plan.format.extension()])
        {
            begin(app, &path, plan);
            open = false;
        }
        open &= !ui.button(t!("отмена")).clicked();
    });
    open
}

/// Кадр и его звук.
type Piece = (image::RgbaImage, Vec<u8>);

/// Звук видео.
enum Track {
    /// Переведённый в 16 бит стерео с такой частотой.
    Mixed(Arc<Wave>, u32),
    /// Из файла WAV как есть.
    Own(Original),
}

impl Track {
    fn pcm(&self) -> Pcm {
        match self {
            Track::Mixed(_, rate) => (*rate, 2).into(),
            Track::Own(original) => original.pcm.clone(),
        }
    }
}

/// Сколько кадров в видео, если шкала уходит от первого кадра на столько. MMD пишет, пока не кончится последний
/// кадр отрезка.
fn count(frames: u32, fps: f32, classic: bool) -> u32 {
    if classic {
        return ((f64::from(frames) + 1.0) * f64::from(fps) / f64::from(FPS)).ceil() as u32;
    }
    ((f64::from(frames) * f64::from(fps) / f64::from(FPS)) as u32).saturating_add(1)
}

/// На сколько кадров шкалы от первого отстоит последний записанный, если записано `done` из `count`.
/// Когда запись кончилась, а файл ещё дописывается, это остаётся последний кадр.
fn reached(done: u32, count: u32, fps: f32) -> u32 {
    (f64::from(done.min(count).saturating_sub(1)) * f64::from(FPS) / f64::from(fps)) as u32
}

/// Идущая запись видео: рисует окно, сжимает и пишет отдельный поток.
pub struct Export {
    path: PathBuf,
    target: RenderTarget,
    send: Option<SyncSender<Piece>>,
    writer: Option<JoinHandle<Result<(), String>>>,
    sound: Option<Track>,
    from: u32,
    to: u32,
    fps: f32,
    done: u32,
    count: u32,
    /// Прежний вид показывает в отдельном окне готовые кадры: последний из них и когда он показан.
    shown: Option<(egui::TextureHandle, Instant)>,
    /// Проект и кадр до записи: незаписанные правки возвращаются на место.
    before: Option<(Project, f32)>,
}

impl Export {
    pub fn start(app: &mut App, path: &Path, plan: &Plan) -> Result<Self, String> {
        app.stop();
        let size = app.studio.project.settings.size;
        // Кодировщики MP4 знают только две частоты.
        let rate = |wave: &Wave| if wave.rate == 44_100 { 44_100 } else { 48_000 };
        // MMD пишет звук, только когда запись идёт с самого начала.
        let heard = plan.sound && (plan.from == 0 || !app.is_legacy());
        let own = || {
            let avi = app.is_legacy() && plan.format != Format::Mp4;
            app.studio.project.settings.sound.as_deref().filter(|_| avi).and_then(Original::load).map(Track::Own)
        };
        let player = app.player.as_ref().filter(|_| heard);
        let sound = player.map(|p| own().unwrap_or_else(|| Track::Mixed(p.wave.clone(), rate(&p.wave))));
        let heard = sound.as_ref().map(Track::pcm);
        let (send, receive) = sync_channel::<Piece>(3);
        let (own, format, fps, bits) = (path.to_owned(), plan.format, plan.fps, plan.rate.saturating_mul(1_000_000));
        let codec = plan.codec.clone();
        let writer = std::thread::spawn(move || match codec {
            Some(codec) => squeeze(&own, size, &codec, fps, heard, &receive),
            None => write(&own, size, format, fps, bits, heard, &receive),
        });
        let frames = plan.to.saturating_sub(plan.from);
        Ok(Self {
            path: path.to_owned(),
            target: whole(app, size)?,
            send: Some(send),
            writer: Some(writer),
            sound,
            from: plan.from,
            to: plan.to,
            fps: plan.fps,
            done: 0,
            count: count(frames, plan.fps, app.is_legacy()),
            shown: None,
            before: Some((app.studio.project.clone(), app.studio.frame())),
        })
    }

    pub fn progress(&self) -> f32 {
        self.done as f32 / self.count.max(1) as f32
    }

    /// Запомнить кадр, который покажет окно записи.
    fn show(&mut self, ctx: &egui::Context, image: &image::RgbaImage) {
        let side = ctx.input(|i| i.max_texture_side) as u32;
        let (w, h) = image.dimensions();
        let small;
        // Кадр больше, чем берёт видеокарта: показывается уменьшенным.
        let image = if w.max(h) > side {
            let by = f64::from(side) / f64::from(w.max(h));
            let fit = |v: u32| ((f64::from(v) * by) as u32).clamp(1, side);
            small = image::imageops::thumbnail(image, fit(w), fit(h));
            &small
        } else {
            image
        };
        let pixels = egui::ColorImage::from_rgba_unmultiplied([image.width() as usize, image.height() as usize], image.as_raw());
        let options = egui::TextureOptions::LINEAR;
        match &mut self.shown {
            Some((shown, at)) => {
                shown.set(pixels, options);
                *at = Instant::now();
            }
            None => self.shown = Some((ctx.load_texture("кадр записи", pixels, options), Instant::now())),
        }
    }

    /// Название окна записи: какой кадр шкалы уже записан и который будет последним.
    fn title(&self) -> String {
        if self.done == 0 {
            return t!("Запись…").to_owned();
        }
        let at = self.from + reached(self.done, self.count, self.fps);
        // Пробел впереди — тоже от MMD.
        format!(" {}", t!("записывается кадр {} (до кадра {})", at, self.to))
    }

    /// Окно записи MMD: в нём ровно тот кадр, что пишется, точка в точку. Истина — просят остановить.
    /// Своё главное окно MMD на это время прячет, а у нас оно остаётся: кадры рисует именно оно.
    fn watch(&self, ctx: &egui::Context) -> bool {
        let scale = ctx.pixels_per_point();
        let size = egui::vec2(self.target.width as f32, self.target.height as f32) / scale;
        let id = egui::Id::unique("окно записи");
        if sabi_ui::pane::is_apart(ctx) {
            sabi_ui::pane::place(ctx, egui::ViewportId(id), || egui::pos2(100.0, 100.0) / scale);
        }
        let mut open = true;
        let frame = egui::Frame::NONE.fill(egui::Color32::BLACK);
        let window = sabi_ui::pane::Window::new(self.title()).id(id).open(&mut open).fixed_size(size).frame(frame);
        let escaped = window.show(ctx, |ui| {
            let place = ui.allocate_exact_size(size, egui::Sense::hover()).0;
            if let Some((shown, _)) = &self.shown {
                egui::Image::new(shown).paint_at(ui, place);
            }
            ui.input(|i| i.key_pressed(egui::Key::Escape))
        });
        !open || escaped == Some(true) || ctx.input(|i| i.key_pressed(egui::Key::Escape))
    }

    /// Звук одного кадра видео.
    fn heard(&self) -> Vec<u8> {
        let Some(track) = &self.sound else { return Vec::new() };
        let rate = track.pcm().rate();
        let place = |frame: u32| (f64::from(frame) * f64::from(rate) / f64::from(self.fps)) as u64;
        let start = f64::from(self.from) / f64::from(FPS);
        let wave = match track {
            Track::Mixed(wave, _) => wave,
            Track::Own(original) => {
                let skipped = (start * f64::from(rate)) as u64;
                return original.part(skipped + place(self.done), skipped + place(self.done + 1));
            }
        };
        (place(self.done)..place(self.done + 1))
            .flat_map(|i| {
                let at = (start + i as f64 / f64::from(rate)) * f64::from(wave.rate);
                let (index, part) = (at as usize, at.fract() as f32);
                let [a, b] = [index, index + 1].map(|k| wave.samples.get(k).copied().unwrap_or_default());
                [0, 1].map(|c| ((a[c] + (b[c] - a[c]) * part).clamp(-1.0, 1.0) * 32767.0) as i16)
            })
            .flat_map(i16::to_le_bytes)
            .collect()
    }
}

/// Спросить, остановить ли запись.
fn stops() -> bool {
    use sabi_ui::native::{Buttons, Sign, ask};
    ask(t!("запись"), t!("Остановить запись?"), Buttons::YesNo, Sign::Question).unwrap_or(true)
}

/// Записать AVI, отдавая кадры кодеку Windows.
#[cfg(windows)]
fn squeeze(path: &Path, size: [u32; 2], codec: &Codec, fps: f32, sound: Option<Pcm>, receive: &Receiver<Piece>) -> Result<(), String> {
    let encoder = sabi_avi::codec::Encoder::new(&codec.name, &codec.state, size, fps).map_err(|e| format!("{}: {e:?}", codec.name))?;
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let file = std::io::BufWriter::with_capacity(1 << 20, file);
    let mut out = Avi::packed(file, size, fps, encoder.picture(), sound).map_err(|e| e.to_string())?;
    let put = |out: &mut Avi<_>, frames: Vec<sabi_avi::codec::Packed>| {
        frames.iter().try_for_each(|(data, key)| out.ready(data, *key)).map_err(|e| e.to_string())
    };
    for (image, heard) in receive {
        put(&mut out, encoder.frame(&image)?)?;
        out.sound(&heard).map_err(|e| e.to_string())?;
    }
    put(&mut out, encoder.finish())?;
    out.finish().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(not(windows))]
fn squeeze(_: &Path, _: [u32; 2], codec: &Codec, _: f32, _: Option<Pcm>, _: &Receiver<Piece>) -> Result<(), String> {
    Err(codec.name.clone())
}

fn write(
    path: &Path,
    size: [u32; 2],
    format: Format,
    fps: f32,
    bits: u32,
    sound: Option<Pcm>,
    receive: &Receiver<Piece>,
) -> Result<(), String> {
    if format == Format::Mp4 {
        let mut out = Mp4::create(path, size, fps, bits, sound.map(|s| (s.rate(), 2)))?;
        for (image, heard) in receive {
            out.frame(&image)?;
            out.sound(&heard.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect::<Vec<_>>())?;
        }
        return out.finish();
    }
    let coding = if format == Format::Raw { Coding::Raw } else { Coding::Jpeg };
    let work = || -> std::io::Result<()> {
        let file = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(path)?);
        let mut out = Avi::new(file, size, fps, coding, sound)?;
        for (image, heard) in receive {
            out.frame(&image)?;
            out.sound(&heard)?;
        }
        out.finish().map(|_| ())
    };
    work().map_err(|e| e.to_string())
}

/// Сделать очередную часть записи: окно при этом живо.
pub fn step(app: &mut App, ctx: &egui::Context) {
    let Some(mut export) = app.export.take() else { return };
    let began = Instant::now();
    let mut cancelled = false;
    let legacy = app.is_legacy();
    if legacy {
        // Окно стоит поверх главного; пока ответа ждёт другое окно, главное закрыло уже оно.
        sabi_ui::pane::hold(ctx, !app.dialogs.iter().any(|d| d.waits(true)));
        // MMD останавливает запись по Esc, спросив; то, что успело записаться, остаётся.
        if export.watch(ctx) && export.done < export.count && stops() {
            export.count = export.done;
        }
    } else {
        egui::Modal::new(egui::Id::unique("идёт запись")).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.label(t!("Записывается видео: {}", crate::files::name(&export.path)));
            ui.add(egui::ProgressBar::new(export.progress()).show_percentage());
            ui.weak(t!("кадр {} из {}", export.done, export.count));
            cancelled = ui.button(t!("прервать")).clicked();
        });
    }
    let mut failed = None;
    while !cancelled && failed.is_none() && export.done < export.count && began.elapsed().as_millis() < 60 {
        let frame = export.from as f32 + export.done as f32 * FPS / export.fps;
        let first = export.done == 0;
        // С кадра, на котором стоим, волосы и одежда в MMD движутся дальше.
        let jump = first && (!legacy || app.jump || frame != app.studio.frame());
        app.stand(frame, if jump { Staging::Jump } else { Staging::Advance(1.0 / export.fps) }, first);
        app.film(true);
        let heard = export.heard();
        match self::frame(app, &export.target, false) {
            Ok(image) => {
                // Чаще, чем обновляется окно, кадры показывать незачем.
                let fresh = export.shown.as_ref().is_some_and(|(_, at)| at.elapsed().as_millis() < 40);
                if legacy && (!fresh || export.done + 1 >= export.count) {
                    export.show(ctx, &image);
                }
                // Поток записи закрылся раньше времени — причина придёт от него.
                if export.send.as_ref().is_none_or(|s| s.send((image, heard)).is_err()) {
                    export.done = export.count;
                }
            }
            Err(e) => failed = Some(e),
        }
        export.done += 1;
    }
    ctx.request_repaint();
    if !cancelled && failed.is_none() {
        if export.done < export.count {
            app.export = Some(export);
            return;
        }
        export.send = None;
        if export.writer.as_ref().is_some_and(|w| !w.is_finished()) {
            export.done = export.count;
            app.export = Some(export);
            return;
        }
    }
    export.send = None;
    let written = export.writer.take().map_or(Ok(()), |w| w.join().unwrap_or_else(|_| Err("panic".into())));
    if let Some((project, frame)) = export.before.take() {
        app.studio.project = project;
        app.studio.look_at(frame);
        app.jump = true;
    }
    if cancelled {
        let _ = std::fs::remove_file(&export.path);
        app.say(t!("запись видео прервана"));
    } else if let Err(e) = failed.map_or(written, Err) {
        if legacy {
            return app
                .inform(t!("AVI не сохранён"), t!("Не удалось записать файл: {}\nПроверьте, не открыт ли он в другой программе.", e));
        }
        app.fail(t!("не удалось записать видео: {}", e));
    } else {
        app.say(t!("видео записано: {}", crate::files::name(&export.path)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MMD пишет, пока не кончится последний кадр отрезка.
    #[test]
    fn the_last_frame_is_filmed_whole_in_the_old_look() {
        for (frames, fps, classic, modern) in
            [(300, 30.0, 301, 301), (300, 15.0, 151, 151), (300, 60.0, 602, 601), (301, 24.0, 242, 241), (300, 29.97, 301, 300)]
        {
            assert_eq!((count(frames, fps, true), count(frames, fps, false)), (classic, modern), "{frames} {fps}");
        }
    }

    /// В названии окна стоит кадр, который уже записан, а не следующий.
    #[test]
    fn the_title_names_the_frame_just_written() {
        let named = |done, fps| reached(done, count(300, fps, true), fps);
        assert_eq!([1, 2, 301, 302].map(|done| named(done, 30.0)), [0, 1, 300, 300]);
        assert_eq!([1, 2, 3, 602].map(|done| named(done, 60.0)), [0, 0, 1, 300]);
        assert_eq!([1, 2].map(|done| named(done, 15.0)), [0, 2]);
    }

    /// Кодеком Windows записано — проигрывателем Windows прочитано.
    #[cfg(windows)]
    #[test]
    fn a_film_squeezed_by_a_codec_plays() {
        let name = "MJPEG Compressor".to_owned();
        if !sabi_avi::codec::names().contains(&name) {
            return;
        }
        let path = std::env::temp_dir().join(format!("sabi-кодек-{}.avi", std::process::id()));
        let (send, receive) = sync_channel::<Piece>(8);
        for i in 0..6u8 {
            let image = image::RgbaImage::from_pixel(64, 48, image::Rgba([200, i * 10, 30, 255]));
            send.send((image, vec![0; 6400])).unwrap();
        }
        drop(send);
        squeeze(&path, [64, 48], &Codec { name, state: Vec::new() }, 30.0, Some((48_000, 2).into()), &receive).unwrap();
        let mut film = crate::media::Movie::open(&path).unwrap();
        assert_eq!(film.size(), (64, 48));
        let [r, _, b, _] = film.frame(0.0).unwrap().get_pixel(30, 20).0;
        assert!(r > 180 && b < 60, "{r} {b}");
        drop(film);
        std::fs::remove_file(path).unwrap();
    }
}
