//! Движение, подготовленное к выборке: ключи разложены по костям и морфам
//! и отсортированы по кадрам.

use std::collections::{HashMap, HashSet};

use glam::{Quat, Vec3};
use mmd_format::pmx::Pmx;
use mmd_format::text::FixedText;
use mmd_format::vmd::Vmd;

/// Значение кривой сглаживания VMD в точке `t` (0..=1). Кривая — кубическая
/// Безье от (0,0) до (1,1) с управляющими точками (x1,y1) и (x2,y2).
pub fn bezier(curve: [f32; 4], t: f32) -> f32 {
    // У кривых, которые в середине встают отвесно, одинарной точности не хватает: ответ уходил на полпроцента.
    let at = |a: f32, b: f32, s: f64| {
        let inv = 1.0 - s;
        3.0 * inv * inv * s * f64::from(a) + 3.0 * inv * s * s * f64::from(b) + s * s * s
    };
    let [x1, y1, x2, y2] = curve;
    // Прямая — самый частый случай, и считать её нечего.
    if x1 == y1 && x2 == y2 {
        return t;
    }
    // x(s) монотонна, поэтому параметр ищется делением пополам.
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..32 {
        let mid = (low + high) * 0.5;
        if at(x1, x2, mid) < f64::from(t) {
            low = mid;
        } else {
            high = mid;
        }
    }
    at(y1, y2, (low + high) * 0.5) as f32
}

/// То же с одинарной точностью и за столько делений пополам, сколько их сделано. MMD делает двенадцать.
pub fn bezier_in(curve: [f32; 4], t: f32, steps: u32) -> f32 {
    let at = |a: f32, b: f32, s: f32| {
        let inv = 1.0 - s;
        3.0 * inv * inv * s * a + 3.0 * inv * s * s * b + s * s * s
    };
    let [x1, y1, x2, y2] = curve;
    if x1 == y1 && x2 == y2 {
        return t;
    }
    let (mut low, mut high) = (0.0f32, 1.0f32);
    for _ in 0..steps {
        let mid = (low + high) * 0.5;
        if at(x1, x2, mid) < t {
            low = mid;
        } else {
            high = mid;
        }
    }
    at(y1, y2, (low + high) * 0.5)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct BoneKey {
    frame: u32,
    translation: Vec3,
    rotation: Quat,
    /// Кривые для X, Y, Z и поворота на отрезке, который заканчивается этим ключом.
    curves: [[f32; 4]; 4],
}

/// Смещение и поворот кости относительно исходной позы.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoneSample {
    pub translation: Vec3,
    pub rotation: Quat,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Motion {
    bones: HashMap<String, Vec<BoneKey>>,
    morphs: HashMap<String, Vec<(u32, f32)>>,
    /// Включён ли IK кости с данного кадра.
    ik: HashMap<String, Vec<(u32, bool)>>,
    /// Кадры всех ключей IK по порядку, о чьих бы костях они ни были.
    ik_frames: Vec<u32>,
    pub last_frame: u32,
}

/// Имя в том виде, в каком его хранит VMD: не длиннее 15 байт Shift-JIS.
/// Имена модели сравниваются с именами движения именно так. MMD обрывает длинное имя посреди знака, и обрывок
/// раскодируется в знак замены: он и отличает такое имя от имени, которое кончается здесь само.
pub fn motion_name(name: &str) -> String {
    // Имя из ключа IK обрывается на двадцатом байте, и до пятнадцати его ещё надо укоротить.
    let rest = name.trim_end_matches(char::REPLACEMENT_CHARACTER);
    let cut = FixedText::<15>::cut(rest).text();
    if cut == rest { name.to_owned() } else { cut }
}

/// Под какими именами движение может знать кость или морф модели.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    /// Имя, обрезанное по байтам, как его пишет MMD.
    cut: String,
    /// Имя, обрезанное по целым знакам: так пишут другие программы и Sabi до 0.7.0 включительно. Его нет, если оно то же самое
    /// или если это настоящее имя другой кости: «右前スカート裾先» обрезается до «右前スカート裾».
    whole: Option<String>,
}

