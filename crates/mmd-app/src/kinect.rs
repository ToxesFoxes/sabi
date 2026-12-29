//! Захват движения прежнего вида: датчик Kinect через `DxOpenNI.dll`, как в MMD. Суставы человека
//! сглаживаются, по ним поворачиваются кости выбранной модели, а запись ложится ключами.

mod body;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, Rect, pos2, vec2};
use mmd_scene::{BoneValue, Id, LINEAR, Target};
#[cfg(windows)]
use pmx_effect::{Refusal, Sensor};

use crate::app::App;
use body::Body;

/// Больше кадров за одну запись MMD не берёт.
const LONGEST: usize = 12_600;
/// Шаг отсчёта перед записью.
const COUNT: Duration = Duration::from_millis(1500);

/// Не Windows: датчика нет.
#[cfg(not(windows))]
pub struct Sensor {
    version: u8,
}

#[cfg(not(windows))]
impl Sensor {
    fn is_tracking(&self) -> bool {
        false
    }
    fn next(&self, _: bool) {}
    fn joint(&self, _: i32) -> [f32; 3] {
        [0.0, -999.0, 0.0]
    }
    fn picture(&self) -> Option<([usize; 2], Vec<u8>)> {
        None
    }
}

/// Записанные позы: по кадрам, в порядке `body::BONES`.
type Frames = Vec<Vec<BoneValue>>;

struct Actor {
    body: Body,
    /// Идущая запись.
    frames: Option<Frames>,
    /// Версия библиотеки, когда запись начали: от неё зависит, какие кости пишутся.
    version: u8,
}

struct Work {
    sensor: Sensor,
    /// Датчик заменён записью `.oni`.
    file: bool,
    tracking: bool,
    /// 0 — покой, 1–3 — отсчёт, 4 — запись.
    stage: u8,
    since: Instant,
    actors: HashMap<Id, Actor>,
    picture: Option<egui::TextureHandle>,
    next: Instant,
}

#[derive(Default)]
pub struct Kinect(Option<Work>);

impl Kinect {
    pub fn is_on(&self) -> bool {
        self.0.is_some()
    }
    /// Человек виден целиком: можно записывать.
    pub fn is_tracking(&self) -> bool {
        self.0.as_ref().is_some_and(|w| w.tracking)
    }
    pub fn is_capturing(&self) -> bool {
        self.0.as_ref().is_some_and(|w| w.stage > 0)
    }
}

/// Пункт меню «Kinect»: включить или выключить.
pub fn toggle(app: &mut App) {
    if app.kinect.is_on() { stop(app) } else { start(app, None) }
}

/// Открыть запись датчика. Работающий датчик сперва выключается.
pub fn open(app: &mut App, oni: PathBuf) {
    stop(app);
    start(app, Some(&oni));
}

fn start(app: &mut App, oni: Option<&Path>) {
    let library = app.home.join("Data").join("DxOpenNI.dll");
    if !library.is_file() {
        let text = t!(
            "В папке Data нет файла DxOpenNI.dll.\n\nСкачайте его с http://www.geocities.jp/higuchuu4/index_e.htm\nи положите в папку Data."
        );
        return app.inform("Kinect", text);
    }
    #[cfg(windows)]
    match Sensor::open(&library, &app.home, oni, sabi_ui::native::main().unwrap_or_default(), !crate::i18n::japanese()) {
        Ok(sensor) => {
            let mut actors = HashMap::new();
            if let Target::Model(id) = app.studio.target {
                actors.insert(id, Actor { body: Body::default(), frames: None, version: sensor.version });
            }
            let now = Instant::now();
            let file = oni.is_some();
            app.kinect.0 = Some(Work { sensor, file, tracking: false, stage: 0, since: now, actors, picture: None, next: now });
        }
        Err(Refusal::Broken) => app.inform(
            "Kinect",
            t!("OpenNI не работает: похоже, он установлен неудачно.\nПереустановите OpenNI так, чтобы заработал его пример NiUserTracker."),
        ),
        Err(Refusal::Old) => app.inform("Kinect", t!("Не та версия DxOpenNI.dll\n(нужна версия 1.30)")),
        Err(Refusal::Version) => app.inform("Kinect", t!("Не та версия DxOpenNI.dll\n(нужна версия 1.30, 1.40 или 1.50)")),
        // Библиотека уже всё сказала сама.
        Err(Refusal::Silent) => {}
    }
    #[cfg(not(windows))]
    let _ = oni;
}

/// Выключить датчик: поза возвращается к ключам.
pub fn stop(app: &mut App) {
    if app.kinect.0.take().is_some() {
        app.studio.seek(app.studio.frame());
        app.jump = true;
    }
}

/// Пункт меню «захват»: начать отсчёт или остановить запись.
pub fn capture(app: &mut App) {
    if let Some(work) = &mut app.kinect.0 {
        work.stage = u8::from(work.stage == 0);
        work.since = Instant::now();
        if work.stage > 0 {
            app.jump = true;
            let version = work.sensor.version;
            work.actors.values_mut().for_each(|a| a.version = version);
        }
    }
}

