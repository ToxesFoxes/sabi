//! «Передача»: поза, движение и камера — в запущенный MMD.

use super::tool::tool;
use super::*;
use crate::app::mmd::Parcel;

pub(in crate::app) struct Send {
    /// Поза: только сдвинутые кости или все.
    pose: Option<bool>,
    bones: bool,
    morphs: bool,
    both: bool,
    camera: bool,
    /// Сколько ждать после каждого файла, миллисекунды.
    wait: i32,
    /// Записывать поворот, который дал IK, — для отмеченных цепочек.
    without_ik: bool,
    chains: Vec<bool>,
    row: Option<usize>,
}

impl Default for Send {
    fn default() -> Self {
        Self {
            pose: Some(false),
            bones: false,
            morphs: false,
            both: false,
            camera: false,
            wait: 200,
            without_ik: false,
            chains: Vec::new(),
            row: None,
        }
    }
}

impl App {
    pub(in crate::app) fn send_window(&mut self, ctx: &egui::Context) {
        let mut open = self.send.shown;
        let Some(model) = self.model.as_ref().filter(|_| open) else { return };
        let heads = model.doc.pmx().bones.iter().enumerate().filter(|(_, b)| b.flags.contains(pmx::BoneFlags::IK));
        let (heads, names): (Vec<usize>, Vec<String>) = heads.enumerate().map(|(n, (bone, b))| (bone, format!("{n} : {}", b.name))).unzip();
        let s = &mut self.form.send;
        s.chains.resize(heads.len(), false);
        let mut go = false;
        // Поля рисуются в том порядке, в каком их обходит Tab.
        tool(ctx, t!("Передача"), vec2(293.0, 224.0), &mut open, |f| {
            f.c.ui.painter().hline(f.at(6.0, 6.0, 277.0, 1.0).x_range(), f.at(6.0, 6.5, 0.0, 0.0).top(), (1.0, Color32::from_gray(100)));
            f.label(10.0, 13.0, 80.0, t!("■ Передача"));
            f.group(12.0, 34.0, 136.0, 66.0, t!("Поза (VPD)"));
            if f.check(22.0, 53.0, 122.0, t!("Кости (деформ.)"), s.pose == Some(false)) {
                s.pose = (s.pose != Some(false)).then_some(false);
            }
            if f.check(22.0, 75.0, 122.0, t!("Все кости"), s.pose == Some(true)) {
                s.pose = (s.pose != Some(true)).then_some(true);
            }
            f.group(12.0, 106.0, 136.0, 111.0, t!("Анимация (VMD)"));
            f.when(!s.both, |f| {
                s.bones ^= f.check(22.0, 127.0, 120.0, t!("Кости"), s.bones);
                s.morphs ^= f.check(22.0, 149.0, 120.0, t!("Морф"), s.morphs);
            });
            s.both ^= f.check(22.0, 171.0, 120.0, t!("Кости + Морф"), s.both);
            s.camera ^= f.check(22.0, 196.0, 122.0, t!("Камера (±180°)"), s.camera);
            go = f.press(175.0, 13.0, 102.0, 30.0, "->>> MMD");
            f.group(155.0, 49.0, 122.0, 168.0, t!("Настройка"));
            f.label(167.0, 68.0, 64.0, t!("Пауза:"));
            if let Some(wait) = f.int(t!("Ожидание, мс"), 234.0, 65.0, 37.0, s.wait) {
                s.wait = wait;
            }
            s.without_ik ^= f.check(163.0, 91.0, 106.0, t!("Без IK"), s.without_ik);
            f.when(s.without_ik, |f| {
                let ticked = s.chains.clone();
                let rect = f.at(163.0, 108.0, 106.0, 102.0);
                if let Some((row, tick)) = f.checks(t!("Цепочки IK"), rect, &names, &|i| ticked[i], s.row, None) {
                    s.row = Some(row);
                    s.chains[row] ^= tick;
                }
            });
            go |= f.pasted();
        });
        self.send.shown = open;
        if !go {
            return;
        }
        let s = &self.form.send;
        let parcel = Parcel {
            model: false,
            pose: s.pose,
            bones: s.bones || s.both,
            morphs: s.morphs || s.both,
            camera: s.camera,
            chains: heads.iter().zip(&s.chains).filter(|(_, on)| s.without_ik && **on).map(|(bone, _)| *bone).collect(),
            wait: s.wait.clamp(0, 60_000) as u64,
        };
        if let Err(message) = self.send_to_mmd(&parcel) {
            self.error = Some(message);
        }
    }
}