impl Track {
    /// Для всех костей модели или для всех её морфов сразу: чужие имена нужны, чтобы не отдать их длинным соседям.
    pub fn all<'a>(names: impl Iterator<Item = &'a str>) -> Vec<Self> {
        let names: Vec<(&str, String)> = names.map(|name| (name, motion_name(name))).collect();
        let taken: HashSet<&str> = names.iter().map(|(_, cut)| cut.as_str()).collect();
        let whole = |name: &str| Some(FixedText::<15>::new(name).text()).filter(|whole| !taken.contains(whole.as_str()));
        names.iter().map(|(name, cut)| Self { cut: cut.clone(), whole: whole(name) }).collect()
    }

    /// Это имя из файла — имя этой дорожки.
    pub fn is(&self, name: &str) -> bool {
        self.cut == motion_name(name) || self.whole.as_deref() == Some(name)
    }

    fn keys<'a, T>(&self, tracks: &'a HashMap<String, T>) -> Option<&'a T> {
        tracks.get(&self.cut).or_else(|| tracks.get(self.whole.as_ref()?))
    }
}

/// Найти ключи вокруг кадра: последний не позже него и первый после.
pub(crate) fn around<T>(keys: &[T], frame: f32, frame_of: impl Fn(&T) -> u32) -> (Option<&T>, Option<&T>) {
    let next = keys.partition_point(|k| frame_of(k) as f32 <= frame);
    (next.checked_sub(1).map(|i| &keys[i]), keys.get(next))
}

/// Оставить от ключей одного кадра последний. Ключи уже стоят по кадрам.
fn last_of_each<T: Copy>(keys: &mut Vec<T>, frame: impl Fn(&T) -> u32) {
    keys.dedup_by(|next, kept| {
        let same = frame(next) == frame(kept);
        if same {
            *kept = *next;
        }
        same
    });
}

/// Положение по ключам кости: до первого и после последнего держится крайнее значение.
fn bone_at(keys: &[BoneKey], frame: f32) -> Option<BoneSample> {
    let sample = |k: &BoneKey| BoneSample { translation: k.translation, rotation: k.rotation };
    Some(match around(keys, frame, |k| k.frame) {
        (Some(a), Some(b)) => {
            let t = (frame - a.frame as f32) / (b.frame - a.frame) as f32;
            let axis = |i: usize| a.translation[i] + (b.translation[i] - a.translation[i]) * bezier(b.curves[i], t);
            BoneSample { translation: Vec3::new(axis(0), axis(1), axis(2)), rotation: a.rotation.slerp(b.rotation, bezier(b.curves[3], t)) }
        }
        (Some(only), None) | (None, Some(only)) => sample(only),
        (None, None) => return None,
    })
}

