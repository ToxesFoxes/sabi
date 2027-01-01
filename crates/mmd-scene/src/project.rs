//! Данные сцены. Копия проекта дешёвая: модели и дорожки общие, пока их не правят.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use glam::{Quat, Vec3};
use pmx_anim::bezier_in;

use crate::asset::Asset;
use crate::track::{Blend, Key, Track};

/// Модель или аксессуар сцены. Номер не меняется при перестановке и не достаётся другим.
pub type Id = u32;

/// Кость другой модели.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BoneRef {
    pub model: Id,
    pub bone: usize,
}

/// Кривая сглаживания: x1, y1, x2, y2 от 0 до 127.
pub type Curve = [u8; 4];
pub const LINEAR: Curve = [20, 20, 107, 107];

fn ease(curve: Curve, t: f32) -> f32 {
    bezier_in(curve.map(|v| f32::from(v) / 127.0), t, 12)
}

fn mix(a: Vec3, b: Vec3, curves: &[Curve], t: f32) -> Vec3 {
    Vec3::from_array(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * ease(curves[i], t)))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoneValue {
    pub position: Vec3,
    pub rotation: Quat,
    /// X, Y, Z, поворот.
    pub curves: [Curve; 4],
    pub physics_off: bool,
}

impl Default for BoneValue {
    fn default() -> Self {
        Self { position: Vec3::ZERO, rotation: Quat::IDENTITY, curves: [LINEAR; 4], physics_off: false }
    }
}

impl Blend for BoneValue {
    fn blend(&self, next: &Self, t: f32, _: bool) -> Self {
        Self {
            position: mix(self.position, next.position, &next.curves, t),
            rotation: self.rotation.slerp(next.rotation, ease(next.curves[3], t)),
            curves: next.curves,
            physics_off: self.physics_off,
        }
    }
}

/// Внешний родитель кости.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Outer {
    /// Нет: кость идёт за своим родителем.
    #[default]
    Own,
    /// «Земля»: кость стоит относительно мира, как бы ни двигался свой родитель.
    World,
    Bone(BoneRef),
}

impl Outer {
    pub fn bone(self) -> Option<BoneRef> {
        if let Self::Bone(at) = self { Some(at) } else { None }
    }
}

/// Показ модели, включённые IK и внешние родители костей.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShowValue {
    pub visible: bool,
    /// По списку `Asset::ik`.
    pub ik: Vec<bool>,
    /// По списку `Asset::parentable`.
    pub parents: Vec<Outer>,
    /// Строка «root»: за этой костью идут все кости без своего родителя и без своей привязки. «Земля» здесь — то же, что «нет».
    pub root: Outer,
}

impl ShowValue {
    /// Модель видна, все IK включены, привязок нет.
    pub fn fresh(asset: &Asset) -> Self {
        Self { visible: true, ik: vec![true; asset.ik.len()], parents: vec![Outer::Own; asset.parentable.len()], root: Outer::Own }
    }

    /// Кости, к которым модель привязана.
    pub(crate) fn targets(&self) -> impl Iterator<Item = BoneRef> {
        self.parents.iter().chain([&self.root]).filter_map(|p| p.bone())
    }

    /// Убрать привязки к этой модели.
    fn forget(&mut self, id: Id) {
        let gone = |p: &&mut Outer| p.bone().is_some_and(|b| b.model == id);
        self.parents.iter_mut().chain([&mut self.root]).filter(gone).for_each(|p| *p = Outer::Own);
    }
}

impl Blend for ShowValue {
    fn blend(&self, _: &Self, _: f32, _: bool) -> Self {
        self.clone()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraValue {
    /// Точка, на которую смотрит камера. У следящей за костью — сдвиг от кости в осях самой камеры,
    /// и третьего числа у него нет: его место в MMD занимает расстояние.
    pub target: Vec3,
    /// Углы как в файле, радианы.
    pub rotation: Vec3,
    /// От точки до глаза; у обычной камеры отрицательное.
    pub distance: f32,
    pub fov: f32,
    /// Без перспективы.
    pub flat: bool,
    pub follow: Option<BoneRef>,
    /// X, Y, Z, поворот, расстояние, угол обзора.
    pub curves: [Curve; 6],
}

impl Default for CameraValue {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 10.0, 0.0),
            rotation: Vec3::ZERO,
            distance: -45.0,
            fov: 30.0,
            flat: false,
            follow: None,
            curves: [LINEAR; 6],
        }
    }
}

