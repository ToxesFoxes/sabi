//! Воспроизведение движений VMD вместе с физикой.

use super::*;

impl App {
    /// Загрузить движение VMD для проигрывания на открытой модели.
    pub fn load_motion(&mut self, path: PathBuf) {
        self.touch(&path);
        let Some(model) = &self.model else {
            self.error = Some(t!("Чтобы проиграть движение, сначала откройте модель").to_owned());
            return;
        };
        let vmd = std::fs::read(&path)
            .map_err(|e| t!("не удалось прочитать файл: {}", e))
            .and_then(|bytes| Vmd::from_bytes(&bytes).map_err(|e| e.to_string()));
        match vmd {
            Ok(vmd) if vmd.is_camera_motion() => {
                self.error = Some(t!("{}: это движение камеры, к модели оно не относится", file_name(&path)))
            }
            Ok(vmd) => {
                self.error = None;
                let report = vmd::match_motion(&vmd, model.doc.pmx());
                let missing = report.missing_bones.len() + report.missing_morphs.len();
                let note = if missing == 0 {
                    t!("все кости и морфы найдены в модели").to_owned()
                } else {
                    t!("в модели нет {} костей и морфов из движения", missing)
                };
                self.notice = Some((t!("Движение {}: {}", file_name(&path), note), Instant::now()));
                self.end_pose();
                self.playback = Some(Playback::new(file_name(&path), Motion::from_vmd(&vmd), false));
            }
            Err(message) => self.error = Some(format!("{}: {message}", file_name(&path))),
        }
    }

    pub(super) fn add_motion_dialog(&mut self) {
        if let Some(path) = self.dialog_here().add_filter(t!("Движения VMD"), &["vmd"]).pick_file() {
            self.add_motion(path);
        }
    }

