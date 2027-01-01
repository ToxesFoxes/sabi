//! Проект прежнего вида, «Polygon Movie maker 0001»: его писали версии MMD до 8.2.
//!
//! Имён костей и морфов в нём нет, только данные подряд, поэтому без самих моделей
//! не узнать даже, где кончается одна и начинается другая. Прочитанное отдаётся
//! в нынешнем виде [`Pmm`]; записывается проект всегда уже по-новому.

use super::*;
use crate::pmd::Pmd;

pub(super) const MAGIC: &[u8] = b"Polygon Movie maker 0001";

/// То, чего в старом проекте нет: из чего состоит модель.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skeleton {
    pub name: String,
    pub name_en: String,
    pub bones: Vec<String>,
    /// Вместе с «base», которым начинается список в PMD.
    pub morphs: Vec<String>,
    /// Кости с IK.
    pub ik: Vec<i32>,
}

impl Skeleton {
    pub fn of(pmd: &Pmd) -> Self {
        Self {
            name: pmd.name.text(),
            name_en: pmd.extensions.as_ref().and_then(|e| e.english.as_ref()).map(|e| e.name.text()).unwrap_or_default(),
            bones: pmd.bones.iter().map(|b| b.name.text()).collect(),
            morphs: pmd.morphs.iter().map(|m| m.name.text()).collect(),
            ik: pmd.iks.iter().map(|i| i.bone.into()).collect(),
        }
    }
}

record! {
    OldBoneKey { curves: [[u8; 4]; 4], position: [f32; 3], rotation: [f32; 4], selected: u8, }
}
record! {
    OldBoneNow { position: [f32; 3], rotation: [f32; 4], unknown: [u8; 4], changed: u8, row_selected: u8, }
}
record! {
    OldCameraKey { distance: f32, position: [f32; 3], rotation: [f32; 3], curves: [[u8; 4]; 6], flat: u8, fov: i32, selected: u8, }
}

impl<T> Keys<T> {
    fn map<U>(self, change: impl Fn(T) -> U) -> Keys<U> {
        let key = |k: Keyed<T>| Keyed { links: k.links, value: change(k.value) };
        Keys { initial: self.initial.into_iter().map(&key).collect(), more: self.more.into_iter().map(|(n, k)| (n, key(k))).collect() }
    }
}

fn model(c: &mut Cursor<'_>, skeleton: &mut dyn FnMut(&str, &str) -> Result<Skeleton, String>) -> Result<Model, FormatError> {
    c.what = "модель";
    let (index, name, path): (u8, FixedText<20>, FixedText<256>) = (c.u8()?, c.fixed()?, c.fixed()?);
    let own = skeleton(&name.text(), &path.text()).map_err(|message| c.error(message))?;
    let (draw_order, visible, selected_bone) = (c.u8()?, c.u8()?, i32::read(c)?);
    let selected_morphs = Field::read(c)?;
    let rows = c.u8()?;
    let open_rows = read_many(c, rows.into())?;
    let (scroll, last_frame) = (i32::read(c)?, i32::read(c)?);
    c.what = "ключи костей";
    let bone_keys = simple_keys::<OldBoneKey>(c, own.bones.len())?.map(|k| BoneKey {
        curves: k.curves,
        position: k.position,
        rotation: k.rotation,
        selected: k.selected,
        physics_off: 0,
    });
    c.what = "ключи морфов";
    let morph_keys = simple_keys(c, own.morphs.len())?;
    c.what = "ключи показа и IK";
    let show_keys = read_keys(c, 1, 2 + own.ik.len(), |c| {
        Ok(ShowKey { visible: c.u8()?, ik: read_many(c, own.ik.len())?, parents: Vec::new(), selected: c.u8()? })
    })?;
    c.what = "положение модели";
    let bones_now = read_many::<OldBoneNow>(c, own.bones.len())?.into_iter().map(|b| BoneNow {
        position: b.position,
        rotation: b.rotation,
        changed: b.changed,
        physics_off: 0,
        row_selected: b.row_selected,
    });
    let names = |names: &[String]| names.iter().map(|n| ShortText::new(n)).collect();
    Ok(Model {
        index,
        name: ShortText::new(&own.name),
        name_en: ShortText::new(&own.name_en),
        path,
        top_rows: rows.min(3),
        bones: names(&own.bones),
        morphs: names(&own.morphs),
        parentable: Vec::new(),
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
        bones_now: bones_now.collect(),
        morphs_now: read_many(c, own.morphs.len())?,
        ik_now: read_many(c, own.ik.len())?,
        ik: own.ik,
        parents_now: Vec::new(),
        additive: 0,
        edge_width: 1.0,
        self_shadow: 1,
        calculate_order: index,
    })
}

/// За чем камера следит, лежит в конце файла отдельным списком.
fn follow(c: &mut Cursor<'_>, keys: &mut Keys<CameraKey>) -> Result<(), FormatError> {
    keys.initial[0].value.follow = Field::read(c)?;
    let n = c.u32()? as usize;
    for _ in 0..c.count(n, 12)? {
        let (number, parent) = (i32::read(c)?, Field::read(c)?);
        if let Some((_, key)) = keys.more.iter_mut().find(|(n, _)| *n == number) {
            key.value.follow = parent;
        }
    }
    Ok(())
}

impl Pmm {
    pub fn is_old(data: &[u8]) -> bool {
        data.starts_with(MAGIC)
    }

