//! Режим позы: ручная поза, файлы VPD, запись позы в модель.

use super::*;

impl App {
    /// Поза выбранной кости числами: сдвиг и углы.
    pub(super) fn pose_form(&mut self, ui: &mut egui::Ui) {
        let Some(index) = self.selected(List::Bones) else { return };
        let Some(name) = self.document().and_then(|d| d.pmx().bones.get(index)).map(|b| b.name.clone()) else { return };
        let (shift, turn) = self.pose_of(index).unwrap_or(([0.0; 3], [0.0, 0.0, 0.0, 1.0]));
        let angles = transform::matrix_euler(pmx_render::glam::Mat3::from_quat(unit(turn)));
        let mut next = None;
        ui.add_space(4.0);
        ui.strong(t!("Поза кости «{}»", name));
        ui.separator();
        props::grid(ui, "поза числами", |ui| {
            if let Some(v) = props::vector_row(ui, t!("Сдвиг"), shift, 0.01, 1.0) {
                next = Some((v, turn));
            }
            if let Some(v) = props::vector_row(ui, t!("Поворот, °"), angles, 0.5, 180.0 / std::f32::consts::PI) {
                next = Some((shift, Quat::from_mat3(&transform::euler_matrix(v)).to_array()));
            }
        });
        ui.weak(t!("Углы — в осях родителя, как в MMD. Модель при этом не меняется."));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(t!("Вернуть кость на место")).clicked() {
                self.reset_pose(false);
                next = None;
            }
            if ui.button(t!("Передать парной кости")).clicked() {
                self.mirror_pose(true);
                next = None;
            }
        });
        if let Some((shift, turn)) = next {
            self.set_pose(index, shift, turn);
        }
    }

    /// Отразить позу. С `copy` выбранные кости передают свою позу парным,
    /// иначе стороны меняются местами целиком.
    pub fn mirror_pose(&mut self, copy: bool) {
        use pmx_doc::ops::skeleton::mirrored_bone;
        let (Some(playback), Some(model)) = (self.playback.as_mut().filter(|p| p.manual), &self.model) else { return };
        let pmx = model.doc.pmx();
        let still = BoneSample { translation: Vec3::ZERO, rotation: Quat::IDENTITY };
        let flip = |s: BoneSample| BoneSample {
            translation: s.translation * Vec3::new(-1.0, 1.0, 1.0),
            rotation: Quat::from_xyzw(s.rotation.x, -s.rotation.y, -s.rotation.z, s.rotation.w),
        };
        let chosen: Vec<usize> = if copy { model.selection.bone.all() } else { (0..pmx.bones.len()).collect() };
        let track = |bone: usize| motion_name(&pmx.bones[bone].name);
        let mut next = Vec::new();
        for bone in chosen {
            let pair = mirrored_bone(pmx, bone);
            // Кость посередине при отражении всей позы отражается сама в себя.
            let Some(target) = pair.or((!copy).then_some(bone)) else { continue };
            if let Some(sample) = playback.motion.bone(&track(bone), 0.0).or((!copy && pair.is_some()).then_some(still)) {
                next.push((track(target), flip(sample)));
            }
        }
        for (track, sample) in next {
            playback.motion.set_bone(&track, sample);
        }
        playback.shown = None;
        playback.physics = None;
    }

    /// Костный морф из нынешней ручной позы.
    pub fn morph_from_pose(&mut self) {
        let (Some(playback), Some(model)) = (self.playback.as_ref().filter(|p| p.manual), &mut self.model) else { return };
        let offsets: Vec<pmx::BoneOffset> = model
            .doc
            .pmx()
            .bones
            .iter()
            .enumerate()
            .filter_map(|(index, bone)| {
                let s = playback.motion.bone(&motion_name(&bone.name), 0.0)?;
                let moved = s.translation.length() > 1e-6 || s.rotation.w.abs() < 1.0 - 1e-7;
                moved.then(|| pmx::BoneOffset { bone: index as i32, translation: s.translation.into(), rotation: s.rotation.into() })
            })
            .collect();
        if offsets.is_empty() {
            self.say(t!("Поза пуста: сначала сдвиньте или поверните кости"));
            return;
        }
        let count = offsets.len();
        let made = model.doc.edit("Морф из позы", Sections::MORPHS, |p| {
            let morph = pmx::Morph {
                name: t!("поза").to_owned(),
                name_en: String::new(),
                panel: pmx::MorphPanel::Other,
                offsets: MorphOffsets::Bone(offsets),
            };
            p.morphs.push(morph);
            pmx_doc::names::make_unique(p, List::Morphs, pmx_doc::names::Language::Japanese);
            p.morphs.len() - 1
        });
        self.select(List::Morphs, Some(made));
        self.say(t!("Создан морф, костей: {}", count));
    }

    /// Включён ли режим позы.
    pub fn is_posing(&self) -> bool {
        self.playback.as_ref().is_some_and(|p| p.manual)
    }

    /// Войти в режим позы: кости двигают и вращают, а модель остаётся как в файле.
    pub fn enter_pose(&mut self) {
        if self.model.is_some() && !self.is_posing() {
            self.begin_pose();
            self.playback = Some(Playback::new(t!("ручная поза").to_owned(), Motion::default(), true));
        }
    }

    /// Сдвиг и поворот (кватернион x, y, z, w) кости в ручной позе. `None` — кость стоит как в модели.
    pub fn pose_of(&self, bone: usize) -> Option<([f32; 3], [f32; 4])> {
        let playback = self.playback.as_ref().filter(|p| p.manual)?;
        let name = &self.model.as_ref()?.doc.pmx().bones.get(bone)?.name;
        let sample = playback.motion.bone(&motion_name(name), 0.0)?;
        Some((sample.translation.into(), sample.rotation.into()))
    }

    /// Поставить кость в ручной позе.
    pub fn set_pose(&mut self, bone: usize, translation: [f32; 3], rotation: [f32; 4]) {
        let (Some(playback), Some(model)) = (self.playback.as_mut().filter(|p| p.manual), &self.model) else { return };
        let Some(bone) = model.doc.pmx().bones.get(bone) else { return };
        playback.motion.set_bone(&motion_name(&bone.name), BoneSample { translation: translation.into(), rotation: unit(rotation) });
        playback.shown = None;
    }

    /// Вернуть в исходное положение выбранные кости, а с `all` — всю позу вместе с морфами.
    pub fn reset_pose(&mut self, all: bool) {
        let (Some(playback), Some(model)) = (self.playback.as_mut().filter(|p| p.manual), &mut self.model) else { return };
        if all {
            playback.motion = Motion::default();
            model.morph_weights.fill(0.0);
        } else {
            for bone in model.selection.bone.all() {
                if let Some(bone) = model.doc.pmx().bones.get(bone) {
                    playback.motion.clear_bone(&motion_name(&bone.name));
                }
            }
        }
        // Тела возвращаются на места: иначе они рванулись бы за костями через всю сцену.
        playback.shown = None;
        playback.physics = None;
    }

    /// Прочитать позу из файла VPD. Включает режим позы.
    pub fn load_pose(&mut self, path: PathBuf) {
        if self.model.is_none() {
            self.error = Some(t!("Чтобы открыть позу, сначала откройте модель").to_owned());
            return;
        };
        let vpd = std::fs::read(&path).map_err(|e| t!("не удалось прочитать файл: {}", e)).and_then(|bytes| Vpd::from_bytes(&bytes));
        let vpd = match vpd {
            Ok(vpd) => vpd,
            Err(message) => {
                self.error = Some(format!("{}: {message}", file_name(&path)));
                return;
            }
        };
        self.error = None;
        self.begin_pose();
        let Some(model) = &mut self.model else { return };
        let pmx = model.doc.pmx();
        let mut motion = Motion::default();
        let mut missing = 0;
        for bone in &vpd.bones {
            let track = motion_name(&bone.name);
            missing += usize::from(!pmx.bones.iter().any(|b| motion_name(&b.name) == track));
            let shift = Vec3::from(bone.translation);
            let translation = if shift.is_finite() { shift } else { Vec3::ZERO };
            motion.set_bone(&track, BoneSample { translation, rotation: unit(bone.rotation) });
        }
        // Веса морфов из файла встают на ползунки вкладки «Морфы».
        model.morph_weights.fill(0.0);
        for (name, weight) in &vpd.morphs {
            let track = motion_name(name);
            match pmx.morphs.iter().position(|m| motion_name(&m.name) == track) {
                Some(index) if index < model.morph_weights.len() => model.morph_weights[index] = *weight,
                _ => missing += 1,
            }
        }
        let note = if missing == 0 {
            t!("все кости и морфы найдены в модели").to_owned()
        } else {
            t!("в модели нет {} костей и морфов из позы", missing)
        };
        self.notice = Some((t!("Поза {}: {}", file_name(&path), note), Instant::now()));
        self.playback = Some(Playback::new(file_name(&path), motion, true));
    }

    /// Записать ручную позу в файл VPD.
    pub fn save_pose(&mut self, path: PathBuf) -> bool {
        let Some(vpd) = self.current_vpd().filter(|_| self.is_posing()) else { return false };
        match std::fs::write(&path, vpd.to_bytes()) {
            Ok(()) => {
                self.notice = Some((t!("Поза сохранена: {}", file_name(&path)), Instant::now()));
                true
            }
            Err(e) => {
                self.error = Some(t!("не удалось сохранить позу: {}", e));
                false
            }
        }
    }

    /// Показанная сейчас поза: ручная или кадр движения.
    pub(super) fn current_vpd(&self) -> Option<Vpd> {
        let (playback, model) = (self.playback.as_ref()?, self.model.as_ref()?);
        let pmx = model.doc.pmx();
        let bones = pmx
            .bones
            .iter()
            .filter_map(|bone| {
                let sample = playback.motion.bone(&motion_name(&bone.name), playback.frame)?;
                // Кости, оставшиеся на месте, в файл не пишутся — как это делает MMD.
                let still = sample.translation.length_squared() < 1e-12 && sample.rotation.w.abs() > 1.0 - 1e-7;
                (!still).then(|| VpdBone {
                    name: bone.name.clone(),
                    translation: sample.translation.into(),
                    rotation: sample.rotation.into(),
                })
            })
            .collect();
        let morphs = pmx.morphs.iter().zip(&model.morph_weights).filter(|(_, w)| **w != 0.0).map(|(m, w)| (m.name.clone(), *w)).collect();
        Some(Vpd { model: format!("{}.osm", pmx.info.name), bones, morphs })
    }

    /// Сделать показанную позу исходным состоянием модели: вершины, кости,
    /// тела и соединения остаются там, где они сейчас показаны.
    pub fn bake_pose(&mut self) {
        self.keep_pose();
        let (Some(playback), Some(model)) = (self.playback.as_mut().filter(|p| p.manual), &mut self.model) else { return };
        let Some(pose) = &playback.pose else { return };
        let pmx = model.doc.pmx();
        if playback.posed.len() != pmx.vertices.len() || pose.global.len() != pmx.bones.len() {
            return;
        }
        let posed = &playback.posed;
        let sections = Sections::VERTICES | Sections::BONES | Sections::BODIES | Sections::JOINTS | Sections::MORPHS;
        model.doc.edit(pose_history::BAKE, sections, |p| {
            // Сначала то, что считается по прежним местам вершин и костей, затем сами вершины.
            transform::rebase(p, &pose.global, &pose.skin);
            let mut moved = Vec::new();
            for (index, (vertex, shown)) in p.vertices.iter_mut().zip(posed).enumerate() {
                // Вершины, которые поза не сдвинула, остаются прежними до последнего бита.
                let apart = |a: [f32; 3], b: [f32; 3]| (Vec3::from(a) - Vec3::from(b)).length_squared() > 1e-8;
                if apart(vertex.position, shown.position) || apart(vertex.normal, shown.normal) {
                    (vertex.position, vertex.normal) = (shown.position, shown.normal);
                    moved.push(index);
                }
            }
            // Точки SDEF считаются по костям: у переехавших вершин — заново.
            moved.retain(|v| matches!(p.vertices[*v].skinning, pmx::Skinning::Sdef { .. }));
            ops::shape::to_sdef(p, &moved);
        });
        // Поза стала самой моделью: поверх неё начинается новая, пустая.
        playback.motion = Motion::default();
        model.morph_weights.fill(0.0);
        playback.shown = None;
        playback.physics = None;
        playback.pose = None;
        self.pose_baked();
        self.notice = Some((t!("Поза записана в модель: теперь это её исходное положение").to_owned(), Instant::now()));
    }

    /// Где стоит манипулятор позы: на главной из выбранных костей, там, где она показана.
    pub(super) fn pose_origin(&self) -> Option<Vec3> {
        let playback = self.playback.as_ref().filter(|p| p.manual && self.tab == Tab::Bones)?;
        let bone = self.model.as_ref()?.selection.bone.primary()?;
        playback.bones.get(bone).map(|p| Vec3::from(*p))
    }

    /// Манипулятор позы протащили: выбранные кости сдвигаются или поворачиваются
    /// от того положения, в котором их взяли. Меняется поза, а не модель.
    pub(super) fn apply_pose_drag(&mut self, serial: u64, transform: Transform) {
        let (Some(playback), Some(model)) = (self.playback.as_mut().filter(|p| p.manual), &self.model) else { return };
        let pmx = model.doc.pmx();
        if self.pose_grab.as_ref().is_none_or(|grab| grab.serial != serial) {
            let globals = playback.pose.as_ref().map(|pose| pose.global.as_slice()).unwrap_or_default();
            let taken = model
                .selection
                .bone
                .primary_first()
                .into_iter()
                .filter_map(|index| {
                    let bone = pmx.bones.get(index)?;
                    let track = motion_name(&bone.name);
                    let sample =
                        playback.motion.bone(&track, 0.0).unwrap_or(BoneSample { translation: Vec3::ZERO, rotation: Quat::IDENTITY });
                    // Сдвиг и поворот кости заданы в осях её родителя.
                    let parent = usize::try_from(bone.parent).ok().and_then(|p| globals.get(p)).map_or(Quat::IDENTITY, Quat::from_mat4);
                    Some((track, bone.flags, sample, parent))
                })
                .collect();
            self.pose_grab = Some(PoseGrab { serial, taken });
        }
        let Some(grab) = &self.pose_grab else { return };
        let mut moved = false;
        for (track, flags, base, parent) in &grab.taken {
            let sample = match transform {
                Transform::Move(delta) if flags.contains(pmx::BoneFlags::MOVABLE) => {
                    BoneSample { translation: base.translation + parent.inverse() * delta, rotation: base.rotation }
                }
                Transform::Rotate { rotation, .. } if flags.contains(pmx::BoneFlags::ROTATABLE) => BoneSample {
                    translation: base.translation,
                    rotation: (parent.inverse() * rotation * *parent * base.rotation).normalize(),
                },
                _ => continue,
            };
            playback.motion.set_bone(track, sample);
            moved = true;
        }
        if moved {
            playback.shown = None;
        } else if matches!(transform, Transform::Move(_)) {
            self.notice = Some((t!("Эту кость можно только вращать: у неё не включено перемещение").to_owned(), Instant::now()));
        }
    }

    pub(super) fn open_pose_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new().add_filter(t!("Позы VPD"), &["vpd"]);
        if let Some(dir) = self.model.as_ref().map(|m| m.base_dir()) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.load_pose(path);
        }
    }

    pub(super) fn save_pose_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new().add_filter(t!("Позы VPD"), &["vpd"]).set_file_name(t!("поза.vpd"));
        if let Some(dir) = self.model.as_ref().map(|m| m.base_dir()) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.save_file() {
            self.save_pose(path);
        }
    }

    /// Полоса режима позы под 3D-видом.
    pub(super) fn pose_bar(&mut self, ui: &mut egui::Ui) {
        #[derive(Clone, Copy)]
        enum Action {
            ResetBones,
            ResetAll,
            Bake,
            Leave,
            Last,
        }
        let mut action = None;
        let mut toggled = false;
        ui.horizontal(|ui| {
            ui.strong(t!("Режим позы"));
            if self.has_last_pose() {
                let hint = t!("Поза, с которой вы в прошлый раз вышли из режима позы");
                let button = egui::Button::new(egui::RichText::new(t!("Вернуть последнюю позу")).strong());
                if ui.add(button.fill(ui.visuals().selection.bg_fill)).on_hover_text(hint).clicked() {
                    action = Some(Action::Last);
                }
            } else {
                ui.weak(t!("кости двигают и вращают на вкладке «Кости», сама модель не меняется"));
            }
            toggled = ui
                .checkbox(&mut self.physics_enabled, t!("Физика"))
                .on_hover_text(t!("Тела и соединения считаются всё время: волосы и одежда провисают и качаются вслед за костями."))
                .changed();
            toggled |= ui.checkbox(&mut self.floor_enabled, t!("Пол")).on_hover_text(crate::i18n::tr(FLOOR_HINT)).changed();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (title, hint, result) in [
                    (
                        t!("Выйти из позы"),
                        t!("Вернуть модель в исходное положение; к позе можно будет вернуться, пока модель открыта"),
                        Action::Leave,
                    ),
                    (t!("Записать в модель"), t!("Сделать показанную позу исходным положением модели"), Action::Bake),
                    (t!("Сбросить позу"), t!("Вернуть на место все кости и морфы"), Action::ResetAll),
                    (t!("Сбросить кость"), t!("Вернуть на место выбранные кости"), Action::ResetBones),
                ] {
                    if ui.button(title).on_hover_text(hint).clicked() {
                        action = Some(result);
                    }
                }
            });
        });
        if toggled && let Some(playback) = &mut self.playback {
            playback.shown = None;
            playback.physics = None;
        }
        match action {
            Some(Action::ResetBones) => self.reset_pose(false),
            Some(Action::ResetAll) => self.reset_pose(true),
            Some(Action::Bake) => self.bake_pose(),
            Some(Action::Leave) => self.clear_motion(),
            Some(Action::Last) => self.restore_last_pose(),
            None => {}
        }
    }
}