impl Blend for CameraValue {
    fn blend(&self, next: &Self, t: f32, cut: bool) -> Self {
        // Соседние кадры — это смена плана, а не движение.
        if cut {
            return *self;
        }
        Self {
            target: mix(self.target, next.target, &next.curves, t),
            rotation: self.rotation.lerp(next.rotation, ease(next.curves[3], t)),
            distance: self.distance + (next.distance - self.distance) * ease(next.curves[if self.follow.is_some() { 2 } else { 4 }], t),
            fov: self.fov + (next.fov - self.fov) * ease(next.curves[5], t),
            flat: self.flat,
            follow: self.follow,
            curves: next.curves,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightValue {
    pub color: Vec3,
    pub direction: Vec3,
}

impl Default for LightValue {
    fn default() -> Self {
        // Не ровно 154/256: таким MMD пишет нетронутый свет в проект.
        Self { color: Vec3::splat(0.602), direction: Vec3::new(-0.5, -1.0, 0.5) }
    }
}

impl Blend for LightValue {
    fn blend(&self, next: &Self, t: f32, _: bool) -> Self {
        Self { color: self.color.lerp(next.color, t), direction: self.direction.lerp(next.direction, t) }
    }
}

/// Тень моделей друг на друге: 0 — нет, 1 и 2 — способы MMD.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowValue {
    pub mode: u8,
    /// Как в файле: (10000 − число на панели) / 100000.
    pub distance: f32,
}

impl Default for ShadowValue {
    fn default() -> Self {
        Self { mode: 1, distance: 0.01125 }
    }
}

impl ShadowValue {
    /// Число на панели; ползунок держит его в пределах 0..=9999.
    pub fn range(&self) -> f32 {
        10000.0 - self.distance * 100_000.0
    }
    /// Пределов здесь нет: в поле MMD можно набрать любое число.
    pub fn set_range(&mut self, range: f32) {
        self.distance = (10000.0 - range) / 100_000.0;
    }
}

impl Blend for ShadowValue {
    fn blend(&self, next: &Self, t: f32, _: bool) -> Self {
        Self { mode: self.mode, distance: self.distance + (next.distance - self.distance) * t }
    }

    fn blend_classic(&self, _: &Self, _: f32, _: bool) -> Self {
        *self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GravityValue {
    pub acceleration: f32,
    pub direction: Vec3,
    pub noise: i32,
    pub noisy: bool,
}

impl Default for GravityValue {
    fn default() -> Self {
        Self { acceleration: 9.8, direction: Vec3::NEG_Y, noise: 10, noisy: false }
    }
}

impl Blend for GravityValue {
    fn blend(&self, next: &Self, t: f32, _: bool) -> Self {
        Self {
            acceleration: self.acceleration + (next.acceleration - self.acceleration) * t,
            direction: self.direction.lerp(next.direction, t),
            ..*self
        }
    }

    fn blend_classic(&self, next: &Self, t: f32, cut: bool) -> Self {
        // Дробь отбрасывается.
        let noise = (next.noise.wrapping_sub(self.noise) as f32 * t) as i32;
        Self { noise: self.noise.wrapping_add(noise), ..self.blend(next, t, cut) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaceValue {
    pub visible: bool,
    /// Непрозрачность, 0..=1.
    pub opacity: f32,
    pub shadow: bool,
    pub parent: Option<BoneRef>,
    pub position: Vec3,
    /// Радианы.
    pub rotation: Vec3,
    pub scale: f32,
}

impl Default for PlaceValue {
    fn default() -> Self {
        Self { visible: true, opacity: 1.0, shadow: true, parent: None, position: Vec3::ZERO, rotation: Vec3::ZERO, scale: 1.0 }
    }
}

impl Blend for PlaceValue {
    fn blend(&self, next: &Self, t: f32, _: bool) -> Self {
        Self {
            opacity: self.opacity + (next.opacity - self.opacity) * t,
            position: self.position.lerp(next.position, t),
            rotation: self.rotation.lerp(next.rotation, t),
            scale: self.scale + (next.scale - self.scale) * t,
            ..*self
        }
    }

    fn blend_classic(&self, next: &Self, t: f32, cut: bool) -> Self {
        Self { position: self.position, rotation: self.rotation, ..self.blend(next, t, cut) }
    }
}

/// Нынешнее состояние модели: то, что на экране.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelNow {
    pub bones: Vec<BoneValue>,
    /// Кость изменена, а ключ не записан.
    pub changed: Vec<bool>,
    pub morphs: Vec<f32>,
    pub show: ShowValue,
}

/// Как читать ключи моделей.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    /// По правилам MMD.
    pub classic: bool,
    /// Между ключом с физикой и ключом без неё отпускать кость сразу: она идёт из позы, где её застала физика.
    pub release: bool,
}

/// Кость, которую водит физика: где та её держала и откуда отпустила.
#[derive(Clone, Copy, Debug, Default)]
struct Led {
    found: Option<(Vec3, Quat)>,
    /// Кадр ключа, с которого кость отпущена, и её поза тогда.
    caught: Option<(u32, Vec3, Quat)>,
}

/// Главной кости нет: в MMD так после кнопки «unregisted».
pub const NO_BONE: usize = usize::MAX;

#[derive(Clone, Debug)]
pub struct Model {
    pub id: Id,
    pub asset: Arc<Asset>,
    pub name: String,
    pub name_en: String,
    pub bones: Vec<Track<BoneValue>>,
    pub morphs: Vec<Track<f32>>,
    pub show: Track<ShowValue>,
    pub now: ModelNow,
    led: BTreeMap<usize, Led>,
    pub edge_width: f32,
    /// Сложение цвета вместо смешивания.
    pub additive: bool,
    pub self_shadow: bool,
    /// Выбранные кости: их поворачивают, двигают и записывают.
    pub selected: Vec<bool>,
    /// Кость, чьё имя и числа показаны, или [`NO_BONE`].
    pub active: usize,
    /// Выбранный морф каждой панели — номер морфа модели.
    pub panel_morphs: [Option<usize>; 4],
    /// Раскрыта ли группа шкалы.
    pub open: Vec<bool>,
    /// Подсвеченные строки шкалы: морфы и «показ, IK, OP». Строка кости подсвечена, когда выбрана кость.
    pub morph_rows: Vec<bool>,
    pub show_row: bool,
}

impl Model {
    pub fn new(id: Id, asset: Arc<Asset>) -> Self {
        let show = ShowValue::fresh(&asset);
        let (bones, morphs) = (asset.pmx.bones.len(), asset.pmx.morphs.len());
        let mut selected = vec![false; bones];
        selected.iter_mut().take(1).for_each(|s| *s = true);
        Self {
            id,
            name: asset.pmx.info.name.clone(),
            name_en: if asset.pmx.info.name_en.is_empty() { asset.pmx.info.name.clone() } else { asset.pmx.info.name_en.clone() },
            bones: vec![Track::new(BoneValue::default()); bones],
            morphs: vec![Track::new(0.0); morphs],
            show: Track::new(show.clone()),
            now: ModelNow { bones: vec![BoneValue::default(); bones], changed: vec![false; bones], morphs: vec![0.0; morphs], show },
            led: BTreeMap::new(),
            edge_width: 1.0,
            additive: false,
            self_shadow: true,
            selected,
            active: 0,
            panel_morphs: std::array::from_fn(|p| asset.panels[p].first().copied()),
            open: vec![false; asset.groups.len()],
            morph_rows: vec![false; morphs],
            show_row: false,
            asset,
        }
    }

    /// Состояние по ключам на этом кадре.
    pub fn sample(&self, frame: f32) -> ModelNow {
        ModelNow {
            bones: self.bones.iter().map(|t| t.at(frame)).collect(),
            changed: vec![false; self.bones.len()],
            morphs: self.morphs.iter().map(|t| t.at(frame)).collect(),
            show: self.show.at(frame),
        }
    }

    /// Взять нынешнее состояние из ключей.
    pub(crate) fn seek(&mut self, frame: f32, reading: Reading) {
        let mut now = self.sample(frame);
        if reading.classic {
            for (bone, value) in now.bones.iter_mut().enumerate() {
                *value = self.bone_by_rules(bone, frame, reading.release);
            }
        }
        self.now = now;
    }

    /// Положение кости по правилам MMD.
    fn bone_by_rules(&mut self, bone: usize, frame: f32, release: bool) -> BoneValue {
        // Ключи скрытых костей MMD не исполняет: такая кость стоит, где стояла.
        if self.asset.is_hidden(bone) {
            return self.now.bones[bone];
        }
        let ((mut from, key), next) = self.bones[bone].around(frame);
        let (mut start, next) = (key.value, next.map(|(to, key)| (to, key.value)));
        let exact = frame <= from as f32;
        let slot = self.asset.slot(bone);
        let Some((to, next)) = next else {
            if !exact && slot.is_some_and(|s| from < self.parent_span(s, frame).0) {
                // Последний ключ записан ещё при прежнем родителе.
                (start.position, start.rotation) = (Vec3::ZERO, Quat::IDENTITY);
            }
            return start;
        };
        if release && self.asset.physical[bone] && !start.physics_off && next.physics_off {
            (from, start.position, start.rotation) = self.catch(bone, from, to, exact);
            start.physics_off = true;
        }
        if exact {
            return start;
        }
        if let Some(slot) = slot {
            let (since, until) = self.parent_span(slot, frame);
            if from < since && since < to {
                return BoneValue { physics_off: start.physics_off, ..next };
            }
            if until.is_some_and(|until| from < until && until <= to) {
                return BoneValue { curves: next.curves, ..start };
            }
        }
        start.blend_classic(&next, (frame - from as f32) / (to - from) as f32, to - from == 1)
    }

    /// С какого кадра у кости нынешний внешний родитель и с какого — следующий.
    fn parent_span(&self, slot: usize, frame: f32) -> (u32, Option<u32>) {
        let whole = frame as u32;
        let parent = |key: &Key<ShowValue>| key.value.parents.get(slot).copied().unwrap_or_default();
        let now = parent(self.show.around(frame).0.1);
        let past = self.show.range(0, whole).map(|(f, k)| (f, parent(k)));
        let since = past.fold((0, None), |(since, was), (f, p)| if was == Some(p) { (since, was) } else { (f, Some(p)) }).0;
        let until = self.show.range(whole.saturating_add(1), u32::MAX).find(|(_, k)| parent(k) != now).map(|(f, _)| f);
        (since, until)
    }

    /// Откуда отпущена кость между ключами `from` и `to`. Поза запоминается один раз на отрезок, а на самом ключе — заново.
    fn catch(&mut self, bone: usize, from: u32, to: u32, anew: bool) -> (u32, Vec3, Quat) {
        let key = self.bones[bone].get(from).map_or_else(BoneValue::default, |k| k.value);
        let led = self.led.entry(bone).or_default();
        match led.caught.filter(|(at, ..)| !anew && (from..to).contains(at)) {
            Some(caught) => caught,
            None => {
                let (position, rotation) = led.found.unwrap_or((key.position, key.rotation));
                *led.caught.insert((from, position, rotation))
            }
        }
    }

    /// Кости, которые физика ведёт, а какой-нибудь ключ отпускает: надо помнить, где она их держит.
    pub(crate) fn released(&self) -> Vec<usize> {
        let lets_go = |b: &usize| self.asset.physical[*b] && self.bones[*b].keys().any(|(_, k)| k.value.physics_off);
        (0..self.bones.len()).filter(lets_go).collect()
    }

    pub(crate) fn remember(&mut self, found: &crate::stage::Found) {
        self.led.entry(found.bone).or_default().found = Some((found.position, found.rotation));
    }

    pub fn last_frame(&self) -> u32 {
        let bones = self.bones.iter().map(Track::last_frame);
        bones.chain(self.morphs.iter().map(Track::last_frame)).chain([self.show.last_frame()]).max().unwrap_or(0)
    }

    /// Те же ли ключи у модели; что из них выбрано, не важно.
    pub(crate) fn same_keys(&self, other: &Self) -> bool {
        let bones = self.bones.iter().zip(&other.bones).all(|(a, b)| a.same(b));
        bones && self.morphs.iter().zip(&other.morphs).all(|(a, b)| a.same(b)) && self.show.same(&other.show)
    }

    /// Сделать модель прежней, не трогая того, что в ней выбрано.
    pub(crate) fn put_back(&mut self, old: &Self) {
        let keys = !self.same_keys(old);
        let mut old = old.clone();
        std::mem::swap(&mut old.selected, &mut self.selected);
        std::mem::swap(&mut old.morph_rows, &mut self.morph_rows);
        std::mem::swap(&mut old.open, &mut self.open);
        std::mem::swap(&mut old.led, &mut self.led);
        (old.active, old.panel_morphs, old.show_row) = (self.active, self.panel_morphs, self.show_row);
        if !keys {
            std::mem::swap(&mut old.bones, &mut self.bones);
            std::mem::swap(&mut old.morphs, &mut self.morphs);
            std::mem::swap(&mut old.show, &mut self.show);
        }
        *self = old;
    }

    pub fn selected_bones(&self) -> impl Iterator<Item = usize> + '_ {
        self.selected.iter().enumerate().filter(|(_, s)| **s).map(|(i, _)| i)
    }
}

#[derive(Clone, Debug)]
pub struct Accessory {
    pub id: Id,
    pub asset: Arc<Asset>,
    pub name: String,
    pub track: Track<PlaceValue>,
    pub now: PlaceValue,
    pub additive: bool,
}

impl Accessory {
    pub fn new(id: Id, asset: Arc<Asset>) -> Self {
        let name = asset.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let first = PlaceValue { visible: true, ..Default::default() };
        Self { id, asset, name, track: Track::new(first), now: first, additive: false }
    }

    /// Положение аксессуара без привязки. Поворот собирается, как у MMD: Z, затем X, затем Y.
    pub fn local(place: &PlaceValue) -> glam::Mat4 {
        let r = place.rotation;
        let turn = Quat::from_rotation_y(r.y) * Quat::from_rotation_x(r.x) * Quat::from_rotation_z(r.z);
        glam::Mat4::from_scale_rotation_translation(Vec3::splat(place.scale), turn, place.position)
    }
}

/// Картинка или видео позади сцены.
#[derive(Clone, Debug, PartialEq)]
pub struct Backdrop {
    pub path: Option<PathBuf>,
    pub shown: bool,
    pub x: i32,
    pub y: i32,
    pub scale: f32,
}

impl Default for Backdrop {
    fn default() -> Self {
        Self { path: None, shown: false, x: 0, y: 0, scale: 1.0 }
    }
}

/// Всё, что настраивается пунктами меню и хранится в проекте.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Размер картинки.
    pub size: [u32; 2],
    pub sound: Option<PathBuf>,
    pub video: Backdrop,
    pub picture: Backdrop,
    pub information: bool,
    pub axes: bool,
    pub ground_shadow: bool,
    pub ground_shadow_brightness: f32,
    pub ground_shadow_clear: bool,
    pub self_shadow: bool,
    pub black_background: bool,
    pub edge_color: [u8; 3],
    /// Предел кадров в секунду; `None` — без предела.
    pub fps_limit: Option<u32>,
    pub physics: crate::stage::PhysicsMode,
    pub floor: bool,
    pub repeat: bool,
    /// Проигрывать с текущего кадра и остаться на том, где остановились.
    pub start_here: bool,
    pub stop_here: bool,
    /// Отрезок проигрывания; 0 — не задан.
    pub from: u32,
    pub to: u32,
    /// Сколько первых аксессуаров рисуется до моделей; остальные — после них.
    pub accessories_after: usize,
    /// Что видно на текстурах с именем `screen.bmp`: 0 — сам файл, 1 — весь кадр, 2 — его середина 4:3, 3 — видео с фона.
    pub capture: u8,
    /// «track»: при правке модели камера, свет и аксессуары идут за своими ключами; иначе остаются, где стояли.
    pub tracking: bool,
    pub pivot: Pivot,
}

/// Вокруг чего вращается и за чем следует вид при правке модели.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pivot {
    #[default]
    Origin,
    Model,
    Bone,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            size: [512, 384],
            sound: None,
            video: Backdrop::default(),
            picture: Backdrop::default(),
            information: false,
            axes: true,
            ground_shadow: true,
            ground_shadow_brightness: 1.0,
            ground_shadow_clear: true,
            self_shadow: true,
            black_background: false,
            edge_color: [0; 3],
            fps_limit: Some(60),
            physics: crate::stage::PhysicsMode::OnOff,
            floor: true,
            repeat: false,
            start_here: false,
            stop_here: false,
            from: 0,
            to: 0,
            accessories_after: 1,
            capture: 0,
            tracking: false,
            pivot: Pivot::Origin,
        }
    }
}