    /// Прочитать проект прежнего вида. `skeleton` по имени модели и записанному пути говорит, что в ней есть.
    pub fn from_old(data: &[u8], skeleton: &mut dyn FnMut(&str, &str) -> Result<Skeleton, String>) -> Result<Self, FormatError> {
        let c = &mut Cursor::new(data);
        let _magic: [u8; 30] = c.array()?;
        let (width, height, timeline_width, fov) = (i32::read(c)?, i32::read(c)?, i32::read(c)?, c.f32()?);
        let (camera_mode, open, selected_model): (u8, [u8; 5], u8) = (c.u8()?, c.array()?, c.u8()?);
        let panels = std::array::from_fn(|i| open.get(i).copied().unwrap_or(1));
        let count = c.u8()?;
        let _names: Vec<FixedText<20>> = read_many(c, count.into())?;
        let mut models: Vec<Model> = (0..count).map(|_| model(c, skeleton)).collect::<Result<_, _>>()?;

        c.what = "камера";
        let mut camera_keys = simple_keys::<OldCameraKey>(c, 1)?.map(|k| CameraKey {
            distance: k.distance,
            position: k.position,
            rotation: k.rotation,
            follow: [-1, 0],
            curves: k.curves,
            flat: k.flat,
            fov: k.fov,
            selected: k.selected,
        });
        let camera_now = CameraNow::read(c)?;
        c.what = "свет";
        let (light_keys, light_now) = (simple_keys(c, 1)?, LightNow::read(c)?);
        c.what = "аксессуары";
        let (selected_accessory, accessory_scroll, count) = (c.u8()?, i32::read(c)?, c.u8()?);
        let accessory_names = read_many(c, count.into())?;
        let read = |c: &mut Cursor<'_>| -> Result<Accessory, FormatError> {
            let (index, name, path, draw_order) = (c.u8()?, c.fixed()?, c.fixed()?, c.u8()?);
            Ok(Accessory { index, name, path, draw_order, keys: simple_keys(c, 1)?, now: PlacementNow::read(c)?.into(), additive: 0 })
        };
        let mut accessories = (0..count).map(|_| read(c)).collect::<Result<Vec<_>, _>>()?;

        c.what = "настройки показа";
        let (frame, scroll, scroll_length, bone_tool) = (i32::read(c)?, i32::read(c)?, i32::read(c)?, i32::read(c)?);
        let [tracking, repeat, stop_here, start_here] = c.array()?;
        let (from, to, sound_on, sound) = (i32::read(c)?, i32::read(c)?, c.u8()?, c.fixed()?);
        let (video, video_on, picture, picture_on) = (Backdrop::read(c)?, i32::read(c)?, Backdrop::read(c)?, c.u8()?);
        let [information, axes, ground_shadow] = c.array()?;
        let (fps, capture_mode, accessories_after, brightness) = (c.f32()?, i32::read(c)?, i32::read(c)?, c.f32()?);
        for m in &mut models {
            m.additive = c.u8()?;
        }
        for a in &mut accessories {
            a.additive = c.u8()?;
        }
        let (_edge_for_all, _unknown): (f32, [u8; 2]) = (c.f32()?, c.array()?);
        for m in &mut models {
            m.edge_width = c.f32()?;
        }
        let (_unknown, physics_mode) = (c.u8()?, c.u8()?);
        let gravity = GravityNow::read(c)?;
        c.what = "тень";
        let (_unknown, shadow_on, shadow_distance) = (c.u8()?, c.u8()?, c.f32()?);
        for m in &mut models {
            m.self_shadow = c.u8()?;
        }
        let _unknown = c.u8()?;
        let shadow_keys = simple_keys(c, 1)?;

        c.what = "конец файла";
        let mut tail = Tail {
            edge_color: [0; 3],
            black_background: 0,
            follow: [-1, 0],
            matrix: std::array::from_fn(|i| if i % 5 == 0 { 1.0 } else { 0.0 }),
            camera_follows: 0,
            unknown: 0,
            floor: 1,
            frame_field: frame,
        };
        if c.remaining() >= 15 {
            let _unknown = c.u8()?;
            tail.edge_color = Field::read(c)?;
            // На месте «чёрного фона» здесь единица, но нынешний MMD показывает такой проект на белом.
            let _unknown: [u8; 2] = c.array()?;
        }
        if c.remaining() > 1 {
            let _unknown = c.u8()?;
            follow(c, &mut camera_keys)?;
            tail.follow = Field::read(c)?;
        }

        let gravity_keys = Keys::link(vec![vec![(
            0,
            GravityKey {
                noisy: gravity.noisy,
                noise: gravity.noise,
                acceleration: gravity.acceleration,
                direction: gravity.direction,
                selected: 0,
            },
        )]]);
        Ok(Self {
            magic: Self::magic(),
            layout: Layout { width, height, timeline_width, fov, camera_mode, panels, selected_model },
            models,
            camera_keys,
            camera_now,
            light_keys,
            light_now,
            selected_accessory,
            accessory_scroll,
            accessory_names,
            accessories,
            playback: Playback {
                frame,
                scroll,
                scroll_length,
                bone_tool,
                tracking,
                repeat,
                stop_here,
                start_here,
                from,
                to,
                sound_on,
                sound,
                video,
                video_on,
                picture,
                picture_on,
                information,
                axes,
                ground_shadow,
                fps,
                capture_mode,
                accessories_after,
                // Ноль здесь значит «не задана»: тень в таком проекте обычная.
                ground_shadow_brightness: if brightness > 0.0 { brightness } else { 1.0 },
                ground_shadow_clear: 1,
                physics_mode,
                gravity,
            },
            gravity_keys,
            shadow_on,
            shadow_distance,
            shadow_keys,
            tail: Some(tail),
            trailing: Vec::new(),
        })
    }
}