    /// Добавить второе движение к открытому; без открытого — просто открыть.
    pub fn add_motion(&mut self, path: PathBuf) {
        self.touch(&path);
        let Some(playback) = self.playback.as_mut().filter(|p| !p.manual) else {
            self.load_motion(path);
            return;
        };
        let read = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| Vmd::from_bytes(&b).map_err(|e| e.to_string()));
        match read {
            Ok(vmd) if vmd.is_camera_motion() => {
                self.error = Some(t!("{}: это движение камеры, к модели оно не относится", file_name(&path)))
            }
            Ok(vmd) => {
                playback.motion.add(Motion::from_vmd(&vmd));
                playback.file = format!("{} + {}", playback.file, file_name(&path));
                (playback.rig, playback.shown, playback.physics, playback.soft) = (None, None, None, None);
                self.say(t!("Добавлено движение {}", file_name(&path)));
            }
            Err(message) => self.error = Some(format!("{}: {message}", file_name(&path))),
        }
    }

    /// Сменить силу тяжести в мире физики.
    pub fn set_gravity(&mut self, gravity: [f32; 3]) {
        self.settings.gravity = gravity.map(|v| if v.is_finite() { v.clamp(-10_000.0, 10_000.0) } else { 0.0 });
        if let Some(playback) = &mut self.playback {
            (playback.shown, playback.physics, playback.soft) = (None, None, None);
        }
        self.store_settings();
    }

    /// Убрать движение и вернуть модель в исходную позу.
    pub fn clear_motion(&mut self) {
        self.end_pose();
        if self.playback.take().is_some() {
            self.restore_rest();
        }
    }

    /// Вернуть в видеопамять модель в исходной позе, без движения и морфов.
    pub(super) fn restore_rest(&mut self) {
        let options = self.prepare_options();
        let Some(model) = &mut self.model else { return };
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let base_dir = model.base_dir();
        self.renderer.sync_geometry(device, &mut model.gpu, model.doc.pmx());
        self.renderer.sync_materials(device, queue, &mut model.gpu, model.doc.pmx(), &base_dir, &options);
        self.renderer.sync_physics(device, &mut model.gpu, model.doc.pmx());
    }

    /// Включить или выключить пол в мире физики.
    pub fn set_floor(&mut self, enabled: bool) {
        if self.floor_enabled != enabled {
            self.floor_enabled = enabled;
            if let Some(playback) = &mut self.playback {
                playback.shown = None;
                playback.physics = None;
            }
        }
    }

    /// Где тело стоит в показанной позе. `None` — поза не показана или такого тела нет.
    pub fn shown_body(&self, body: usize) -> Option<[f32; 3]> {
        self.playback.as_ref()?.physics_view.as_ref()?.rigid_bodies.get(body).map(|b| b.position)
    }

    /// Включить или выключить расчёт физики при воспроизведении.
    pub fn set_physics(&mut self, enabled: bool) {
        if self.physics_enabled != enabled {
            self.physics_enabled = enabled;
            if let Some(playback) = &mut self.playback {
                playback.shown = None;
                playback.physics = None;
            }
        }
    }

    /// Где кость стоит в показанной позе. `None` — движение не загружено или такой кости нет.
    pub fn posed_bone(&self, bone: usize) -> Option<[f32; 3]> {
        self.playback.as_ref()?.bones.get(bone).copied()
    }

    /// Текущий кадр воспроизведения, если движение загружено.
    pub fn playback_frame(&self) -> Option<f32> {
        self.playback.as_ref().map(|p| p.frame)
    }

    /// Перейти к кадру движения.
    pub fn set_playback_frame(&mut self, frame: f32) {
        if let Some(playback) = &mut self.playback {
            playback.frame = frame.clamp(0.0, playback.motion.last_frame as f32);
        }
    }

    pub(super) fn open_motion_dialog(&mut self) {
        let mut dialog = sabi_ui::files::FileDialog::new().add_filter(t!("Движения VMD"), &["vmd"]);
        if let Some(dir) = self.model.as_ref().map(|m| m.base_dir()) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.load_motion(path);
        }
    }

    /// Продвинуть воспроизведение и показать модель в позе текущего кадра.
    pub(super) fn update_playback(&mut self, ctx: &egui::Context) {
        let (Some(playback), Some(model)) = (&mut self.playback, &mut self.model) else { return };
        let last = playback.motion.last_frame as f32;
        if playback.playing {
            // MMD проигрывает движения с частотой 30 кадров в секунду.
            let dt = ctx.input(|i| i.stable_dt).min(0.1);
            playback.frame += dt * 30.0;
            if playback.frame >= last {
                if playback.looping && last > 0.0 {
                    playback.frame %= last;
                } else {
                    playback.frame = last;
                    playback.playing = false;
                }
            }
            ctx.request_repaint();
        }

        // Поза пересчитывается, только если сменился кадр или сама модель.
        let pmx = model.doc.pmx();
        let revision = model.doc.revision();
        let key = (playback.frame.to_bits(), revision);
        // В ручной позе к костям добавляются ползунки морфов, а физика идёт всё время, а не вместе с кадрами.
        let manual = playback.manual;
        let extra: &[f32] = if manual { &model.morph_weights } else { &[] };
        let live = manual && self.physics_enabled;
        if playback.shown == Some(key) && !live && playback.weights == extra {
            return;
        }
        if playback.rig.as_ref().is_none_or(|(_, built_for)| *built_for != revision) {
            playback.rig = Some((Rig::new(pmx), revision));
        }
        if manual {
            playback.hand.fit(pmx);
        }
        let hand = if manual { playback.shifts(pmx.bones.len()) } else { Vec::new() };
        let Some((rig, _)) = &playback.rig else { return };
        let begin = || {
            if manual {
                rig.begin_with(pmx, &Inputs { shifts: &hand, morphs: extra, ..Inputs::default() })
            } else {
                rig.begin(pmx, Some(&playback.motion), playback.frame, extra)
            }
        };
        // На сколько секунд ушла физика; `None` — её надо начать с чистого листа.
        let mut passed = None;
        let pose = if self.physics_enabled {
            // Кости считаются в два прохода: между ними тела физики ставят свои кости.
            let mut staged = begin();
            let bones = staged.globals();
            if playback.physics.as_ref().is_none_or(|(_, built_for)| *built_for != revision) {
                let mut world = World::with_floor(pmx, &bones, self.floor_enabled);
                world.set_gravity(self.settings.gravity);
                playback.physics = Some((world, revision));
                playback.physics_frame = None;
            }
            if let Some((world, _)) = &mut playback.physics {
                // Физика идёт вперёд вместе с кадрами. После скачка по времени (перемотка,
                // новый круг) тела возвращаются на места: иначе они рванулись бы через всю сцену.
                const LARGEST_STEP: f32 = 4.0;
                match playback.physics_frame.map(|from| playback.frame - from) {
                    Some(_) if manual => {
                        let seconds = ctx.input(|i| i.stable_dt).min(0.1);
                        world.advance(&bones, seconds);
                        passed = Some(seconds);
                    }
                    Some(frames) if (0.0..=LARGEST_STEP).contains(&frames) => {
                        world.advance(&bones, frames / 30.0);
                        passed = Some(frames / 30.0);
                    }
                    _ => {
                        world.reset(&bones);
                        world.settle(&bones, 10);
                    }
                }
                playback.physics_frame = Some(playback.frame);
                world.drive(&mut staged);
            }
            staged.finish()
        } else {
            begin().finish()
        };
        playback.shown = Some(key);
        let extra = extra.to_vec();
        self.show_posed(pose, passed, extra);
        if live {
            ctx.request_repaint();
        }
    }

    /// Показать готовую позу. `passed` — на сколько секунд ушла физика; `None` — она начата заново.
    pub(super) fn show_posed(&mut self, pose: Pose, passed: Option<f32>, weights: Vec<f32>) {
        let (Some(playback), Some(model)) = (&mut self.playback, &mut self.model) else { return };
        let (pmx, revision) = (model.doc.pmx(), model.doc.revision());
        playback.posed = pmx_anim::deform(pmx, &pose);
        if let Some(stage) = &self.stage {
            // По правилам PMX Editor мягкие тела уже посчитаны вместе с твёрдыми.
            pmx_physics::cloth::put(&stage.cloth, &mut playback.posed);
        } else if self.physics_enabled && !pmx.soft_bodies.is_empty() {
            if playback.soft.as_ref().is_none_or(|(_, built_for)| *built_for != revision) {
                playback.soft = Some((SoftWorld::new(pmx, &playback.posed), revision));
            }
            if let Some((soft, _)) = &mut playback.soft {
                let world = playback.physics.as_ref().map(|(world, _)| world);
                match passed {
                    Some(seconds) => soft.advance(pmx, &playback.posed, world, self.floor_enabled, seconds),
                    None => soft.reset(&playback.posed),
                }
                soft.apply(&mut playback.posed);
            }
        }
        playback.bones = (0..pmx.bones.len()).map(|i| pose.bone_position(i).into()).collect();
        show_pose(&self.renderer, &self.gpu, &mut model.gpu, pmx, &pose, &playback.posed);
        // Тела и соединения рисуются там, куда их привели кости и физика.
        let world = playback.physics.as_ref().filter(|_| self.physics_enabled).map(|(world, _)| world);
        let view = posed_physics(pmx, &pose, world, self.stage.is_some());
        self.renderer.sync_physics(&self.gpu.device, &mut model.gpu, &view);
        playback.physics_view = Some(view);
        self.pose_serial += 1;
        playback.weights = weights;
        playback.pose = Some(pose);
    }

    /// Полоса управления воспроизведением под 3D-видом.
    pub(super) fn playback_bar(&mut self, ui: &mut egui::Ui) {
        if self.is_posing() {
            self.pose_bar(ui);
            return;
        }
        let physics = &mut self.physics_enabled;
        let floor = &mut self.floor_enabled;
        let Some(playback) = &mut self.playback else { return };
        let last = playback.motion.last_frame as f32;
        let mut remove = false;
        ui.horizontal(|ui| {
            if ui.button(if playback.playing { t!("Пауза") } else { t!("Играть") }).clicked() {
                // Доигранное до конца движение при новом запуске начинается сначала.
                if !playback.playing && playback.frame >= last {
                    playback.frame = 0.0;
                }
                playback.playing = !playback.playing;
            }
            if ui.button(t!("В начало")).clicked() {
                playback.frame = 0.0;
            }
            let label = ui.label(t!("Кадр"));
            let mut frame = playback.frame.round();
            ui.spacing_mut().slider_width = (ui.available_width() - 420.0).max(120.0);
            if ui.add(egui::Slider::new(&mut frame, 0.0..=last.max(1.0)).fixed_decimals(0)).labelled_by(label.id).changed() {
                playback.frame = frame.min(last);
                playback.playing = false;
            }
            ui.weak(t!("из {} · {} с", format!("{:.0}", last), format!("{:.1}", playback.frame / 30.0)));
            ui.checkbox(&mut playback.looping, t!("По кругу"));
            let toggled = ui
                .checkbox(physics, t!("Физика"))
                .on_hover_text(t!(
                    "Тела и соединения считаются по ходу движения: волосы и одежда качаются. При перемотке тела возвращаются на места."
                ))
                .changed();
            let floored = ui.checkbox(floor, t!("Пол")).on_hover_text(crate::i18n::tr(FLOOR_HINT)).changed();
            if toggled || floored {
                // Поза показывается заново, а физика начинает с чистого листа.
                playback.shown = None;
                playback.physics = None;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(t!("Убрать движение")).clicked() {
                    remove = true;
                }
                ui.weak(playback.file.as_str());
            });
        });
        if remove {
            self.clear_motion();
        }
    }

    /// Сверить файл движения VMD с открытой моделью и показать результат.
    pub fn check_motion(&mut self, path: PathBuf) {
        let Some(model) = &self.model else {
            self.error = Some(t!("Чтобы сверить движение, сначала откройте модель").to_owned());
            return;
        };
        let motion = std::fs::read(&path)
            .map_err(|e| t!("не удалось прочитать файл: {}", e))
            .and_then(|bytes| Vmd::from_bytes(&bytes).map_err(|e| e.to_string()));
        match motion {
            Ok(motion) => {
                self.error = None;
                self.motion = Some(MotionView {
                    file: file_name(&path),
                    model_name: motion.model_name(),
                    last_frame: motion.last_frame(),
                    bone_keys: motion.bones.len(),
                    morph_keys: motion.morphs.len(),
                    is_camera: motion.is_camera_motion(),
                    report: vmd::match_motion(&motion, model.doc.pmx()),
                });
            }
            Err(message) => self.error = Some(format!("{}: {message}", file_name(&path))),
        }
    }

    pub(super) fn motion_dialog(&mut self) {
        let mut dialog = sabi_ui::files::FileDialog::new().add_filter(t!("Движения VMD"), &["vmd"]);
        if let Some(dir) = self.model.as_ref().map(|m| m.base_dir()) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.check_motion(path);
        }
    }

    /// Окно с результатом сверки движения.
    pub(super) fn motion_window(&mut self, ctx: &egui::Context) {
        let Some(view) = &self.motion else { return };
        let mut open = true;
        crate::pane::Window::new(t!("Движение: {}", view.file))
            .open(&mut open)
            // Окно появляется над 3D-видом, а не поверх вкладок и списков.
            .default_pos(egui::pos2(380.0, 70.0))
            .default_width(420.0)
            .resizable(true)
            .show(ctx, |ui| {
                egui::Grid::new("сведения о движении").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                    let rows = [
                        (t!("Записано для модели"), view.model_name.clone()),
                        (t!("Последний кадр"), t!("{} ({} с)", view.last_frame, format!("{:.1}", view.last_frame as f32 / 30.0))),
                        (t!("Ключей костей"), view.bone_keys.to_string()),
                        (t!("Ключей морфов"), view.morph_keys.to_string()),
                    ];
                    for (name, value) in rows {
                        ui.weak(name);
                        ui.label(value);
                        ui.end_row();
                    }
                });
                ui.separator();
                if view.is_camera {
                    ui.label(t!("Это движение камеры: к модели оно не относится."));
                    return;
                }
                let r = &view.report;
                if r.missing_bones.is_empty() && r.missing_morphs.is_empty() {
                    ui.colored_label(Color32::from_rgb(120, 200, 120), t!("Все кости и морфы движения есть в модели."));
                }
                let section = |ui: &mut egui::Ui, title: String, names: &[String], color: Color32| {
                    if names.is_empty() {
                        return;
                    }
                    ui.colored_label(color, title);
                    egui::ScrollArea::vertical().id_salt(names.as_ptr()).max_height(160.0).show(ui, |ui| {
                        for name in names {
                            ui.label(format!("    {name}"));
                        }
                    });
                };
                section(ui, t!("Костей движения нет в модели: {} из {}", r.missing_bones.len(), r.bones), &r.missing_bones, WARNING_COLOR);
                section(
                    ui,
                    t!("Морфов движения нет в модели: {} из {}", r.missing_morphs.len(), r.morphs),
                    &r.missing_morphs,
                    WARNING_COLOR,
                );
                let unreachable = t!("(имя длиннее 15 байт Shift-JIS или не записывается в ней)");
                section(
                    ui,
                    t!("Кости модели, недоступные для VMD {}: {}", unreachable, r.unreachable_bones.len()),
                    &r.unreachable_bones,
                    Color32::from_gray(170),
                );
                section(
                    ui,
                    t!("Морфы модели, недоступные для VMD {}: {}", unreachable, r.unreachable_morphs.len()),
                    &r.unreachable_morphs,
                    Color32::from_gray(170),
                );
            });
        if !open {
            self.motion = None;
        }
    }
}