/// Кадр датчика: снять суставы, поставить позу, записать её.
pub fn step(app: &mut App, ctx: &egui::Context) {
    if app.play.is_some() || app.export.is_some() {
        return;
    }
    let man = app.view.kinect[2];
    let [mirror, lost, _] = app.view.kinect;
    let Some(work) = &mut app.kinect.0 else { return };
    let now = Instant::now();
    // Запись датчика идёт 30 кадров в секунду, а сам датчик — не чаще картинки.
    let limit = if work.file { Some(30) } else { app.studio.project.settings.fps_limit };
    if now < work.next {
        return ctx.request_repaint_after(work.next - now);
    }
    if let Some(fps) = limit {
        work.next = (work.next + Duration::from_secs_f32(1.0 / fps.max(1) as f32)).max(now);
    }
    ctx.request_repaint();

    let before = work.tracking;
    work.tracking = work.sensor.is_tracking();
    work.sensor.next(work.file || work.stage > 0);
    if man && let Some((size, pixels)) = work.sensor.picture() {
        let image = egui::ColorImage::from_rgba_unmultiplied(size, &pixels);
        match &mut work.picture {
            Some(texture) => texture.set(image, Default::default()),
            None => work.picture = Some(ctx.load_texture("датчик", image, Default::default())),
        }
    }
    let Target::Model(id) = app.studio.target else {
        work.stage = 0;
        return;
    };
    if !work.tracking {
        work.stage = 0;
        return;
    }
    if !before {
        app.jump = true;
    }
    if (1..4).contains(&work.stage) && now - work.since >= COUNT {
        work.stage += 1;
        work.since = now;
    }
    let version = work.sensor.version;
    let actor = work.actors.entry(id).or_insert_with(|| Actor { body: Body::default(), frames: None, version });
    let joints = body::joints(version).map(|(index, slot)| (slot, work.sensor.joint(index).into()));
    // Сглаживание — на десятую долю секунды.
    actor.body.take(joints, (app.fps / 10.0) as usize);
    if actor.frames.as_ref().is_some_and(|f| f.len() >= LONGEST) {
        work.stage = 0;
    }
    let ended = if work.stage == 4 {
        actor.frames.get_or_insert_default();
        None
    } else {
        actor.frames.take()
    };
    let Some(model) = app.studio.model_mut() else { return };
    let bones = body::BONES.map(|b| model.asset.bone(b.0));
    let ik = |name: &str| {
        let bone = model.asset.bone(name);
        model.asset.ik.iter().zip(&model.now.show.ik).any(|(b, on)| Some(*b) == bone && *on)
    };
    let feet = [ik("左足ＩＫ"), ik("右足ＩＫ")];
    let tall = |name: &str| model.asset.bone(name).map(|b| model.asset.pmx.bones[b].position[1]);
    let pose = actor.body.pose(body::Wish { mirror, lost, feet, leg: tall("左足"), ankle: tall("左足首") });
    let mut row = vec![BoneValue::default(); bones.len()];
    for ((bone, (position, rotation)), kept) in bones.iter().zip(pose).zip(&mut row) {
        if let Some(value) = bone.and_then(|b| model.now.bones.get_mut(b)) {
            value.position = position.unwrap_or(value.position);
            value.rotation = rotation.unwrap_or(value.rotation);
            *kept = BoneValue { curves: [LINEAR; 4], ..*value };
        }
    }
    if let Some(frames) = &mut actor.frames {
        frames.push(row);
    }
    if let Some(frames) = ended {
        let version = actor.version;
        stop(app);
        write(app, &bones, &frames, version, feet);
    }
}

/// Положить запись ключами от нынешнего кадра.
fn write(app: &mut App, bones: &[Option<usize>; body::BONES.len()], frames: &Frames, version: u8, feet: [bool; 2]) {
    let first = app.studio.at();
    app.studio.edit(|studio| {
        studio.clear_key_selection();
        let Some(model) = studio.model_mut() else { return };
        for (i, bone) in bones.iter().enumerate() {
            let (name, since, kind) = body::BONES[i];
            // Ногу ведёт либо IK, либо колено.
            let led = feet[usize::from(name.starts_with('右'))];
            let silent = name.ends_with("足ＩＫ") && !led || name.ends_with("ひざ") && led;
            let Some(bone) = bone.filter(|_| !silent && version >= since) else { continue };
            for (at, row) in (first..).zip(frames) {
                let mut value = row[i];
                if kind == body::Kind::Turn {
                    value.position = Default::default();
                }
                model.bones[bone].insert(at, mmd_scene::Key { value, selected: true });
            }
        }
    });
    app.studio.seek(first as f32);
    app.jump = true;
}

/// Поверх картинки: человек, каким его видит датчик, отсчёт и надпись о записи.
pub fn draw(app: &App, painter: &egui::Painter, rect: Rect) {
    let Some(work) = &app.kinect.0 else { return };
    let at = |left: f32, top: f32, right: f32, bottom: f32| {
        Rect::from_min_max(pos2(rect.right() - left, rect.top() + top), pos2(rect.right() - right, rect.top() + bottom))
    };
    if let Some(picture) = work.picture.as_ref().filter(|_| app.view.kinect[2]) {
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(picture.id(), at(220.0, 0.0, 60.0, 120.0), whole, Color32::WHITE);
    }
    if (1..4).contains(&work.stage) {
        let place = at(160.0, 30.0, 120.0, 90.0).center();
        for (shift, color) in [(2.0, Color32::from_black_alpha(187)), (0.0, Color32::from_white_alpha(187))] {
            let digit = (4 - work.stage).to_string();
            painter.text(place + vec2(shift, shift), Align2::CENTER_CENTER, digit, crate::theme::classic_bold(60.0), color);
        }
    }
    if work.stage == 4 {
        let text = t!("Запись (Esc — стоп)");
        painter.text(at(200.0, 120.0, 80.0, 140.0).center(), Align2::CENTER_CENTER, text, crate::theme::classic(15.0), Color32::RED);
    }
}