/// Сцена целиком. Порядок моделей — порядок рисования.
#[derive(Clone, Debug)]
pub struct Project {
    pub models: Vec<Model>,
    /// Порядок расчёта: модель, к которой привязана другая, считается раньше.
    pub order: Vec<Id>,
    pub accessories: Vec<Accessory>,
    pub camera: Track<CameraValue>,
    pub light: Track<LightValue>,
    pub shadow: Track<ShadowValue>,
    pub gravity: Track<GravityValue>,
    pub camera_now: CameraValue,
    pub light_now: LightValue,
    pub shadow_now: ShadowValue,
    pub gravity_now: GravityValue,
    pub settings: Settings,
    /// Где сейчас точка, вокруг которой вращается вид при правке модели.
    pub pivot: Vec3,
    pub(crate) next_id: Id,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            models: Vec::new(),
            order: Vec::new(),
            accessories: Vec::new(),
            camera: Track::new(CameraValue::default()),
            light: Track::new(LightValue::default()),
            shadow: Track::new(ShadowValue::default()),
            gravity: Track::new(GravityValue::default()),
            camera_now: CameraValue::default(),
            light_now: LightValue::default(),
            shadow_now: ShadowValue::default(),
            gravity_now: GravityValue::default(),
            settings: Settings::default(),
            pivot: Vec3::ZERO,
            next_id: 1,
        }
    }
}

