//! Исполнение команд, их доступность и галочки в меню.

use eframe::egui;
use mmd_scene::{Channel, Panel, PhysicsMode, Pivot, Project, RangeKind, Target};

use crate::app::{APP_NAME, App};
use crate::command::{Command as C, in_old_menus};
use crate::dialogs::{After, Dialog};
use crate::files;
use crate::settings::Look;
use crate::view::{self, Tool};

const MODELS: &[&str] = &["pmx", "pmd"];
const ACCESSORIES: &[&str] = &["x", "vac"];
const VIDEOS: &[&str] = &["avi", "mp4", "mkv", "webm", "mov", "wmv"];
const PICTURES: &[&str] = &["png", "bmp", "jpg", "jpeg", "tga"];

/// Пункты меню, которые у MMD серые, пока идёт проигрывание.
const CLOSED_WHILE_PLAYING: &[C] = &[
    C::New,
    C::Open,
    C::Save,
    C::SaveAs,
    C::ExportVideo,
    C::ExportPicture,
    C::LoadPose,
    C::SavePose,
    C::LoadMotion,
    C::SaveMotion,
    C::LoadSound,
    C::ScreenSize,
    C::LoadBackVideo,
    C::LoadBackPicture,
    C::DeleteUnused,
    C::SelectCamera,
    C::SelectLight,
    C::SelectShadow,
    C::SelectGravity,
    C::SelectAccessory,
    C::SelectBones,
    C::SelectMorphs,
    C::SelectShow,
    C::ScaleCamera,
    C::ScaleBones,
    C::ScaleMorphs,
    C::BiasCenter,
    C::DeleteLips,
    C::LipSync,
    C::ShiftLips,
    C::DeleteEyes,
    C::Blink,
    C::DeleteBrows,
    C::ResetMorphs,
    C::RegisterMorphs,
    C::EnglishNames,
    C::ToonTextures,
    C::PhysicsModel,
    C::SaveModel,
];

impl App {
    /// Команда с кнопки. В MMD нажатая кнопка правки костей отжимается повторным щелчком, а клавиша
    /// так действует только у «выбора».
    pub(crate) fn press(&mut self, command: C, ctx: &eframe::egui::Context) {
        if matches!(command, C::ToolBox | C::ToolRotate | C::ToolMove) && self.checked(command) == Some(true) {
            self.view.tool = Tool::Off;
        } else {
            self.run(command, ctx);
        }
        // Кнопка вида выбирает строку камеры и при правке модели, и когда сам вид ведёт кость; клавиша — нет.
        if self.is_legacy() && crate::command::is_side(command) {
            self.studio.touch_row(Channel::Camera);
        }
    }

    pub(crate) fn save(&mut self, new_name: bool) -> bool {
        let path = match (&self.path, new_name) {
            (Some(path), false) => Some(path.clone()),
            _ => {
                let name = self.path.as_deref().map_or_else(|| "project.pmm".to_owned(), files::name);
                self.pick_new("pmm", t!("сохранить проект"), &name, &["pmm"])
            }
        };
        path.is_some_and(|path| self.save_project(&path))
    }

    /// Сделать что-то, что закрывает проект: сначала спросить о несохранённом.
    pub(crate) fn ask_then(&mut self, after: After, ctx: &egui::Context) {
        if self.is_legacy() {
            self.ask_to_leave(after, ctx);
        } else if self.is_dirty() {
            self.dialogs.push(Dialog::Unsaved(after));
        } else {
            self.after(after, ctx);
        }
    }

    pub(crate) fn after(&mut self, after: After, ctx: &egui::Context) {
        match after {
            After::New => {
                self.enhanced = false;
                if self.is_legacy() {
                    self.view.ghost = false;
                }
                self.reset(Project::default(), 0, Target::Stage);
                self.recall_size();
            }
            After::Ask => {
                if let Some(path) = self.pick("pmm", t!("открыть проект"), &["pmm"]) {
                    self.open_project(&path, ctx);
                }
            }
            After::Open(path) => {
                if self.is_legacy() {
                    self.keep_dropped("pmm", &path);
                }
                self.open_project(&path, ctx);
            }
            After::Exit => {
                self.leaving = true;
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
            }
        }
    }

