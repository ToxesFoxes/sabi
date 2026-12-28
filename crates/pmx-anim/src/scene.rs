//! Камера и освещение из движения VMD — такими, какими их показывал проигрыватель PMX Editor.

use glam::{EulerRot, Quat, Vec3};
use mmd_format::vmd::Vmd;

use crate::motion::{around, bezier};

#[derive(Clone, Copy, Debug, PartialEq)]
struct CameraKey {
    frame: u32,
    at: Vec3,
    turn: Vec3,
    distance: f32,
    fov: f32,
    /// Кривые X, Y, Z, поворота, расстояния и угла на отрезке, который заканчивается этим ключом.
    curves: [[f32; 4]; 6],
}

/// Где стоит камера и куда смотрит.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraSample {
    pub eye: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    /// Угол обзора по вертикали, градусы.
    pub fov: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CameraTrack(Vec<CameraKey>);

/// Ключи по порядку кадров; если нулевого кадра нет, первым встаёт `first`. Без ключей дорожка пуста.
fn arranged<T>(mut keys: Vec<T>, first: T, frame: impl Fn(&T) -> u32) -> Vec<T> {
    if keys.is_empty() {
        return keys;
    }
    if keys.iter().all(|k| frame(k) != 0) {
        keys.push(first);
    }
    keys.sort_by_key(&frame);
    keys
}

impl CameraTrack {
    pub fn from_vmd(vmd: &Vmd) -> Self {
        let first = CameraKey {
            frame: 0,
            at: Vec3::new(0.0, 10.0, 0.0),
            turn: Vec3::ZERO,
            distance: -35.0,
            fov: 45.0,
            curves: [[20.0 / 127.0, 20.0 / 127.0, 107.0 / 127.0, 107.0 / 127.0]; 6],
        };
        let keys = vmd.cameras.iter().flatten().map(|key| {
            let table = key.interpolation.map(|v| f32::from(v) / 127.0);
            CameraKey {
                frame: key.frame,
                at: key.position.into(),
                turn: key.rotation.into(),
                distance: key.distance,
                fov: key.fov as f32,
                curves: std::array::from_fn(|c| [table[c * 4], table[c * 4 + 2], table[c * 4 + 1], table[c * 4 + 3]]),
            }
        });
        Self(arranged(keys.collect(), first, |k| k.frame))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn last_frame(&self) -> u32 {
        self.0.last().map_or(0, |k| k.frame)
    }

    pub fn at(&self, frame: f32) -> Option<CameraSample> {
        let (a, b) = around(&self.0, frame, |k| k.frame);
        let a = a.or(b)?;
        let b = b.unwrap_or(a);
        let t = if b.frame > a.frame { ((frame - a.frame as f32) / (b.frame - a.frame) as f32).clamp(0.0, 1.0) } else { 0.0 };
        let ease = |c: usize| if t > 0.0 { bezier(b.curves[c], t) } else { 0.0 };
        let mix = |a: f32, b: f32, c: usize| a + (b - a) * ease(c);
        let at = Vec3::new(mix(a.at.x, b.at.x, 0), mix(a.at.y, b.at.y, 1), mix(a.at.z, b.at.z, 2));
        let turn = a.turn.lerp(b.turn, ease(3));
        let distance = mix(a.distance, b.distance, 4);
        let rotation = Quat::from_euler(EulerRot::YXZ, -turn.y, -turn.x, -turn.z);
        let way = rotation * Vec3::Z;
        let eye = at + way * distance;
        // Камера, прошедшая сквозь свою цель, продолжает смотреть вперёд.
        let target = if distance < 0.0 { at } else { eye + way };
        Some(CameraSample { eye, target, up: rotation * Vec3::Y, fov: mix(a.fov, b.fov, 5) })
    }
}

/// Цвет и направление света.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LightTrack(Vec<(u32, Vec3, Vec3)>);

impl LightTrack {
    pub fn from_vmd(vmd: &Vmd) -> Self {
        // У оригинала без нулевого ключа свет разгорается из темноты.
        let first = vmd.lights.iter().flatten().min_by_key(|k| k.frame).map_or(Vec3::NEG_Y, |k| k.direction.into());
        let keys = vmd.lights.iter().flatten().map(|k| (k.frame, k.color.into(), k.direction.into()));
        Self(arranged(keys.collect(), (0, Vec3::ZERO, first), |k| k.0))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn last_frame(&self) -> u32 {
        self.0.last().map_or(0, |k| k.0)
    }

    pub fn at(&self, frame: f32) -> Option<(Vec3, Vec3)> {
        let (a, b) = around(&self.0, frame, |k| k.0);
        let a = a.or(b)?;
        let Some(b) = b.filter(|b| b.0 > a.0) else { return Some((a.1, a.2)) };
        let t = ((frame - a.0 as f32) / (b.0 - a.0) as f32).clamp(0.0, 1.0);
        Some((a.1.lerp(b.1, t), a.2.lerp(b.2, t)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmd_format::vmd::{CameraKey as Key, LightKey};

    fn key(frame: u32, position: [f32; 3], rotation: [f32; 3], distance: f32, fov: u32) -> Key {
        let mut interpolation = [0; 24];
        interpolation.as_chunks_mut::<4>().0.iter_mut().for_each(|c| *c = [20, 107, 20, 107]);
        Key { frame, distance, position, rotation, interpolation, fov, orthographic: 0 }
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        a.distance(b) < 1e-3
    }

    #[test]
    fn the_camera_moves_between_its_keys() {
        let half = std::f32::consts::FRAC_PI_2;
        let vmd = Vmd {
            cameras: Some(vec![key(20, [0.0, 0.0, 0.0], [0.0, half, 0.0], 5.0, 30), key(10, [2.0, 10.0, 0.0], [0.0; 3], -45.0, 40)]),
            ..Vmd::default()
        };
        let track = CameraTrack::from_vmd(&vmd);
        assert_eq!(track.last_frame(), 20);
        // Нулевого кадра в файле нет: камера идёт от обычного места.
        let first = track.at(0.0).unwrap();
        assert!(near(first.eye, Vec3::new(0.0, 10.0, -35.0)) && near(first.target, Vec3::new(0.0, 10.0, 0.0)));
        assert_eq!(first.fov, 45.0);
        let middle = track.at(5.0).unwrap();
        assert!(near(middle.eye, Vec3::new(1.0, 10.0, -40.0)), "{middle:?}");
        assert!((middle.fov - 42.5).abs() < 1e-3);
        // Камера впереди своей цели смотрит дальше, а поворот вокруг Y уводит взгляд влево.
        let last = track.at(99.0).unwrap();
        assert!(near(last.eye, Vec3::new(-5.0, 0.0, 0.0)) && near(last.target, Vec3::new(-6.0, 0.0, 0.0)), "{last:?}");
        assert!(CameraTrack::from_vmd(&Vmd::default()).at(0.0).is_none());
    }

    #[test]
    fn the_light_changes_evenly() {
        let light = |frame, c, y| LightKey { frame, color: [c; 3], direction: [0.0, y, 0.0] };
        let track = LightTrack::from_vmd(&Vmd { lights: Some(vec![light(0, 0.0, -1.0), light(10, 1.0, 1.0)]), ..Vmd::default() });
        let (color, way) = track.at(2.5).unwrap();
        assert!(near(color, Vec3::splat(0.25)) && near(way, Vec3::new(0.0, -0.5, 0.0)));
        assert_eq!(track.at(50.0).unwrap().0, Vec3::ONE);
    }
}