fn morph_at(keys: &[(u32, f32)], frame: f32) -> Option<f32> {
    Some(match around(keys, frame, |k| k.0) {
        (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (frame - a.0 as f32) / (b.0 - a.0) as f32,
        (Some(only), None) | (None, Some(only)) => only.1,
        (None, None) => return None,
    })
}

impl Motion {
    pub fn from_vmd(vmd: &Vmd) -> Self {
        Self::named(vmd, motion_name)
    }

    /// Движение для «Трансформаций» и проигрывателя PMX Editor: дорожки начинаются с покоя,
    /// а имена сравниваются с именами модели целиком. Из ключей одного кадра действует последний в файле.
    pub fn for_editor(vmd: &Vmd) -> Self {
        Self::named(vmd, str::to_owned).starting_at_rest()
    }

    /// `ik_name` — под каким именем искать кость из ключа IK: места для имени там больше, чем в остальных ключах.
    fn named(vmd: &Vmd, ik_name: impl Fn(&str) -> String) -> Self {
        let mut motion = Motion { last_frame: vmd.last_frame(), ..Motion::default() };
        for key in &vmd.bones {
            let rotation = Quat::from_array(key.rotation);
            motion.bones.entry(key.name.text()).or_default().push(BoneKey {
                frame: key.frame,
                translation: Vec3::from(key.position),
                // Нулевой кватернион встречается в битых файлах и превратил бы модель в точку.
                rotation: if rotation.length_squared() > 1e-12 { rotation.normalize() } else { Quat::IDENTITY },
                curves: key.curves().map(|curve| curve.map(|v| f32::from(v) / 127.0)),
            });
        }
        for key in &vmd.morphs {
            motion.morphs.entry(key.name.text()).or_default().push((key.frame, key.weight));
        }
        for key in vmd.ik.iter().flatten() {
            motion.ik_frames.push(key.frame);
            for (name, enabled) in &key.states {
                motion.ik.entry(ik_name(&name.text())).or_default().push((key.frame, *enabled != 0));
            }
        }
        // Ключи в файле идут в произвольном порядке.
        motion.bones.values_mut().for_each(|keys| keys.sort_by_key(|k| k.frame));
        motion.morphs.values_mut().for_each(|keys| keys.sort_by_key(|k| k.0));
        motion.ik.values_mut().for_each(|keys| keys.sort_by_key(|k| k.0));
        motion.ik_frames.sort_unstable();
        motion
    }

    /// Начать каждую дорожку с покоя, как PMX Editor: у кого нет ключа в нулевом кадре, получает там нулевой.
    fn starting_at_rest(mut self) -> Self {
        self.bones.values_mut().for_each(|keys| last_of_each(keys, |k| k.frame));
        self.morphs.values_mut().for_each(|keys| last_of_each(keys, |k| k.0));
        for keys in self.bones.values_mut().filter(|keys| keys.first().is_some_and(|k| k.frame > 0)) {
            keys.insert(0, BoneKey { frame: 0, translation: Vec3::ZERO, rotation: Quat::IDENTITY, curves: [[0.25, 0.25, 0.75, 0.75]; 4] });
        }
        for keys in self.morphs.values_mut().filter(|keys| keys.first().is_some_and(|k| k.0 > 0)) {
            keys.insert(0, (0, 0.0));
        }
        self
    }

    /// Добавить второе движение: его дорожки заменяют одноимённые. Так тело и
    /// лицо, записанные разными файлами, проигрываются вместе.
    pub fn add(&mut self, other: Motion) {
        self.last_frame = self.last_frame.max(other.last_frame);
        self.bones.extend(other.bones);
        self.morphs.extend(other.morphs);
        self.ik.extend(other.ik);
        self.ik_frames.extend(other.ik_frames);
        self.ik_frames.sort_unstable();
    }

    /// Поставить кость в неподвижное положение: один ключ на нулевом кадре.
    /// Так задаётся ручная поза. `track` — имя в том виде, в каком его хранит
    /// VMD (см. [`motion_name`]).
    pub fn set_bone(&mut self, track: &str, sample: BoneSample) {
        let key = BoneKey { frame: 0, translation: sample.translation, rotation: sample.rotation, curves: [[0.25, 0.25, 0.75, 0.75]; 4] };
        self.bones.insert(track.to_owned(), vec![key]);
    }

    /// Убрать кость из движения: она вернётся в исходное положение.
    pub fn clear_bone(&mut self, track: &str) {
        self.bones.remove(track);
    }

    /// Задать неизменный вес морфа.
    pub fn set_morph(&mut self, track: &str, weight: f32) {
        self.morphs.insert(track.to_owned(), vec![(0, weight)]);
    }

    /// Движение ничего не трогает.
    pub fn is_empty(&self) -> bool {
        self.bones.is_empty() && self.morphs.is_empty()
    }

    /// Все кости остаются на своих местах, хотя ключи у них могут быть.
    pub fn is_still(&self) -> bool {
        let still = |k: &BoneKey| k.translation.length_squared() < 1e-12 && k.rotation.w.abs() > 1.0 - 1e-7;
        self.morphs.is_empty() && self.bones.values().flatten().all(still)
    }

    /// Есть ли в движении ключи для кости или морфа с таким именем.
    pub fn has_bone(&self, name: &str) -> bool {
        self.bones.contains_key(name)
    }

    /// Положение кости на кадре. `None` — движение эту кость не трогает.
    /// До первого ключа и после последнего держится крайнее значение.
    pub fn bone(&self, name: &str, frame: f32) -> Option<BoneSample> {
        bone_at(self.bones.get(name)?, frame)
    }

    /// То же, как бы ни было обрезано имя кости в файле.
    pub fn bone_of(&self, track: &Track, frame: f32) -> Option<BoneSample> {
        bone_at(track.keys(&self.bones)?, frame)
    }

    /// Вес морфа на кадре; между ключами меняется равномерно.
    pub fn morph(&self, name: &str, frame: f32) -> Option<f32> {
        morph_at(self.morphs.get(name)?, frame)
    }

    /// То же, как бы ни было обрезано имя морфа в файле.
    pub fn morph_of(&self, track: &Track, frame: f32) -> Option<f32> {
        morph_at(track.keys(&self.morphs)?, frame)
    }

    /// Что ключи движения говорят об IK кости на кадре; до первого ключа — ничего.
    pub fn ik_key(&self, name: &str, frame: f32) -> Option<bool> {
        self.ik.get(name).and_then(|keys| around(keys, frame, |k| k.0).0).map(|key| key.1)
    }

    /// Каким PMX Editor делает IK кости на кадре: решает последний наставший ключ, а о костях,
    /// которых в нём нет, он молчит. Пока ни один ключ не настал, весь IK включён.
    pub fn ik_switch(&self, name: &str, frame: f32) -> Option<bool> {
        let Some(latest) = around(&self.ik_frames, frame, |k| *k).0 else { return Some(true) };
        let keys = self.ik.get(name)?;
        around(keys, frame, |k| k.0).0.filter(|key| key.0 == *latest).map(|key| key.1)
    }

    /// Последний кадр движения для этой модели: ключи костей и морфов, которых в ней нет, не в счёт,
    /// а ключи IK считаются все. Имена сравниваются целиком.
    pub fn last_frame_of(&self, pmx: &Pmx) -> u32 {
        let bones = pmx.bones.iter().filter_map(|b| Some(self.bones.get(&b.name)?.last()?.frame));
        let morphs = pmx.morphs.iter().filter_map(|m| Some(self.morphs.get(&m.name)?.last()?.0));
        bones.chain(morphs).chain(self.ik_frames.last().copied()).max().unwrap_or(0)
    }

    /// Включён ли IK кости на кадре. Если движение об этом молчит, IK включён.
    pub fn ik_enabled(&self, track: &Track, frame: f32) -> bool {
        track.keys(&self.ik).and_then(|keys| around(keys, frame, |k| k.0).0).is_none_or(|key| key.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmd_format::vmd::{BoneKey as VmdBoneKey, IkKey, MorphKey};

    fn bone_key(name: &str, frame: u32, x: f32, angle: f32, curve: [u8; 4]) -> VmdBoneKey {
        let mut interpolation = [20u8; 64];
        // Одна и та же кривая для X, Y, Z и поворота.
        for (i, value) in curve.into_iter().enumerate() {
            interpolation[i * 4..i * 4 + 4].fill(value);
        }
        let rotation = Quat::from_rotation_z(angle);
        VmdBoneKey { name: name.into(), frame, position: [x, 0.0, 0.0], rotation: rotation.to_array(), interpolation }
    }

    #[test]
    fn the_curve_passes_through_its_ends_and_rises_steadily() {
        let ease = [0.4, 0.0, 0.6, 1.0];
        assert!(bezier(ease, 0.0).abs() < 1e-4);
        assert!((bezier(ease, 1.0) - 1.0).abs() < 1e-4);
        assert!((bezier(ease, 0.5) - 0.5).abs() < 1e-4, "симметричная кривая проходит через середину");
        assert!(bezier(ease, 0.25) < 0.25, "плавный разгон отстаёт от прямой");
        let mut previous = 0.0;
        for step in 1..=100 {
            let value = bezier(ease, step as f32 / 100.0);
            assert!(value >= previous);
            previous = value;
        }
        // Прямая возвращает сам параметр.
        assert_eq!(bezier([20.0 / 127.0; 4], 0.3), 0.3);
    }

    #[test]
    fn bone_keys_are_interpolated_and_held_outside_their_range() {
        let linear = [20, 20, 107, 107];
        let vmd = Vmd {
            // Ключи нарочно не по порядку.
            bones: vec![
                bone_key("кость", 30, 10.0, 1.0, linear),
                bone_key("кость", 10, 0.0, 0.0, linear),
                bone_key("другая", 0, 5.0, 0.0, linear),
            ],
            ..Vmd::default()
        };
        let motion = Motion::from_vmd(&vmd);
        assert_eq!(motion.last_frame, 30);
        assert!(motion.bone("нет такой", 0.0).is_none());

        let at = |frame: f32| motion.bone("кость", frame).unwrap();
        assert_eq!(at(0.0).translation.x, 0.0, "до первого ключа держится его значение");
        assert_eq!(at(10.0).translation.x, 0.0);
        assert!((at(20.0).translation.x - 5.0).abs() < 1e-4);
        assert!((at(25.0).translation.x - 7.5).abs() < 1e-4);
        assert_eq!(at(30.0).translation.x, 10.0);
        assert_eq!(at(99.0).translation.x, 10.0, "после последнего ключа держится его значение");
        let (axis, angle) = at(20.0).rotation.to_axis_angle();
        assert!((angle - 0.5).abs() < 1e-4 && (axis.z - 1.0).abs() < 1e-4, "поворот идёт по кратчайшей дуге");
    }

    #[test]
    fn a_motion_of_the_editor_starts_starting_at_rest() {
        let linear = [20, 20, 107, 107];
        let morph = |name: &str, frame| MorphKey { name: name.into(), frame, weight: 1.0 };
        let vmd = Vmd {
            bones: vec![bone_key("поздняя", 10, 4.0, 1.0, linear), bone_key("ранняя", 0, 4.0, 1.0, linear)],
            morphs: vec![morph("あ", 10), morph("い", 0)],
            ..Vmd::default()
        };
        let (mmd, editor) = (Motion::from_vmd(&vmd), Motion::for_editor(&vmd));
        let at = |motion: &Motion, name: &str, frame| motion.bone(name, frame).unwrap();
        assert_eq!((at(&mmd, "поздняя", 0.0).translation.x, mmd.morph("あ", 0.0)), (4.0, Some(1.0)));
        assert_eq!((at(&editor, "поздняя", 0.0).translation.x, editor.morph("あ", 0.0)), (0.0, Some(0.0)));
        let half = at(&editor, "поздняя", 5.0);
        assert!((half.translation.x - 2.0).abs() < 1e-4 && (half.rotation.to_axis_angle().1 - 0.5).abs() < 1e-4);
        assert_eq!(editor.morph("あ", 5.0), Some(0.5));
        assert_eq!((at(&editor, "ранняя", 0.0).translation.x, editor.morph("い", 0.0)), (4.0, Some(1.0)));
        assert!(editor.bone("чужая", 0.0).is_none());
    }

    #[test]
    fn easing_curves_bend_the_timing() {
        // Плавный разгон и торможение: (0.4, 0) и (0.6, 1).
        let ease = [51, 0, 76, 127];
        let vmd =
            Vmd { bones: vec![bone_key("кость", 0, 0.0, 0.0, ease), bone_key("кость", 100, 100.0, 0.0, ease)], ..Vmd::default() };
        let motion = Motion::from_vmd(&vmd);
        let x = |frame: f32| motion.bone("кость", frame).unwrap().translation.x;
        assert!(x(25.0) < 20.0, "в начале движение медленнее равномерного: {}", x(25.0));
        assert!((x(50.0) - 50.0).abs() < 0.5);
        assert!(x(75.0) > 80.0);
    }

    #[test]
    fn morph_weights_and_ik_switches_are_sampled() {
        let ik = |frame, enabled| IkKey { frame, visible: 1, states: vec![("左足ＩＫ".into(), enabled)] };
        let vmd = Vmd {
            morphs: vec![MorphKey { name: "あ".into(), frame: 10, weight: 0.0 }, MorphKey { name: "あ".into(), frame: 20, weight: 1.0 }],
            ik: Some(vec![ik(0, 1), ik(50, 0)]),
            ..Vmd::default()
        };
        let motion = Motion::from_vmd(&vmd);
        assert_eq!(motion.morph("あ", 15.0), Some(0.5));
        assert_eq!(motion.morph("あ", 0.0), Some(0.0));
        assert_eq!(motion.morph("い", 15.0), None);
        let track = |name| Track::all([name].into_iter()).remove(0);
        assert!(motion.ik_enabled(&track("左足ＩＫ"), 49.0));
        assert!(!motion.ik_enabled(&track("左足ＩＫ"), 50.0));
        assert!(motion.ik_enabled(&track("右足ＩＫ"), 50.0), "о чём движение молчит, то включено");
    }

    #[test]
    fn the_latest_ik_key_decides_as_in_pmx_editor() {
        let ik = |frame, name: &str, enabled| IkKey { frame, visible: 1, states: vec![(name.into(), enabled)] };
        let vmd = Vmd { ik: Some(vec![ik(20, "右", 0), ik(10, "左", 0)]), ..Vmd::default() };
        let motion = Motion::from_vmd(&vmd);
        assert_eq!((motion.ik_switch("左", 9.0), motion.ik_switch("нет", 9.0)), (Some(true), Some(true)));
        assert_eq!((motion.ik_switch("左", 15.0), motion.ik_switch("右", 15.0)), (Some(false), None));
        assert_eq!((motion.ik_switch("左", 20.0), motion.ik_switch("右", 20.0)), (None, Some(false)));
        assert_eq!(Motion::default().ik_switch("左", 0.0), Some(true));
    }

    #[test]
    fn a_motion_ends_with_the_last_key_of_this_model() {
        let linear = [20, 20, 107, 107];
        let mut vmd = Vmd {
            bones: vec![bone_key("кость", 30, 0.0, 0.0, linear), bone_key("чужая", 90, 0.0, 0.0, linear)],
            morphs: vec![MorphKey { name: "あ".into(), frame: 40, weight: 0.0 }, MorphKey { name: "い".into(), frame: 80, weight: 0.0 }],
            ..Vmd::default()
        };
        let named = |name: &str| mmd_format::pmx::Bone { name: name.into(), ..Default::default() };
        let mut pmx = Pmx { bones: vec![named("кость")], ..Pmx::default() };
        assert_eq!(Motion::from_vmd(&vmd).last_frame_of(&pmx), 30);
        vmd.ik = Some(vec![IkKey { frame: 60, visible: 1, states: vec![("чужая".into(), 1)] }]);
        assert_eq!(Motion::from_vmd(&vmd).last_frame_of(&pmx), 60, "ключи IK считаются все");
        pmx.bones.clear();
        vmd.ik = None;
        assert_eq!(Motion::from_vmd(&vmd).last_frame_of(&pmx), 0);
    }

    #[test]
    fn long_model_names_match_their_truncated_motion_names() {
        assert_eq!(motion_name("左足ＩＫ"), "左足ＩＫ");
        // Пятнадцатый байт — половина знака. Имя, которое раскодировано из движения, больше не меняется.
        let cut = motion_name("とても長い名前のボーン");
        assert_eq!(cut, "とても長い名前\u{FFFD}");
        assert_eq!(motion_name(&cut), cut);
        // PMX Editor имён не режет; в ключах IK помещается двадцать байт.
        let name = "とても長い名前ＩＫ";
        let vmd = Vmd { ik: Some(vec![IkKey { frame: 0, visible: 1, states: vec![(name.into(), 0)] }]), ..Vmd::default() };
        assert_eq!((Motion::for_editor(&vmd).ik_key(name, 0.0), Motion::from_vmd(&vmd).ik_key(name, 0.0)), (Some(false), None));
    }
}