    pub fn enabled(&self, command: C) -> bool {
        let model = self.studio.target != Target::Stage;
        let stage = !model;
        let idle = self.play.is_none() && self.export.is_none();
        let legacy = self.settings.look == Look::Legacy;
        // MMD при проигрывании закрывает только часть пунктов меню, остальные живут по обычным правилам.
        let own = legacy && self.export.is_none() && command != C::Exit && (in_old_menus(command) || command == C::AutoCurve);
        if !idle && own && CLOSED_WHILE_PLAYING.contains(&command) {
            return false;
        }
        if !idle && !own {
            // Пока идёт проигрывание, можно менять только то, как оно выглядит.
            let view = matches!(
                command,
                C::ViewFront
                    | C::ViewBack
                    | C::ViewLeft
                    | C::ViewRight
                    | C::ViewTop
                    | C::ViewBottom
                    | C::ViewCamera
                    | C::Information
                    | C::Axes
                    | C::GroundShadow
                    | C::FineShadow
                    | C::SaveCpu
            );
            return command == C::Play || command == C::FullScreen || command == C::Exit || view && self.export.is_none();
        }
        match command {
            // Пока открыто окно тел, MMD не играет и не меняет модель.
            C::Play | C::NextTarget | C::PreviousTarget | C::ToStage if crate::rig::Rig::opened(self).is_some() => false,
            // У MMD эти кнопки доступны всегда, а «растянуть» — только у модели.
            C::CopyKeys | C::DeleteKeys | C::DeleteAccessory if legacy => true,
            C::Stretch if legacy => model,
            C::DeleteUnused | C::EdgeWidth if legacy => model,
            C::GroundShadowColor
            | C::GroundShadowClear
            | C::ShowBackVideo
            | C::ShowBackPicture
            | C::OnTop
            | C::SoundWithFrame
            | C::SoundOff
            | C::Kinect
            | C::CaptureMirror
            | C::CaptureLost
            | C::CaptureMan
            | C::CaptureFile
            | C::EnglishNames
            | C::ToonTextures
            | C::PhysicsModel
            | C::SaveModel
                if legacy =>
            {
                true
            }
            C::SelectAccessory if legacy => stage,
            C::PasteElsewhere if legacy => self.studio.can_paste_onto_chosen(),
            C::PasteReversed if legacy => self.studio.can_paste_reversed(),
            C::Undo => self.studio.can_undo(),
            C::Redo => self.studio.can_redo(),
            C::LoadPose | C::SavePose => model,
            C::SelectCamera | C::SelectLight | C::SelectShadow | C::SelectGravity | C::ScaleCamera => stage,
            C::SelectAccessory => stage && self.studio.accessory.is_some(),
            C::SelectBones
            | C::SelectMorphs
            | C::SelectShow
            | C::ScaleBones
            | C::ScaleMorphs
            | C::BiasCenter
            | C::DeleteLips
            | C::LipSync
            | C::ShiftLips
            | C::DeleteEyes
            | C::Blink
            | C::DeleteBrows
            | C::ResetMorphs
            | C::RegisterMorphs
            | C::SelectPhysical
            | C::SelectPhysicsKeys
            | C::ChangePhysicsKeys
            | C::EnglishNames
            | C::ToonTextures
            | C::PhysicsModel
            | C::SaveModel
            | C::SelectAllBones
            | C::SelectChanged
            | C::ResetBones
            | C::CopyPose
            | C::OutsideParent
            | C::DeleteModel
            | C::ToolSelect
            | C::ToolBox
            | C::ToolRotate
            | C::ToolMove => model,
            C::PastePose | C::PastePoseReversed => model && self.studio.pose.is_some(),
            C::CopyKeys | C::DeleteKeys => self.studio.has_selected_keys(),
            C::PasteKeys | C::PasteReversed | C::PasteElsewhere => self.studio.clipboard().is_some(),
            C::ShowBackVideo => self.studio.project.settings.video.path.is_some(),
            C::ShowBackPicture => self.studio.project.settings.picture.path.is_some(),
            C::OnTop => self.view.separate,
            C::SoundWithFrame | C::SoundOff => self.player.is_some(),
            C::GroundShadowColor | C::GroundShadowClear => self.studio.project.settings.ground_shadow,
            C::DeleteAccessory => self.studio.accessory.is_some(),
            C::Accessories => !self.studio.project.accessories.is_empty(),
            C::DrawOrder | C::CalcOrder => !self.studio.project.models.is_empty(),
            // MMD открывает запись движения, только когда датчик Kinect уже работает.
            C::CaptureMotion => legacy && self.kinect.is_tracking() && model,
            C::Kinect | C::CaptureMirror | C::CaptureLost | C::CaptureMan | C::CaptureFile => self.is_legacy(),
            C::NextTarget | C::PreviousTarget => !self.studio.project.models.is_empty(),
            C::ToStage => model,
            // Без модели они в MMD ходят по камере, свету и аксессуарам.
            C::PreviousBone | C::NextBone => model || self.is_legacy(),
            _ => true,
        }
    }

