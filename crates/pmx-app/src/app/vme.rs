//! События VME, которые плагин отдал «Проигрывателю движений»: готовые позы, камера и освещение по кадрам.

use std::rc::Rc;

use pmx_anim::{BoneShift, CameraSample};
use pmx_render::glam::{Quat, Vec3};

/// Поза одного кадра: кости и морфы по порядку модели.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Posing {
    pub bones: Vec<BoneShift>,
    pub morphs: Vec<f32>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Shot {
    pub posing: Rc<Posing>,
    pub camera: Option<CameraSample>,
    pub light: Option<(Vec3, Vec3)>,
}

pub(super) struct Event {
    shots: Vec<Shot>,
    /// Сколько кадров просили проиграть.
    pub count: u32,
    /// Сколько кадров уже показано: пока событие идёт, каждый показ — следующий его кадр.
    step: usize,
    /// Событие прошло целиком, и теперь его играют как обычное движение.
    pub collected: bool,
}

impl Event {
    /// Прочитать кадры в том виде, в каком их пишет хозяин плагинов: числа кадров, костей и морфов,
    /// есть ли камера и освещение, затем сами кадры. `None` — кадров нет или файл испорчен.
    pub fn read(bytes: &[u8], count: u32) -> Option<Self> {
        let mut words = bytes.chunks_exact(4).map(|b| [b[0], b[1], b[2], b[3]]);
        let mut head = || words.next().map(|b| u32::from_le_bytes(b) as usize);
        let (frames, bones, morphs, camera, light) = (head()?, head()?, head()?, head()? != 0, head()? != 0);
        let size = bones.checked_mul(10)?.checked_add(morphs)?.checked_add(usize::from(camera) * 10 + usize::from(light) * 6)?;
        let numbers: Vec<f32> = words.map(f32::from_le_bytes).collect();
        if frames == 0 || count == 0 || numbers.len() != frames.checked_mul(size)? || numbers.iter().any(|v| !v.is_finite()) {
            return None;
        }
        let shots = (0..frames).map(|n| {
            let mut left = numbers[n * size..(n + 1) * size].iter().copied();
            let mut one = move || left.next().unwrap_or_default();
            let three = |one: &mut dyn FnMut() -> f32| Vec3::new(one(), one(), one());
            let turn =
                |v: [f32; 4]| Some(Quat::from_array(v)).filter(|q| q.length_squared() > 1e-12).map_or(Quat::IDENTITY, Quat::normalize);
            let bones = (0..bones)
                .map(|_| BoneShift { translation: three(&mut one), rotation: turn([one(), one(), one(), one()]), scale: three(&mut one) })
                .collect();
            let morphs = (0..morphs).map(|_| one()).collect();
            let camera = camera.then(|| CameraSample { eye: three(&mut one), target: three(&mut one), up: three(&mut one), fov: one() });
            let light = light.then(|| (three(&mut one), three(&mut one)));
            Shot { posing: Rc::new(Posing { bones, morphs }), camera, light }
        });
        Some(Self { shots: shots.collect(), count, step: 0, collected: false })
    }

    pub fn restart(&mut self) {
        (self.step, self.collected) = (0, false);
    }

    /// Что показать на этом кадре. За последним стоит он же.
    pub fn show(&mut self, frame: u32) -> Shot {
        let at = if self.collected { frame as usize } else { self.step };
        self.step += 1;
        self.shots[at.min(self.shots.len() - 1)].clone()
    }

    /// Ведёт ли событие камеру или освещение.
    pub fn directs(&self) -> bool {
        self.shots.iter().any(|shot| shot.camera.is_some() || shot.light.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(head: [u32; 5], numbers: &[f32]) -> Vec<u8> {
        head.iter().flat_map(|v| v.to_le_bytes()).chain(numbers.iter().flat_map(|v| v.to_le_bytes())).collect()
    }

    #[test]
    fn a_running_event_goes_frame_by_frame_and_a_past_one_by_number() {
        let bone = |x: f32| [x, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        let numbers: Vec<f32> = [1.0, 2.0, 3.0].iter().flat_map(|x| bone(*x).into_iter().chain([x * 0.1])).collect();
        let bytes = file([3, 1, 1, 0, 0], &numbers);
        let mut event = Event::read(&bytes, 3).unwrap();
        let x = |event: &mut Event, frame: u32| event.show(frame).posing.bones[0].translation.x;
        // Какой кадр просят, неважно: событие делает шаг.
        assert_eq!([0, 0, 7, 0].map(|frame| x(&mut event, frame)), [1.0, 2.0, 3.0, 3.0]);
        event.collected = true;
        assert_eq!([1, 0, 9].map(|frame| x(&mut event, frame)), [2.0, 1.0, 3.0]);
        assert!(!event.directs());
        // Обрезанный файл и событие без кадров не берут.
        assert!(Event::read(&bytes[..bytes.len() - 4], 3).is_none() && Event::read(&file([0; 5], &[]), 3).is_none());
        assert!(Event::read(&file([u32::MAX; 5], &[]), 3).is_none());
    }
}