impl Project {
    pub fn add_model(&mut self, asset: Arc<Asset>) -> Id {
        let id = self.new_id();
        self.models.push(Model::new(id, asset));
        self.order.push(id);
        id
    }

    pub fn add_accessory(&mut self, asset: Arc<Asset>) -> Id {
        let id = self.new_id();
        self.accessories.push(Accessory::new(id, asset));
        id
    }

    fn new_id(&mut self) -> Id {
        self.next_id += 1;
        self.next_id - 1
    }

    /// Убрать модель и все привязки к ней.
    pub fn remove_model(&mut self, id: Id) {
        self.models.retain(|m| m.id != id);
        self.order.retain(|m| *m != id);
        let gone = |r: &Option<BoneRef>| r.is_some_and(|r| r.model == id);
        for model in &mut self.models {
            model.show.each(|_, k| k.value.targets().any(|p| p.model == id), |k| k.value.forget(id));
            model.now.show.forget(id);
        }
        for accessory in &mut self.accessories {
            accessory.track.each(|_, k| gone(&k.value.parent), |k| k.value.parent = None);
            accessory.now.parent = accessory.now.parent.filter(|r| r.model != id);
        }
        self.camera.each(|_, k| gone(&k.value.follow), |k| k.value.follow = None);
        self.camera_now.follow = self.camera_now.follow.filter(|r| r.model != id);
    }