    /// Галочка у пункта меню; `None` — пункт без галочки.
    pub fn checked(&self, command: C) -> Option<bool> {
        let (set, own) = (&self.studio.project.settings, &self.settings);
        Some(match command {
            C::SoundWithFrame => own.sound_with_frame,
            C::SoundOff => own.sound_off,
            C::SameFolder => own.same_folder,
            C::SeparateWindow => self.view.separate,
            C::OnTop => self.view.on_top,
            C::Tracking => set.tracking,
            C::FollowModel => set.pivot == Pivot::Model,
            C::FollowBone => set.pivot == Pivot::Bone,
            C::Information => set.information,
            C::Axes => set.axes,
            C::GroundShadow => set.ground_shadow,
            C::GroundShadowClear => set.ground_shadow_clear,
            C::Ghost => self.view.ghost,
            C::HideModels => self.view.hide_models,
            C::Antialias => own.antialias,
            C::Mipmap => own.mipmap,
            C::SelfShadow => set.self_shadow,
            C::FineShadow => own.fine_shadow,
            C::EffectsOn => self.effects.on,
            C::EffectsReload => own.effects_reload,
            C::EffectsSave => own.effects_save,
            C::Wireframe => self.view.wireframe,
            C::FullScreen => self.view.full_screen,
            C::FpsFree => set.fps_limit.is_none(),
            C::Fps30 => set.fps_limit == Some(30),
            C::Fps60 => set.fps_limit == Some(60),
            C::SaveCpu => own.save_cpu,
            C::BlackBackground => set.black_background,
            C::ShowBackVideo => set.video.shown && set.video.path.is_some(),
            C::ShowBackPicture => set.picture.shown && set.picture.path.is_some(),
            C::CaptureOff | C::CaptureScreen | C::Capture43 | C::CaptureVideo => {
                usize::from(self.studio.project.settings.capture)
                    == [C::CaptureOff, C::CaptureScreen, C::Capture43, C::CaptureVideo].iter().position(|c| *c == command)?
            }
            C::PhysicsOnOff => set.physics == PhysicsMode::OnOff,
            C::PhysicsAlways => set.physics == PhysicsMode::Anytime,
            C::PhysicsTrace => set.physics == PhysicsMode::Trace,
            C::PhysicsNever => set.physics == PhysicsMode::Never,
            C::PhysicsPlay => own.physics_play,
            C::Kinect => self.kinect.is_on(),
            C::CaptureMotion => self.kinect.is_capturing(),
            C::CaptureMirror => self.view.kinect[0],
            C::CaptureLost => self.view.kinect[1],
            C::CaptureMan => self.view.kinect[2],
            C::Bodies => self.view.bodies,
            C::Floor => set.floor,
            C::ToolSelect => self.view.tool == Tool::Select,
            C::ToolBox => self.view.tool == Tool::Box,
            C::ToolRotate => self.view.tool == Tool::Rotate,
            C::ToolMove => self.view.tool == Tool::Move,
            C::LocalAxes => self.view.local,
            C::AutoCurve => own.auto_curve,
            C::LegacyView => own.look == Look::Legacy,
            C::ModernView => own.look == Look::Modern,
            _ => return None,
        })
    }

    /// Кривые для новых ключей нового вида: с панели, если стоит «auto». В прежнем их ставит сама запись.
    pub(crate) fn curves_for_key<const N: usize>(&self) -> Option<[mmd_scene::Curve; N]> {
        (self.settings.auto_curve && !self.is_legacy()).then(|| std::array::from_fn(|i| self.curves.own[i]))
    }

    pub(crate) fn register_main(&mut self) {
        if self.studio.target == Target::Stage && self.studio.classic {
            let curves = self.curves_for_key();
            self.studio.edit(|s| s.register_rows(curves));
        } else if self.studio.target == Target::Stage {
            let curves = self.curves_for_key();
            self.studio.edit(|s| s.register_camera(curves));
        } else {
            let curves = self.curves_for_key();
            let found = self.found_by_physics();
            self.studio.edit(|s| {
                s.take_found(&found);
                s.register_bones(curves);
            });
        }
    }

    /// Где физика держит выбранные кости: MMD пишет в ключи и в позу именно это.
    pub(crate) fn found_by_physics(&self) -> Vec<mmd_scene::Found> {
        let model = self.studio.model().filter(|_| self.is_legacy());
        model.map_or_else(Vec::new, |m| self.stage.found(m, self.physics()))
    }

    fn step_bone(&mut self, by: i64) {
        if self.is_legacy() {
            return self.step_row(by);
        }
        let rows = crate::timeline::rows(&self.studio);
        let Some(m) = self.studio.model() else { return };
        // Порядок — как на шкале, вместе со свёрнутыми группами.
        let mut bones: Vec<usize> = Vec::new();
        for channel in rows.iter().flat_map(|r| &r.channels) {
            if let Channel::Bone(b) = channel
                && !bones.contains(b)
            {
                bones.push(*b);
            }
        }
        let now = bones.iter().position(|b| *b == m.active).map_or(0, |i| i as i64 + by);
        if let Some(bone) = usize::try_from(now).ok().and_then(|i| bones.get(i)) {
            self.studio.select_bone(*bone, false);
        }
    }

    /// Стрелки вверх и вниз в MMD: по костям раскрытых групп, а у сцены — по строкам шкалы.
    fn step_row(&mut self, by: i64) {
        let rows = crate::timeline::rows(&self.studio);
        if self.studio.target == Target::Stage {
            let now = rows.iter().position(|r| r.chosen);
            let next = now.map_or(0, |i| (i as i64 + by).clamp(0, rows.len() as i64 - 1) as usize);
            crate::timeline::choose(self, &rows[next], false);
            self.timeline.show(next, 0);
            return;
        }
        let Some(m) = self.studio.model() else { return };
        // Первая строка — главная кость; дальше в счёт идут только раскрытые группы.
        let mut bones: Vec<usize> = Vec::new();
        for row in rows.iter().filter(|r| r.group.is_none()) {
            if let [Channel::Bone(b)] = row.channels[..] {
                bones.push(b);
            }
        }
        let Some(root) = bones.first().copied() else { return };
        let next = match bones.iter().position(|b| *b == m.active) {
            Some(i) => usize::try_from(i as i64 + by).ok().and_then(|i| bones.get(i)).copied(),
            // Главной кости нет: начинают с первой.
            None if m.active == mmd_scene::NO_BONE => Some(root),
            // Кость из свёрнутой группы: идут к ближайшей раскрытой.
            None => m.asset.groups.iter().position(|g| g.bones.contains(&m.active)).map(|own| {
                let open = |i: usize| m.open.get(i).copied().unwrap_or(false);
                let groups = || m.asset.groups.iter().enumerate().filter(|(i, g)| open(*i) && !g.bones.is_empty());
                if by < 0 {
                    groups().rfind(|(i, _)| *i < own).and_then(|(_, g)| g.bones.last()).copied().unwrap_or(root)
                } else {
                    groups().find(|(i, _)| *i > own).and_then(|(_, g)| g.bones.first()).copied().unwrap_or(m.active)
                }
            }),
        };
        let Some(next) = next.filter(|next| *next != m.active) else { return };
        self.studio.select_bone(next, false);
        let at = rows.iter().rposition(|r| r.group.is_none() && r.channels == [Channel::Bone(next)]);
        self.timeline.show(at.unwrap_or(0), 1);
    }

