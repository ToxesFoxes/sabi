//! Проект MikuMikuDance (`.pmm`, «Polygon Movie maker 0002»): модели и
//! аксессуары сцены со всеми ключами, камера, свет, звук, фон и состояние окна.
//!
//! Описание повторяет файл поле в поле, поэтому чтение и запись дают те же
//! байты. Ключи в файле связаны в цепочки: у каждой дорожки есть начальный ключ
//! (кадр 0), а остальные лежат общим списком и ссылаются на соседей номерами.
//! Разложить их по дорожкам и собрать обратно помогают [`Keys::chains`] и [`Keys::link`].

use crate::text::{Cursor, FixedText, FormatError, Sink, decode_sjis, encode_sjis};

const MAGIC: &[u8] = b"Polygon Movie maker 0002";

/// Кусок файла, который умеет себя прочитать и записать.
trait Field: Sized {
    /// Меньше стольких байт кусок занять не может: по этому числу отсекаются выдуманные счётчики.
    const SIZE: usize;
    fn read(c: &mut Cursor<'_>) -> Result<Self, FormatError>;
    fn write(&self, s: &mut Sink);
}

macro_rules! numbers {
    ($($kind:ty),*) => {$(
        impl Field for $kind {
            const SIZE: usize = size_of::<$kind>();
            fn read(c: &mut Cursor<'_>) -> Result<Self, FormatError> {
                Ok(<$kind>::from_le_bytes(c.array()?))
            }
            fn write(&self, s: &mut Sink) {
                s.bytes(&self.to_le_bytes());
            }
        }
    )*};
}
numbers!(u8, i32, f32);

impl<T: Field + Copy + Default, const N: usize> Field for [T; N] {
    const SIZE: usize = T::SIZE * N;
    fn read(c: &mut Cursor<'_>) -> Result<Self, FormatError> {
        let mut all = [T::default(); N];
        for item in &mut all {
            *item = T::read(c)?;
        }
        Ok(all)
    }
    fn write(&self, s: &mut Sink) {
        self.iter().for_each(|item| item.write(s));
    }
}

impl<const N: usize> Field for FixedText<N> {
    const SIZE: usize = N;
    fn read(c: &mut Cursor<'_>) -> Result<Self, FormatError> {
        c.fixed()
    }
    fn write(&self, s: &mut Sink) {
        s.bytes(&self.0);
    }
}

/// Имя с длиной в первом байте, Shift-JIS.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShortText(pub Vec<u8>);

impl ShortText {
    pub fn new(text: &str) -> Self {
        Self(encode_sjis(text, 255))
    }
    /// Имя кости или морфа так, как его пишет MMD: не длиннее 19 байт, даже если знак рвётся пополам,
    /// и пустое, если в нём есть хоть один знак не из Shift-JIS. Другие имена MMD считает чужой моделью.
    pub fn part(text: &str) -> Self {
        let mut bytes = crate::text::encode_sjis_text(text).unwrap_or_default();
        bytes.truncate(19);
        Self(bytes)
    }
    pub fn text(&self) -> String {
        decode_sjis(&self.0)
    }
}

impl Field for ShortText {
    const SIZE: usize = 1;
    fn read(c: &mut Cursor<'_>) -> Result<Self, FormatError> {
        let n = c.u8()?;
        Ok(Self(c.take(n.into())?.to_vec()))
    }
    fn write(&self, s: &mut Sink) {
        s.u8(self.0.len().min(255) as u8);
        s.bytes(&self.0[..self.0.len().min(255)]);
    }
}

fn read_many<T: Field>(c: &mut Cursor<'_>, n: usize) -> Result<Vec<T>, FormatError> {
    let n = c.count(n, T::SIZE.max(1))?;
    (0..n).map(|_| T::read(c)).collect()
}

/// Счётчик в четыре байта и столько же элементов.
fn read_list<T: Field>(c: &mut Cursor<'_>) -> Result<Vec<T>, FormatError> {
    let n = c.u32()? as usize;
    read_many(c, n)
}

fn write_many<T: Field>(s: &mut Sink, items: &[T]) {
    items.iter().for_each(|item| item.write(s));
}

fn write_list<T: Field>(s: &mut Sink, items: &[T]) {
    s.u32(items.len() as u32);
    write_many(s, items);
}

/// Запись из полей, которые идут в файле в том же порядке.
macro_rules! record {
    ($(#[$doc:meta])* $name:ident { $($(#[$field_doc:meta])* $field:ident: $kind:ty,)* }) => {
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq)]
        pub struct $name { $($(#[$field_doc])* pub $field: $kind,)* }
        impl Field for $name {
            const SIZE: usize = 0 $(+ <$kind as Field>::SIZE)*;
            fn read(c: &mut Cursor<'_>) -> Result<Self, FormatError> {
                Ok(Self { $($field: <$kind as Field>::read(c)?,)* })
            }
            fn write(&self, s: &mut Sink) {
                $(self.$field.write(s);)*
            }
        }
    };
}

mod old;
pub use old::Skeleton;

/// Место ключа в цепочке: номер кадра и номера соседей (0 — соседа нет).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Links {
    pub frame: i32,
    pub previous: i32,
    pub next: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Keyed<T> {
    pub links: Links,
    pub value: T,
}

/// Ключи одного вида. Номера общие: сначала начальные ключи дорожек, за ними остальные.
#[derive(Clone, Debug, PartialEq)]
pub struct Keys<T> {
    /// По одному на дорожку, кадр 0.
    pub initial: Vec<Keyed<T>>,
    /// Остальные ключи вместе со своим номером.
    pub more: Vec<(i32, Keyed<T>)>,
}

impl<T: Clone> Keys<T> {
    /// Ключи по дорожкам, в порядке кадров. Оборванная или закольцованная цепочка кончается там, где сломана.
    pub fn chains(&self) -> Vec<Vec<(u32, T)>> {
        let by_number: std::collections::HashMap<i32, &Keyed<T>> = self.more.iter().map(|(n, key)| (*n, key)).collect();
        self.initial
            .iter()
            .map(|first| {
                let mut chain = vec![(first.links.frame.max(0) as u32, first.value.clone())];
                let mut next = first.links.next;
                while let Some(key) =
                    by_number.get(&next).filter(|k| next != 0 && k.links.frame as i64 > i64::from(chain[chain.len() - 1].0))
                {
                    chain.push((key.links.frame as u32, key.value.clone()));
                    next = key.links.next;
                }
                chain
            })
            .collect()
    }

    /// Собрать ключи из дорожек. Первый ключ каждой дорожки становится начальным.
    pub fn link(tracks: Vec<Vec<(u32, T)>>) -> Self {
        let mut number = tracks.len() as i32;
        let (mut initial, mut more) = (Vec::with_capacity(tracks.len()), Vec::new());
        for (track, keys) in tracks.into_iter().enumerate() {
            let (count, mut own) = (keys.len(), track as i32);
            let mut previous = 0;
            for (at, (frame, value)) in keys.into_iter().enumerate() {
                let following = if at + 1 < count { number } else { 0 };
                let key = Keyed { links: Links { frame: frame as i32, previous, next: following }, value };
                if at == 0 {
                    initial.push(key);
                } else {
                    more.push((own, key));
                }
                if following != 0 {
                    previous = own;
                    own = following;
                    number += 1;
                }
            }
        }
        Self { initial, more }
    }
}

/// Прочитать ключи: `value` знает, сколько в ключе полей переменной длины.
fn read_keys<T>(
    c: &mut Cursor<'_>,
    tracks: usize,
    size: usize,
    mut value: impl FnMut(&mut Cursor<'_>) -> Result<T, FormatError>,
) -> Result<Keys<T>, FormatError> {
    let mut key = |c: &mut Cursor<'_>| -> Result<Keyed<T>, FormatError> {
        let [frame, previous, next] = <[i32; 3]>::read(c)?;
        Ok(Keyed { links: Links { frame, previous, next }, value: value(c)? })
    };
    let tracks = c.count(tracks, size + 12)?;
    let initial = (0..tracks).map(|_| key(c)).collect::<Result<_, _>>()?;
    let n = c.u32()? as usize;
    let n = c.count(n, size + 16)?;
    let more = (0..n).map(|_| Ok((i32::read(c)?, key(c)?))).collect::<Result<_, FormatError>>()?;
    Ok(Keys { initial, more })
}

fn write_keys<T>(s: &mut Sink, keys: &Keys<T>, value: impl Fn(&mut Sink, &T)) {
    let key = |s: &mut Sink, key: &Keyed<T>| {
        [key.links.frame, key.links.previous, key.links.next].write(s);
        value(s, &key.value);
    };
    keys.initial.iter().for_each(|k| key(s, k));
    s.u32(keys.more.len() as u32);
    for (number, k) in &keys.more {
        number.write(s);
        key(s, k);
    }
}

fn simple_keys<T: Field>(c: &mut Cursor<'_>, tracks: usize) -> Result<Keys<T>, FormatError> {
    read_keys(c, tracks, T::SIZE, T::read)
}

fn write_simple<T: Field>(s: &mut Sink, keys: &Keys<T>) {
    write_keys(s, keys, |s, v| v.write(s));
}

record! {
    /// Ключ кости.
    BoneKey {
        /// Кривые X, Y, Z и поворота: по четыре числа 0..=127 (x1, y1, x2, y2).
        curves: [[u8; 4]; 4],
        position: [f32; 3],
        /// Кватернион x, y, z, w.
        rotation: [f32; 4],
        selected: u8,
        physics_off: u8,
    }
}
record! {
    MorphKey { weight: f32, selected: u8, }
}

/// К чему привязана кость модели: номер модели и кости; −1 — ни к чему.
pub type Parent = [i32; 2];

/// Ключ строки «показ, IK, OP».
#[derive(Clone, Debug, PartialEq)]
pub struct ShowKey {
    pub visible: u8,
    /// Включён ли каждый IK модели.
    pub ik: Vec<u8>,
    pub parents: Vec<Parent>,
    pub selected: u8,
}

record! {
    /// Нынешнее положение кости, ещё не обязательно записанное ключом.
    BoneNow {
        position: [f32; 3],
        rotation: [f32; 4],
        /// Положение изменено, а ключ не записан.
        changed: u8,
        physics_off: u8,
        /// Строка кости выбрана на шкале.
        row_selected: u8,
    }
}
record! {
    /// Нынешняя привязка кости к чужой модели.
    ParentNow { from: i32, to: i32, model: i32, bone: i32, }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub index: u8,
    pub name: ShortText,
    pub name_en: ShortText,
    pub path: FixedText<256>,
    /// Сколько строк шкалы не принадлежат рамкам (корень, показ, морфы).
    pub top_rows: u8,
    pub bones: Vec<ShortText>,
    pub morphs: Vec<ShortText>,
    /// Номера костей с IK.
    pub ik: Vec<i32>,
    /// Кости, которые можно привязать к чужой модели. Первая — «ничего», −1.
    pub parentable: Vec<i32>,
    pub draw_order: u8,
    pub visible: u8,
    pub selected_bone: i32,
    /// Выбранный морф каждой панели: брови, глаза, рот, прочее.
    pub selected_morphs: [i32; 4],
    /// Раскрыта ли каждая рамка на шкале.
    pub open_rows: Vec<u8>,
    pub scroll: i32,
    pub last_frame: i32,
    pub bone_keys: Keys<BoneKey>,
    pub morph_keys: Keys<MorphKey>,
    pub show_keys: Keys<ShowKey>,
    pub bones_now: Vec<BoneNow>,
    pub morphs_now: Vec<f32>,
    pub ik_now: Vec<u8>,
    pub parents_now: Vec<ParentNow>,
    /// Сложение цвета при рисовании.
    pub additive: u8,
    pub edge_width: f32,
    pub self_shadow: u8,
    pub calculate_order: u8,
}

impl Model {
    fn read(c: &mut Cursor<'_>) -> Result<Self, FormatError> {
        c.what = "модель";
        let (index, name, name_en) = (u8::read(c)?, ShortText::read(c)?, ShortText::read(c)?);
        let (path, top_rows) = (c.fixed()?, c.u8()?);
        let (bones, morphs) = (read_list::<ShortText>(c)?, read_list::<ShortText>(c)?);
        let (ik, parentable) = (read_list::<i32>(c)?, read_list::<i32>(c)?);
        let (draw_order, visible, selected_bone) = (c.u8()?, c.u8()?, i32::read(c)?);
        let selected_morphs = Field::read(c)?;
        let rows = c.u8()?;
        let open_rows = read_many(c, rows.into())?;
        let (scroll, last_frame) = (i32::read(c)?, i32::read(c)?);
        c.what = "ключи костей";
        let bone_keys = simple_keys(c, bones.len())?;
        c.what = "ключи морфов";
        let morph_keys = simple_keys(c, morphs.len())?;
        c.what = "ключи показа и IK";
        let show_keys = read_keys(c, 1, 2 + ik.len() + parentable.len() * 8, |c| {
            Ok(ShowKey { visible: c.u8()?, ik: read_many(c, ik.len())?, parents: read_many(c, parentable.len())?, selected: c.u8()? })
        })?;
        c.what = "положение модели";
        Ok(Self {
            bones_now: read_many(c, bones.len())?,
            morphs_now: read_many(c, morphs.len())?,
            ik_now: read_many(c, ik.len())?,
            parents_now: read_many(c, parentable.len())?,
            additive: c.u8()?,
            edge_width: c.f32()?,
            self_shadow: c.u8()?,
            calculate_order: c.u8()?,
            index,
            name,
            name_en,
            path,
            top_rows,
            bones,
            morphs,
            ik,
            parentable,
            draw_order,
            visible,
            selected_bone,
            selected_morphs,
            open_rows,
            scroll,
            last_frame,
            bone_keys,
            morph_keys,
            show_keys,
        })
    }

    fn write(&self, s: &mut Sink) {
        s.u8(self.index);
        self.name.write(s);
        self.name_en.write(s);
        self.path.write(s);
        s.u8(self.top_rows);
        write_list(s, &self.bones);
        write_list(s, &self.morphs);
        write_list(s, &self.ik);
        write_list(s, &self.parentable);
        s.u8(self.draw_order);
        s.u8(self.visible);
        self.selected_bone.write(s);
        self.selected_morphs.write(s);
        s.u8(self.open_rows.len() as u8);
        write_many(s, &self.open_rows);
        self.scroll.write(s);
        self.last_frame.write(s);
        write_simple(s, &self.bone_keys);
        write_simple(s, &self.morph_keys);
        write_keys(s, &self.show_keys, |s, key| {
            s.u8(key.visible);
            write_many(s, &key.ik);
            write_many(s, &key.parents);
            s.u8(key.selected);
        });
        write_many(s, &self.bones_now);
        write_many(s, &self.morphs_now);
        write_many(s, &self.ik_now);
        write_many(s, &self.parents_now);
        s.u8(self.additive);
        s.f32(self.edge_width);
        s.u8(self.self_shadow);
        s.u8(self.calculate_order);
    }
}

record! {
    CameraKey {
        distance: f32,
        position: [f32; 3],
        rotation: [f32; 3],
        /// За какой костью следит камера: модель и кость.
        follow: Parent,
        /// Кривые X, Y, Z, поворота, расстояния и угла обзора: x1, y1, x2, y2.
        curves: [[u8; 4]; 6],
        /// 1 — вид без перспективы.
        flat: u8,
        fov: i32,
        selected: u8,
    }
}
record! {
    CameraNow { eye: [f32; 3], target: [f32; 3], rotation: [f32; 3], flat: u8, }
}
record! {
    LightKey { color: [f32; 3], direction: [f32; 3], selected: u8, }
}
record! {
    LightNow { color: [f32; 3], direction: [f32; 3], }
}
record! {
    /// Положение аксессуара.
    Placement {
        /// Младший бит — показан; остальные — прозрачность: (100 − непрозрачность в процентах) × 2.
        look: u8,
        parent: Parent,
        position: [f32; 3],
        rotation: [f32; 3],
        scale: f32,
        shadow: u8,
    }
}
record! {
    /// То же вне ключей: поля идут в другом порядке.
    PlacementNow { look: u8, parent: Parent, rotation: [f32; 3], scale: f32, position: [f32; 3], shadow: u8, }
}

impl From<PlacementNow> for Placement {
    fn from(PlacementNow { look, parent, rotation, scale, position, shadow }: PlacementNow) -> Self {
        Self { look, parent, position, rotation, scale, shadow }
    }
}
impl From<Placement> for PlacementNow {
    fn from(Placement { look, parent, position, rotation, scale, shadow }: Placement) -> Self {
        Self { look, parent, rotation, scale, position, shadow }
    }
}

record! {
    AccessoryKey { place: Placement, selected: u8, }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Accessory {
    pub index: u8,
    pub name: FixedText<100>,
    pub path: FixedText<256>,
    pub draw_order: u8,
    pub keys: Keys<AccessoryKey>,
    pub now: Placement,
    pub additive: u8,
}

record! {
    GravityKey { noisy: u8, noise: i32, acceleration: f32, direction: [f32; 3], selected: u8, }
}
record! {
    GravityNow { acceleration: f32, noise: i32, direction: [f32; 3], noisy: u8, }
}
record! {
    ShadowKey { mode: u8, distance: f32, selected: u8, }
}
record! {
    /// Размер картинки и устройство окна.
    Layout {
        width: i32,
        height: i32,
        /// Ширина шкалы кадров.
        timeline_width: i32,
        fov: f32,
        /// Правится камера, а не модель.
        camera_mode: u8,
        /// Раскрыты ли панели: камера, свет, аксессуары, кости, морфы, тень.
        panels: [u8; 6],
        selected_model: u8,
    }
}
record! {
    /// Картинка или видео позади сцены.
    Backdrop { x: i32, y: i32, scale: f32, path: FixedText<256>, }
}
record! {
    /// Проигрывание, звук и показ.
    Playback {
        frame: i32,
        scroll: i32,
        scroll_length: i32,
        /// Что делает мышь: выбор, рамка, сдвиг, поворот.
        bone_tool: i32,
        /// За чем следит вид: ни за чем, модель, кость.
        tracking: u8,
        repeat: u8,
        /// После остановки остаться на достигнутом кадре.
        stop_here: u8,
        start_here: u8,
        from: i32,
        to: i32,
        sound_on: u8,
        sound: FixedText<256>,
        video: Backdrop,
        video_on: i32,
        picture: Backdrop,
        picture_on: u8,
        information: u8,
        axes: u8,
        ground_shadow: u8,
        fps: f32,
        capture_mode: i32,
        /// Аксессуары с этого номера рисуются после моделей.
        accessories_after: i32,
        ground_shadow_brightness: f32,
        ground_shadow_clear: u8,
        physics_mode: u8,
        gravity: GravityNow,
    }
}
record! {
    /// Конец файла: контур, слежение камеры и мелочи.
    Tail {
        edge_color: [i32; 3],
        black_background: u8,
        follow: Parent,
        matrix: [f32; 16],
        camera_follows: u8,
        unknown: u8,
        floor: u8,
        frame_field: i32,
    }
}

/// Проект целиком.
#[derive(Clone, Debug, PartialEq)]
pub struct Pmm {
    pub magic: [u8; 30],
    pub layout: Layout,
    pub models: Vec<Model>,
    pub camera_keys: Keys<CameraKey>,
    pub camera_now: CameraNow,
    pub light_keys: Keys<LightKey>,
    pub light_now: LightNow,
    pub selected_accessory: u8,
    pub accessory_scroll: i32,
    /// Имена аксессуаров списком: файл хранит их ещё раз.
    pub accessory_names: Vec<FixedText<100>>,
    pub accessories: Vec<Accessory>,
    pub playback: Playback,
    pub gravity_keys: Keys<GravityKey>,
    pub shadow_on: u8,
    pub shadow_distance: f32,
    pub shadow_keys: Keys<ShadowKey>,
    /// Старые версии MMD обрывают файл раньше.
    pub tail: Option<Tail>,
    /// Что выбрано в списке «выбор отрезка» у каждой модели, и всё, что лежит дальше.
    pub trailing: Vec<u8>,
}

/// Начинается ли файл как проект MMD.
pub fn is_pmm(data: &[u8]) -> bool {
    data.starts_with(b"Polygon Movie maker")
}

impl Pmm {
    pub fn magic() -> [u8; 30] {
        let mut magic = [0; 30];
        magic[..MAGIC.len()].copy_from_slice(MAGIC);
        magic
    }

    pub fn from_bytes(data: &[u8]) -> Result<Self, FormatError> {
        let c = &mut Cursor::new(data);
        let wrong = |message: &str| FormatError { offset: 0, message: message.to_owned() };
        if !is_pmm(data) {
            return Err(wrong("это не проект MMD: нет подписи «Polygon Movie maker»"));
        }
        let magic: [u8; 30] = c.array()?;
        if !magic.starts_with(MAGIC) {
            return Err(wrong("проект записан старой версией MMD: без моделей его не прочитать"));
        }
        let layout = Layout::read(c)?;
        let count = c.u8()?;
        let models = (0..count).map(|_| Model::read(c)).collect::<Result<_, _>>()?;
        c.what = "камера";
        let (camera_keys, camera_now) = (simple_keys(c, 1)?, CameraNow::read(c)?);
        c.what = "свет";
        let (light_keys, light_now) = (simple_keys(c, 1)?, LightNow::read(c)?);
        c.what = "аксессуары";
        let (selected_accessory, accessory_scroll, count) = (c.u8()?, i32::read(c)?, c.u8()?);
        let accessory_names = read_many(c, count.into())?;
        let accessories = (0..count)
            .map(|_| {
                Ok(Accessory {
                    index: c.u8()?,
                    name: c.fixed()?,
                    path: c.fixed()?,
                    draw_order: c.u8()?,
                    keys: simple_keys(c, 1)?,
                    now: PlacementNow::read(c)?.into(),
                    additive: c.u8()?,
                })
            })
            .collect::<Result<_, FormatError>>()?;
        c.what = "настройки показа";
        let playback = Playback::read(c)?;
        c.what = "тяжесть и тень";
        let gravity_keys = simple_keys(c, 1)?;
        let (shadow_on, shadow_distance) = (c.u8()?, c.f32()?);
        let shadow_keys = simple_keys(c, 1)?;
        c.what = "конец файла";
        let tail = if c.remaining() >= Tail::SIZE { Some(Tail::read(c)?) } else { None };
        Ok(Self {
            magic,
            layout,
            models,
            camera_keys,
            camera_now,
            light_keys,
            light_now,
            selected_accessory,
            accessory_scroll,
            accessory_names,
            accessories,
            playback,
            gravity_keys,
            shadow_on,
            shadow_distance,
            shadow_keys,
            tail,
            trailing: c.rest().to_vec(),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut sink = Sink::default();
        let s = &mut sink;
        s.bytes(&self.magic);
        self.layout.write(s);
        s.u8(self.models.len() as u8);
        self.models.iter().for_each(|m| m.write(s));
        write_simple(s, &self.camera_keys);
        self.camera_now.write(s);
        write_simple(s, &self.light_keys);
        self.light_now.write(s);
        s.u8(self.selected_accessory);
        self.accessory_scroll.write(s);
        s.u8(self.accessories.len() as u8);
        write_many(s, &self.accessory_names);
        for a in &self.accessories {
            s.u8(a.index);
            a.name.write(s);
            a.path.write(s);
            s.u8(a.draw_order);
            write_simple(s, &a.keys);
            PlacementNow::from(a.now.clone()).write(s);
            s.u8(a.additive);
        }
        self.playback.write(s);
        write_simple(s, &self.gravity_keys);
        s.u8(self.shadow_on);
        s.f32(self.shadow_distance);
        write_simple(s, &self.shadow_keys);
        if let Some(tail) = &self.tail {
            tail.write(s);
        }
        s.bytes(&self.trailing);
        sink.0
    }
}