    pub fn model(&self, id: Id) -> Option<&Model> {
        self.models.iter().find(|m| m.id == id)
    }

    pub fn model_mut(&mut self, id: Id) -> Option<&mut Model> {
        self.models.iter_mut().find(|m| m.id == id)
    }

    /// Аксессуары в том порядке, в каком их добавляли: так их нумерует файл проекта. Окно, как и MMD,
    /// перечисляет их в порядке рисования — это сам список `accessories`.
    pub(crate) fn listed(&self) -> Vec<&Accessory> {
        let mut list: Vec<&Accessory> = self.accessories.iter().collect();
        list.sort_by_key(|a| a.id);
        list
    }

    pub fn accessory(&self, id: Id) -> Option<&Accessory> {
        self.accessories.iter().find(|a| a.id == id)
    }

    pub fn accessory_mut(&mut self, id: Id) -> Option<&mut Accessory> {
        self.accessories.iter_mut().find(|a| a.id == id)
    }

    /// Заполнить нынешнее состояние из ключей. Незаписанные правки пропадают, как в MMD.
    pub fn seek(&mut self, frame: f32) {
        self.seek_by(frame, Reading::default());
    }

    pub fn seek_by(&mut self, frame: f32, reading: Reading) {
        for model in &mut self.models {
            model.seek(frame, reading);
        }
        self.seek_stage(frame, reading.classic);
    }

    /// То же для камеры, света и аксессуаров.
    pub fn seek_stage(&mut self, frame: f32, classic: bool) {
        self.seek_view(frame, classic);
        for accessory in &mut self.accessories {
            accessory.now = accessory.track.at_by(frame, classic);
        }
    }

    /// То же для камеры, света, тени и притяжения.
    pub fn seek_view(&mut self, frame: f32, classic: bool) {
        self.camera_now = self.camera.at_by(frame, classic);
        self.light_now = self.light.at_by(frame, classic);
        self.shadow_now = self.shadow.at_by(frame, classic);
        self.gravity_now = self.gravity.at_by(frame, classic);
    }

    pub fn last_frame(&self) -> u32 {
        let stage = [self.camera.last_frame(), self.light.last_frame(), self.shadow.last_frame(), self.gravity.last_frame()];
        let accessories = self.accessories.iter().map(|a| a.track.last_frame());
        self.models.iter().map(Model::last_frame).chain(stage).chain(accessories).max().unwrap_or(0)
    }
}