    fn step_target(&mut self, by: i64) {
        let ids: Vec<_> = self.studio.project.models.iter().map(|m| m.id).collect();
        if ids.is_empty() {
            return;
        }
        let next = match self.studio.target {
            // Кнопка «к модели» возвращает к той, что правили последней.
            Target::Stage => ids.iter().position(|id| Some(*id) == self.view.edited).unwrap_or(0),
            Target::Model(id) => (ids.iter().position(|i| *i == id).unwrap_or(0) as i64 + by).rem_euclid(ids.len() as i64) as usize,
        };
        self.studio.set_target(Target::Model(ids[next]));
        self.timeline.home();
    }

    fn reload_textures(&mut self) {
        self.cast.clear();
        self.effects.forget();
        self.jump = true;
    }
}

/// Почему не записалась модель: диск не дал или в файл она не укладывается.
enum Unsaved {
    Io(std::io::Error),
    Format(String),
}

fn save_pmx(pmx: &mmd_format::pmx::Pmx, path: &std::path::Path) -> Result<Vec<String>, Unsaved> {
    pmx.save(path).map(|()| Vec::new()).map_err(|e| match e {
        mmd_format::pmx::SaveError::Io(e) => Unsaved::Io(e),
        e => Unsaved::Format(e.to_string()),
    })
}

/// Записать модель как PMD. Возвращает, что в него не поместилось.
fn save_pmd(pmx: &mmd_format::pmx::Pmx, path: &std::path::Path) -> Result<Vec<String>, Unsaved> {
    let (pmd, lost) = mmd_format::pmd::from_pmx(pmx).map_err(Unsaved::Format)?;
    mmd_format::write_file(path, &pmd.to_bytes()).map_err(Unsaved::Io)?;
    Ok(lost)
}

fn flip(value: &mut bool) {
    *value = !*value;
}

/// Кнопки «select all» и «unregisted» MMD нажимают и «select», какая бы ни была нажата до них.
fn pick_bones(app: &mut App) {
    if app.is_legacy() {
        app.view.tool = Tool::Select;
    }
}

#[allow(clippy::too_many_lines)]
pub fn run(app: &mut App, command: C, ctx: &egui::Context) {
    sabi_ui::crash::note(format!("команда {command:?}"));
    let stage = app.studio.target == Target::Stage;
    let legacy = app.is_legacy();
    let kind = |model, other| if stage { RangeKind::One(other) } else { model };
    macro_rules! set {
        ($field:ident) => {{ flip(&mut app.studio.project.settings.$field) }};
    }
    let select = |app: &mut App, kind| app.studio.select_range(kind, 0, u32::MAX, false);
    let physics = |app: &mut App, mode| {
        app.studio.project.settings.physics = mode;
        app.jump = true;
    };
    match command {
        C::New => app.ask_then(After::New, ctx),
        C::Open => app.ask_then(After::Ask, ctx),
        C::Save | C::SaveAs => {
            if app.save(command == C::SaveAs) && legacy {
                sabi_ui::native::beep();
            }
        }
        // MMD сперва спрашивает файл, а уже потом — что в него писать.
        C::ExportVideo if legacy && !app.headless => {
            if let Some(path) = app.pick_video(&["avi"]) {
                let mut plan = crate::export::Plan::new(app);
                plan.aim(path);
                app.dialogs.push(Dialog::Video(plan));
            }
        }
        C::ExportVideo => app.dialogs.push(Dialog::video(app)),
        C::ExportPicture => {
            if let Some(path) = app.pick_new("picture", t!("сохранить картинку"), "picture.png", &["png", "bmp", "jpg"]) {
                match crate::export::picture(app, &path) {
                    Ok(()) => app.say(t!("картинка сохранена: {}", files::name(&path))),
                    Err(e) => app.fail(e),
                }
            }
        }
        C::LoadPose => {
            if let Some(path) = app.pick("vpd", t!("загрузить позу"), &["vpd"]) {
                app.load_pose(&path);
            }
        }
        C::SavePose => {
            // Режим «anytime» в файл позы MMD не пускает.
            let found = if app.physics() == PhysicsMode::Anytime { Vec::new() } else { app.found_by_physics() };
            let vpd = app.studio.save_vpd_with(&found);
            if vpd.is_none() && legacy {
                return app.inform(t!("сохранить позу"), t!("Поза сохраняется только у выбранных костей.\nВыберите кости."));
            }
            let Some(vpd) = vpd else { return app.fail(t!("выберите кости, поза которых нужна")) };
            if let Some(path) = app.pick_new("vpd", t!("сохранить позу"), "pose.vpd", &["vpd"])
                && let Err(e) = mmd_format::write_file(&path, &vpd.to_bytes())
            {
                app.unwritten(false, &e);
            }
        }
        C::LoadMotion => {
            if let Some(path) = app.pick("vmd", t!("загрузить движение"), &["vmd"]) {
                app.load_motion(&path);
            }
        }
        C::SaveMotion => {
            if !app.studio.has_selected_keys() && legacy {
                return app.inform(t!("сохранить движение"), t!("Движение сохраняется только из выбранных ключей.\nВыберите ключи."));
            }
            if !app.studio.has_selected_keys() {
                return app.fail(t!("выберите ключи, которые надо сохранить"));
            }
            let vmd = match app.studio.model().filter(|_| !stage) {
                Some(m) => mmd_scene::model_vmd(m),
                None => mmd_scene::camera_vmd(&app.studio.project),
            };
            // Ключей силы тяжести и аксессуаров в движении не бывает: выбраны только они — для MMD не выбрано ничего.
            let Some(vmd) = vmd else {
                if legacy {
                    app.inform(t!("сохранить движение"), t!("Движение сохраняется только из выбранных ключей.\nВыберите ключи."));
                }
                return;
            };
            if let Some(path) = app.pick_new("vmd", t!("сохранить движение"), "motion.vmd", &["vmd"])
                && let Err(e) = mmd_format::write_file(&path, &vmd.to_bytes())
            {
                app.unwritten(false, &e);
            }
        }
        C::LoadSound => {
            if let Some(path) = app.pick("wav", t!("загрузить звук WAV"), &["wav"]) {
                app.load_sound(&path);
            }
        }
        C::SoundWithFrame => flip(&mut app.settings.sound_with_frame),
        C::SoundOff => flip(&mut app.settings.sound_off),
        C::SameFolder => flip(&mut app.settings.same_folder),
        C::Exit => app.ask_then(After::Exit, ctx),

        C::NumericInput => app.dialogs.push(Dialog::Numeric),
        C::ZeroAngles if stage => {
            app.studio.project.camera_now.set_angles([0.0; 3]);
            view::touch_camera(app);
        }
        C::ZeroAngles if legacy => {
            if app.studio.has_active_bone() {
                app.studio.edit(|s| s.change_active(|b| b.rotation = Default::default()));
            }
        }
        C::ZeroAngles => app.studio.edit(|s| s.change_bones(|b| b.rotation = Default::default())),
        C::DeleteUnused => {
            let gone = app.studio.edit(|s| s.delete_unused_keys());
            if legacy {
                app.inform(C::DeleteUnused.label(), t!("удалено лишних ключей: {}", gone));
            } else {
                app.say(t!("удалено лишних ключей: {}", gone));
            }
        }
        C::SelectCamera => select(app, RangeKind::One(Channel::Camera)),
        C::SelectLight => select(app, RangeKind::One(Channel::Light)),
        C::SelectShadow => select(app, RangeKind::One(Channel::Shadow)),
        C::SelectGravity => select(app, RangeKind::One(Channel::Gravity)),
        // MMD берёт ключи всех аксессуаров, какой бы ни был показан.
        C::SelectAccessory if legacy => select(app, RangeKind::AllAccessories),
        C::SelectAccessory => select(app, app.studio.accessory.map_or(RangeKind::AllAccessories, |id| RangeKind::One(Channel::Accessory(id)))),
        C::SelectBones => select(app, RangeKind::AllBones),
        C::SelectMorphs => select(app, RangeKind::AllMorphs),
        C::SelectShow => select(app, RangeKind::Show),
        C::ScaleCamera => app.dialogs.push(Dialog::ScaleCamera([(1.0, 0.0); 8])),
        C::ScaleBones => app.dialogs.push(Dialog::ScaleBones([(1.0, 0.0); 6])),
        C::ScaleMorphs => app.dialogs.push(Dialog::ScaleMorphs((1.0, 0.0))),
        C::PasteElsewhere if legacy => app.ask_about_elsewhere(),
        C::PasteElsewhere => app.dialogs.push(Dialog::PasteAt(app.studio.at())),
        // Когда сдвигать у костей нечего, MMD не трогает ни позу, ни отмену.
        C::InsertMain | C::DeleteMain if legacy && !stage && !app.studio.has_bones_to_shift() => app.mark_changed(),
        C::InsertMain => app.studio.edit(|s| s.shift_frames(kind(RangeKind::AllBones, Channel::Camera), 1)),
        C::DeleteMain => app.studio.edit(|s| s.shift_frames(kind(RangeKind::AllBones, Channel::Camera), -1)),
        C::InsertSecond => app.studio.edit(|s| s.shift_frames(kind(RangeKind::AllMorphs, Channel::Light), 1)),
        C::DeleteSecond => app.studio.edit(|s| s.shift_frames(kind(RangeKind::AllMorphs, Channel::Light), -1)),
        C::BiasCenter => app.dialogs.push(Dialog::Bias([0.0; 3])),

        C::ScreenSize => app.dialogs.push(Dialog::ScreenSize(app.studio.project.settings.size)),
        C::SeparateWindow => flip(&mut app.view.separate),
        C::OnTop => flip(&mut app.view.on_top),
        C::Tracking => {
            let tracking = !app.studio.project.settings.tracking;
            set!(tracking);
            if tracking {
                let frame = app.studio.frame();
                app.studio.project.seek_stage(frame);
            }
        }
        C::FollowModel | C::FollowBone => {
            let pivot = if command == C::FollowModel { Pivot::Model } else { Pivot::Bone };
            let now = &mut app.studio.project.settings.pivot;
            *now = if *now == pivot { Pivot::Origin } else { pivot };
        }
        C::Information => set!(information),
        C::Axes => set!(axes),
        C::GroundShadow => set!(ground_shadow),
        C::GroundShadowColor => app.dialogs.push(Dialog::GroundShadow),
        C::GroundShadowClear => set!(ground_shadow_clear),
        C::Ghost => flip(&mut app.view.ghost),
        C::HideModels => flip(&mut app.view.hide_models),
        C::EdgeWidth => app.dialogs.push(Dialog::EdgeWidth),
        C::EdgeColor if legacy && sabi_ui::color::system_window() => {
            let color = &mut app.studio.project.settings.edge_color;
            *color = sabi_ui::color::ask(*color).unwrap_or(*color);
        }
        C::EdgeColor => app.dialogs.push(Dialog::EdgeColor),
        C::Antialias => {
            flip(&mut app.settings.antialias);
            app.set_quality();
        }
        C::Mipmap => {
            flip(&mut app.settings.mipmap);
            app.set_quality();
        }
        C::SelfShadow => set!(self_shadow),
        C::FineShadow => {
            flip(&mut app.settings.fine_shadow);
            app.set_quality();
        }
        C::Wireframe => flip(&mut app.view.wireframe),
        C::FullScreen => {
            flip(&mut app.view.full_screen);
            // Клавишу могли нажать и в отдельном окне.
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Fullscreen(app.view.full_screen));
        }
        C::FpsFree => app.studio.project.settings.fps_limit = None,
        C::Fps30 => app.studio.project.settings.fps_limit = Some(30),
        C::Fps60 => app.studio.project.settings.fps_limit = Some(60),
        C::SaveCpu => flip(&mut app.settings.save_cpu),

        C::Accessories => app.dialogs.push(Dialog::Accessories),
        C::DrawOrder => app.dialogs.push(Dialog::Order(false)),
        C::CalcOrder => app.dialogs.push(Dialog::Order(true)),
        C::BlackBackground => set!(black_background),
        C::LoadBackVideo => {
            if let Some(path) = app.pick("video", t!("загрузить видео на фон"), VIDEOS) {
                app.load_back_video(&path);
                if !legacy {
                    app.dialogs.push(Dialog::Backdrop(true));
                }
            }
        }
        C::LoadBackPicture => {
            if let Some(path) = app.pick("back", t!("загрузить картинку на фон"), PICTURES) {
                app.load_back_picture(&path);
                if !legacy {
                    app.dialogs.push(Dialog::Backdrop(false));
                }
            }
        }
        C::ShowBackVideo => flip(&mut app.studio.project.settings.video.shown),
        C::ShowBackPicture => flip(&mut app.studio.project.settings.picture.shown),
        C::CaptureOff => app.studio.project.settings.capture = 0,
        C::CaptureScreen => app.studio.project.settings.capture = 1,
        C::Capture43 => app.studio.project.settings.capture = 2,
        C::CaptureVideo => app.studio.project.settings.capture = 3,

        C::DeleteLips if legacy => app.ask_about_face(Panel::Mouth),
        C::DeleteEyes if legacy => app.ask_about_face(Panel::Eye),
        C::DeleteBrows if legacy => app.ask_about_face(Panel::Brow),
        C::DeleteLips => app.studio.edit(|s| s.delete_panel_keys(Panel::Mouth)),
        C::DeleteEyes => app.studio.edit(|s| s.delete_panel_keys(Panel::Eye)),
        C::DeleteBrows => app.studio.edit(|s| s.delete_panel_keys(Panel::Brow)),
        C::LipSync => {
            if let Some(path) = app.pick("vsq", t!("движения губ по файлу VSQ"), &["vsq", "mid"]) {
                app.load_lips(&path);
            }
        }
        C::ShiftLips => app.dialogs.push(Dialog::ShiftLips(0)),
        // Без нужного морфа MMD окно не открывает.
        C::Blink if legacy && app.studio.model().is_some_and(|m| m.asset.morph("まばたき").is_none()) => {
            app.inform(C::Blink.label(), t!("Моргания не поставить: в модели нет морфа «まばたき»."));
        }
        C::Blink => app.dialogs.push(Dialog::Blink(app.studio.at(), app.studio.project.last_frame().max(300))),
        C::ResetMorphs => app.studio.edit(|s| s.reset_morphs()),
        C::RegisterMorphs => app.studio.edit(|s| s.register_all_morphs()),

        C::PhysicsOnOff => physics(app, PhysicsMode::OnOff),
        C::PhysicsAlways => physics(app, PhysicsMode::Anytime),
        C::PhysicsTrace => {
            app.studio.checkpoint();
            physics(app, PhysicsMode::Trace);
        }
        C::PhysicsNever => physics(app, PhysicsMode::Never),
        C::PhysicsPlay => flip(&mut app.settings.physics_play),
        C::Bodies => flip(&mut app.view.bodies),
        C::Gravity => app.dialogs.push(Dialog::Gravity),
        C::ResetBodies => {
            app.stage.reset();
            app.jump = true;
        }
        C::Floor => {
            set!(floor);
            // В MMD тела остаются, где были.
            app.jump |= !legacy;
        }
        C::SelectPhysical => app.studio.select_physical_bones(),
        C::SelectPhysicsKeys => app.studio.select_physics_keys(),
        C::ChangePhysicsKeys => app.dialogs.push(Dialog::PhysicsKeys),
        C::AboutPhysics if legacy => {
            app.inform(C::AboutPhysics.label(), "Bullet Physics Library Ver.3.26\n\nhttp://www.bulletphysics.com/");
        }
        C::AboutPhysics => app.dialogs.push(Dialog::Message(
            t!("Физику считает Bullet Physics — та же библиотека, что в MMD.\nРасчёт идёт 65 раз в секунду сцены, все модели стоят в одном мире и задевают друг друга.").into(),
        )),

        C::CaptureFile if stage => app.inform(t!("открыть файл oni"), t!("Выберите модель!")),
        C::Kinect => crate::kinect::toggle(app),
        // Как и MMD: сперва файл, потом библиотека датчика.
        C::CaptureFile => {
            if let Some(oni) = app.pick("oni", t!("открыть файл oni"), &["oni"]) {
                crate::kinect::open(app, oni);
            }
        }
        C::CaptureMirror => flip(&mut app.view.kinect[0]),
        C::CaptureLost => flip(&mut app.view.kinect[1]),
        C::CaptureMan => flip(&mut app.view.kinect[2]),
        C::CaptureMotion => crate::kinect::capture(app),

        // Без модели эти окна не открываются.
        C::EnglishNames | C::ToonTextures | C::SaveModel if app.studio.model().is_none() => {}

        C::EnglishNames => app.dialogs.push(Dialog::Names(String::new())),
        C::ToonTextures => app.dialogs.push(Dialog::Toons),
        C::PhysicsModel => {
            if let Some(rig) = crate::rig::Rig::new(app) {
                app.dialogs.push(Dialog::Rig(rig));
            }
        }
        C::SaveModel => {
            let name = app.studio.model().map_or_else(String::new, |m| files::name(&m.asset.path.with_extension("pmx")));
            if let Some(path) = app.pick_new("model", t!("сохранить модель как"), &name, &["pmx"])
                && let Some(m) = app.studio.model()
            {
                let pmx = &m.asset.pmx;
                // Прежний вид пишет PMD, как MMD, если не выбран PMX.
                let whole = !legacy || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pmx"));
                let written = if whole { save_pmx(pmx, &path) } else { save_pmd(pmx, &path) };
                match written {
                    Ok(lost) => {
                        app.enhanced = false;
                        if !lost.is_empty() {
                            let lost = lost.iter().map(|l| crate::i18n::dynamic(l)).collect::<Vec<_>>().join("\n");
                            app.inform(C::SaveModel.label(), format!("{}\n{lost}", t!("В этот формат поместилось не всё:")));
                        }
                    }
                    Err(Unsaved::Io(e)) => app.unwritten(false, &e),
                    Err(Unsaved::Format(e)) => app.fail(t!("не удалось сохранить: {}", crate::i18n::dynamic(&e))),
                }
            }
        }
        C::ReloadTextures => app.reload_textures(),
        C::EffectMapping => {
            let window = Dialog::Effects(crate::mapping::Mapping::new(app));
            crate::dialogs::open_once(app, ctx, window);
        }
        C::EffectsOn => flip(&mut app.effects.on),
        C::EffectsReload => flip(&mut app.settings.effects_reload),
        C::EffectsSave => flip(&mut app.settings.effects_save),
        C::EffectsRefresh => app.effects.forget(),
        C::DebugArchive => app.desk.begin(ctx),
        C::EffectsLog => crate::dialogs::open_once(app, ctx, Dialog::EffectLog),
        C::AboutEffects if legacy => {
            app.inform(t!("о MikuMikuEffect"), "MikuMikuEffect ver0.37 in MikuMikuDance\n(by 舞力介入Ｐ)");
        }
        C::AboutEffects => app.dialogs.push(Dialog::Message(
            t!("Эффекты MikuMikuEffect рисует Direct3D 9, как в MMD: подходят те же файлы .fx.\nАксессуар или модель с одноимённым .fx рядом получает его сразу. Назначения хранятся в файле .emm рядом с проектом, для одной модели — в .emd рядом с ней.").into(),
        )),
        C::About if legacy => app.dialogs.push(Dialog::About),
        C::Language => app.choose_language(crate::i18n::other(&app.settings)),
        C::About => app.dialogs.push(Dialog::Message(t!(
            "{} {}\nПереписанный на Rust MikuMikuDance: те же проекты .pmm, движения .vmd, позы .vpd и модели .pmx/.pmd.\nСвободная программа, лицензия GPL-3.0.",
            APP_NAME,
            crate::app::version()
        ))),

        C::Undo => {
            app.studio.undo();
            app.jump = true;
        }
        C::Redo => {
            app.studio.redo();
            app.jump = true;
        }
        C::Play => {
            if app.play.is_some() {
                app.stop();
            } else {
                app.start();
            }
        }
        C::CopyKeys => {
            app.studio.copy_keys();
        }
        C::PasteKeys | C::PasteReversed => {
            app.studio.edit(|s| s.paste_keys(command == C::PasteReversed));
            // После вставки у модели MMD ставит тела на места, а у сцены заново берёт из ключей и последнюю модель.
            app.jump |= legacy && !stage;
            if let Some(model) = app.view.edited.filter(|_| legacy && stage) {
                app.studio.reread(model);
            }
        }
        C::DeleteKeys if app.studio.has_selected_keys() => app.studio.edit(|s| s.delete_selected_keys()),
        // Без выбранных ключей MMD всё равно берёт модель или сцену из ключей заново.
        C::DeleteKeys if legacy => {
            app.studio.refresh();
            app.mark_changed();
        }
        C::DeleteKeys => {}
        C::CopyPose => {
            app.studio.copy_pose();
        }
        C::PastePose | C::PastePoseReversed => {
            app.studio.edit(|s| s.paste_pose(command == C::PastePoseReversed));
            app.jump |= legacy;
        }
        C::Register => app.register_main(),
        C::SelectAllBones => {
            let asset = app.studio.model().map(|m| m.asset.clone());
            if legacy {
                app.studio.mark_visible_bones();
            } else if let Some(asset) = asset {
                app.studio.select_bones(|b| asset.bone_flag(b, mmd_format::pmx::BoneFlags::VISIBLE), false);
            }
            pick_bones(app);
        }
        C::SelectChanged => {
            app.studio.select_unregistered();
            pick_bones(app);
        }
        C::ResetBones => app.studio.edit(|s| s.reset_bones()),
        // Повторное «выбор» прячет кости, как в MMD.
        C::ToolSelect => app.view.tool = if app.view.tool == Tool::Select { Tool::Off } else { Tool::Select },
        C::ToolBox => app.view.tool = Tool::Box,
        C::ToolRotate => app.view.tool = Tool::Rotate,
        C::ToolMove => app.view.tool = Tool::Move,
        C::LocalAxes => view::next_axes(app),
        C::PreviousFrame => app.step(app.studio.frame() - 1.0),
        C::NextFrame => app.step(app.studio.frame() + 1.0),
        C::PreviousKey => {
            if let Some(frame) = app.studio.previous_key() {
                app.go(frame as f32);
            }
        }
        C::NextKey => {
            if let Some(frame) = app.studio.next_key() {
                app.go(frame as f32);
            }
        }
        C::FirstFrame => app.go(0.0),
        C::ToMark => app.go(app.view.mark as f32),
        C::ShadowMap => flip(&mut app.view.shadow_map),
        C::FineShadowNote => app.inform(t!("подробные тени"), t!("Вместо этой клавиши теперь кнопка «Fshadow».")),
        C::LastFrame => app.go(app.studio.project.last_frame() as f32),
        C::NextTarget => app.step_target(1),
        C::PreviousTarget => app.step_target(-1),
        C::ToStage => {
            app.studio.set_target(Target::Stage);
            app.timeline.home();
        }
        C::PreviousBone => app.step_bone(-1),
        C::NextBone => app.step_bone(1),
        C::AutoCurve => {
            flip(&mut app.settings.auto_curve);
            app.keep_rules();
        }
        C::ViewFront => view::side(app, [0.0, 0.0]),
        C::ViewBack => view::side(app, [0.0, 180.0]),
        C::ViewLeft => view::side(app, [0.0, -90.0]),
        C::ViewRight => view::side(app, [0.0, 90.0]),
        C::ViewTop => view::side(app, [90.0, 0.0]),
        C::ViewBottom => view::side(app, [-90.0, 0.0]),
        // У сцены цифра 0 — тоже вид снизу.
        C::ViewCamera if app.is_legacy() && app.studio.target == Target::Stage => view::side(app, [-90.0, 0.0]),
        C::ViewCamera => app.studio.project.seek_stage(app.studio.frame()),
        C::LoadModel => {
            if let Some(path) = app.pick("model", t!("загрузить модель"), MODELS) {
                app.load(&path, false, ctx);
            }
        }
        C::LoadAccessory => {
            if let Some(path) = app.pick("accessory", t!("загрузить аксессуар"), &[ACCESSORIES, MODELS].concat()) {
                app.load(&path, true, ctx);
                app.camera_after_load = true;
            } else {
                app.studio.touch_row(Channel::Camera);
            }
        }
        C::DeleteModel | C::DeleteAccessory if legacy => app.ask_to_delete(command == C::DeleteModel),
        C::DeleteModel => app.dialogs.push(Dialog::Delete(true)),
        C::DeleteAccessory if app.studio.accessory.is_none() => {}
        C::DeleteAccessory => app.dialogs.push(Dialog::Delete(false)),
        C::OutsideParent => app.dialogs.push(Dialog::outside(app)),
        C::Stretch => app.dialogs.push(Dialog::stretch(app)),
        C::LegacyView | C::ModernView => {
            // Отпущенные у сцены кнопки и пустая строка кривых — порядки MMD, новый вид их не знает.
            if legacy && stage {
                app.view.tool = Tool::Select;
            }
            if app.curves.row == crate::curve::NO_ROW {
                app.curves.row = 3;
            }
            app.settings.look = if command == C::LegacyView { Look::Legacy } else { Look::Modern };
            crate::theme::apply(ctx, &app.settings);
        }
        C::Colors => {
            if let Some(path) = app.pick("colors", t!("цвета из color.txt"), &["txt"]) {
                match crate::colors::Colors::read(&path) {
                    Ok(colors) => app.settings.colors = colors,
                    Err(e) => app.fail(e),
                }
            }
        }
        C::Settings => app.dialogs.push(Dialog::Settings),
    }
}
