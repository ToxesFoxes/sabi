//! Файлы: открытие, сохранение, импорт и экспорт, буфер обмена.

use std::sync::LazyLock;

use super::*;
use mmd_format::pmx::{VersionPolicy, WriteOptions};
use sabi_ui::native::Sign;

/// Запасная копия рядом с самой моделью.
fn beside(model: &Path) -> PathBuf {
    model.with_extension("autosave.pmx")
}

/// Папка данных PMX Editor: `_data` рядом с программой, а если там лежит `_data.path` и его первая строка
/// называет папку, то она.
pub(super) fn data_of(program: &Path) -> PathBuf {
    let text = std::fs::read(program.join("_data.path")).map(|bytes| csv::from_file_bytes(&bytes)).unwrap_or_default();
    let named = text.lines().next().map(str::trim).filter(|line| !line.is_empty()).map(|line| program.join(line));
    named.filter(|folder| folder.is_dir()).unwrap_or_else(|| program.join("_data"))
}

/// Папка toon из `_data/_toon.txt`: первая строка без «;». Короткий путь считается от папки программы.
fn named_toons(program: &Path) -> Option<PathBuf> {
    let text = csv::from_file_bytes(&std::fs::read(data_of(program).join("_toon.txt")).ok()?);
    let line = text.lines().map(str::trim).find(|line| !line.is_empty() && !line.starts_with(';'))?;
    Some(program.join(line)).filter(|folder| folder.is_dir())
}

/// Чего модель с версией 2.0 в заголовке лишится в файле.
fn lost_in_old(p: &Pmx) -> Vec<&'static str> {
    if p.header.version >= 2.05 {
        return Vec::new();
    }
    let found = p.v21_features();
    let lines = [
        (found.qdef_vertices, t!("Вес вершин: QDEF -> BDEF4")),
        (found.flip_morphs + found.impulse_morphs, t!("Морф : Удалить")),
        (found.extended_joints, t!("Joint : расширенный Joint -> обычный Joint (6DOF с пружиной)")),
        (found.soft_bodies, t!("SoftBody : Удалить")),
    ];
    lines.into_iter().filter(|(count, _)| *count > 0).map(|(_, line)| line).collect()
}

impl App {
    pub(super) fn dialog_here(&self) -> sabi_ui::files::FileDialog {
        let dialog = sabi_ui::files::FileDialog::new();
        match self.model.as_ref().map(OpenModel::base_dir) {
            Some(dir) => dialog.set_directory(dir),
            None => dialog,
        }
    }

    /// То же, но файл открытой модели в окне уже выбран, если он ещё есть.
    pub(super) fn dialog_at_file(&self) -> sabi_ui::files::FileDialog {
        let file = self.model.as_ref().and_then(OpenModel::file).filter(|f| f.is_file());
        let dialog = self.dialog_here();
        file.map_or(dialog.clone(), |f| dialog.set_file_name(file_name(f)))
    }

    pub(super) fn append_dialog(&mut self) {
        let dialog = self.dialog_here().add_filter(t!("Модели"), &mmd_format::MODEL_EXTENSIONS).add_filter(t!("Все файлы"), &["*"]);
        if let Some(path) = dialog.pick_file() {
            self.request_append(path);
        }
    }

    pub(super) fn export_dialog(&mut self, extension: &str) {
        let name =
            self.model.as_ref().and_then(|m| m.source.file_stem()).map_or_else(|| "model".to_owned(), |s| s.to_string_lossy().into_owned());
        let dialog = self.dialog_here().add_filter(extension.to_uppercase(), &[extension]).set_file_name(format!("{name}.{extension}"));
        if let Some(path) = dialog.save_file() {
            self.export(path);
        }
    }

    /// Записать модель в другом формате: OBJ, X или PMD — по расширению файла.
    pub fn export(&mut self, path: PathBuf) -> bool {
        let Some(model) = &self.model else { return false };
        let pmx = model.doc.pmx().clone();
        self.write_as(&pmx, &path, true)
    }

    /// Записать модель в файл; без `glow` окружение не становится свечением (это различают только файлы X).
    pub(super) fn write_as(&mut self, pmx: &Pmx, path: &Path, glow: bool) -> bool {
        let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let mut notes = Vec::new();
        let written = match extension.as_str() {
            // Прежний вид пишет числа как есть — так делал плагин старого редактора.
            "obj" if self.legacy() => {
                let library = path.with_extension("mtl");
                let Some([obj, mtl]) = mmd_format::obj_plain::write(pmx, &file_name(&library)) else {
                    self.alarm(t!("Нет вершины или материала."));
                    return false;
                };
                std::fs::write(library, mtl).and_then(|()| std::fs::write(path, obj)).map_err(|e| e.to_string())
            }
            "obj" => {
                let library = path.with_extension("mtl");
                let (obj, mtl) = mmd_format::obj::write(pmx, &file_name(&library));
                std::fs::write(path, obj).and_then(|()| std::fs::write(library, mtl)).map_err(|e| e.to_string())
            }
            "x" => {
                let mut dark = pmx.clone();
                if !glow {
                    dark.materials.iter_mut().for_each(|m| m.ambient = [0.0; 3]);
                }
                let bytes = mmd_format::xfile::write(&dark, if self.legacy() { 1.0 } else { 1.0 / mmd_format::xfile::ACCESSORY_SCALE });
                std::fs::write(path, bytes).map_err(|e| e.to_string())
            }
            "pmd" => mmd_format::pmd::from_pmx(pmx).and_then(|(pmd, lost)| {
                notes = lost;
                std::fs::write(path, pmd.to_bytes()).map_err(|e| e.to_string())
            }),
            "pmx" => pmx.save(path).map_err(|e| e.to_string()),
            other => Err(t!("неизвестный формат «{}»", other)),
        };
        let done = self.tell_written(path, written);
        // Старый редактор о потерях молчал.
        if done && !notes.is_empty() && !self.legacy() {
            notes.insert(0, t!("В этот формат поместилось не всё:").to_owned());
            self.clean_report = Some((file_name(path), notes, false));
        }
        done
    }

    /// Сказать, чем кончилась запись в файл.
    fn tell_written(&mut self, path: &Path, written: Result<(), String>) -> bool {
        match written {
            Ok(()) => {
                self.error = None;
                self.say(t!("Записано: {}", file_name(path)));
                true
            }
            Err(e) => {
                self.error = Some(format!("{}: {e}", file_name(path)));
                false
            }
        }
    }

    pub(super) fn transfer_dialog(&mut self) {
        if let Some(path) = self.dialog_here().add_filter(t!("Модели"), &mmd_format::MODEL_EXTENSIONS).pick_file() {
            self.transfer_weights(&path, 2.0);
        }
    }

    /// Перенести на выбранные вершины веса с поверхности другой модели, не дальше `reach`.
    pub fn transfer_weights(&mut self, path: &Path, reach: f32) {
        let source = match mmd_format::open_model(path) {
            Ok(opened) => opened.pmx,
            Err(e) => {
                self.error = Some(format!("{}: {e}", file_name(path)));
                return;
            }
        };
        let chosen = self.selected_vertices();
        let moved = |p: &mut Pmx| pmx_doc::transfer::weights_from(p, &chosen, &source, reach);
        let Some(done) = self.edit("Перенести веса", Sections::VERTICES, moved) else { return };
        self.say(t!("Перенесено вершин: {}, далеко от поверхности: {}, без части костей: {}", done.vertices, done.far, done.missing_bones));
    }

    pub(super) fn difference_dialog(&mut self) {
        let Some(path) = self.dialog_here().add_filter(t!("Модели"), &mmd_format::MODEL_EXTENSIONS).pick_file() else { return };
        let other = match mmd_format::open_model(&path) {
            Ok(opened) => opened.pmx,
            Err(e) => {
                self.error = Some(format!("{}: {e}", file_name(&path)));
                return;
            }
        };
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        match self.edit("Морф из другой модели", Sections::MORPHS, |p| {
            pmx_doc::morphs::combine::from_difference(p, &other, &name)
        }) {
            Some(Ok(morph)) => {
                self.select(List::Morphs, Some(morph));
                self.go_to(Tab::Morphs);
            }
            Some(Err(problem)) => self.error = Some(problem),
            None => {}
        }
    }

    /// Запасная копия несохранённой модели раз в несколько минут.
    pub(super) fn autosave(&mut self) {
        let every = Duration::from_secs(u64::from(self.settings.autosave_minutes) * 60);
        if every.is_zero() || self.settings_path.is_none() || self.autosaved_at.elapsed() < every {
            return;
        }
        self.autosaved_at = Instant::now();
        self.write_spare_copy();
    }

    /// Записать запасную копию сейчас, если с прошлого раза что-то изменилось.
    pub fn write_spare_copy(&mut self) {
        let Some(model) = self.model.as_ref().filter(|m| m.doc.is_dirty() && m.doc.revision() != self.autosaved_revision) else { return };
        // Прежний вид рядом с моделью ничего своего не кладёт: её копия лежит в папке настроек.
        let own = model.doc.path().and_then(|p| if self.legacy() { self.spare_copy_of(p) } else { Some(beside(p)) });
        let Some(path) = own.or_else(|| self.spare_copy_path()) else { return };
        self.autosaved_revision = model.doc.revision();
        // Запись идёт в отдельном потоке: у тяжёлой модели она заметна.
        let pmx = model.doc.pmx().clone();
        let target = path.clone();
        self.spare_copy = Some((
            path,
            Some(std::thread::spawn(move || {
                let _ = target.parent().map(std::fs::create_dir_all);
                drop(pmx.save_with(target, &WriteOptions::ENOUGH));
            })),
        ));
    }

    /// Запасная копия этой модели в папке настроек.
    fn spare_copy_of(&self, model: &Path) -> Option<PathBuf> {
        let name = format!("{}.autosave.pmx", pmx_doc::points::name_of(model));
        Some(self.settings_path.as_ref()?.parent()?.join("spare").join(name))
    }

    /// Где лежит запасная копия модели, которую ещё ни разу не сохраняли.
    pub(super) fn spare_copy_path(&self) -> Option<PathBuf> {
        Some(self.settings_path.as_ref()?.parent()?.join("new-model.autosave.pmx"))
    }

    /// Убрать запасную копию, записанную этой программой: правки уже сохранены или от них отказались.
    pub(super) fn drop_spare_copy(&mut self) {
        let Some((path, job)) = self.spare_copy.take() else { return };
        if let Some(job) = job {
            let _ = job.join();
        }
        let _ = std::fs::remove_file(path);
    }

    /// После сбоя рядом с моделью или в папке настроек остаётся копия новее её самой: предложить вернуть правки.
    fn look_for_spare_copy(&mut self) {
        let modified = crate::thumbs::modified;
        self.recovery = self.document().and_then(|d| d.path()).and_then(|path| {
            let opened = modified(path)?;
            let copies = [Some(beside(path)), self.spare_copy_of(path)].into_iter().flatten();
            let newer = copies.filter_map(|copy| Some((modified(&copy)?, copy))).filter(|(at, _)| *at > opened);
            newer.max_by_key(|(at, _)| *at).map(|(_, copy)| copy)
        });
    }

    /// Вернуть правки из запасной копии. Это обычный шаг истории: его можно отменить.
    pub fn restore_spare_copy(&mut self) {
        let Some(path) = self.recovery.take() else { return };
        match mmd_format::open_model(&path) {
            Ok(copy) => {
                self.edit("Вернуть запасную копию", Sections::ALL, |pmx| *pmx = copy.pmx);
                self.spare_copy = Some((path, None));
                self.say(t!("Правки из запасной копии возвращены: проверьте модель и сохраните её"));
            }
            Err(e) => self.error = Some(format!("{}: {}", file_name(&path), crate::i18n::dynamic(&e.to_string()))),
        }
    }

    /// Вернуть правки из найденной копии или удалить её.
    fn answer_recovery(&mut self, restore: bool) {
        if restore {
            return self.restore_spare_copy();
        }
        self.spare_copy = self.recovery.take().map(|path| (path, None));
        self.drop_spare_copy();
    }

    /// Вопрос о запасной копии и выбор модели из архива.
    pub(super) fn opening_ui(&mut self, ctx: &egui::Context) {
        let window =
            |title| crate::pane::Window::new(title).collapsible(false).resizable(false).default_pos([460.0, 90.0]).default_width(420.0);
        if self.recovery.is_some() && self.legacy() {
            // В прежнем виде это такой же вопрос, как остальные. Пока на него не ответили, копия цела.
            if self.messages.is_empty() {
                let question = t!(
                    "Есть запасная копия этой модели новее файла: похоже, в прошлый раз правки не успели сохранить. Вернуть их?\n※ После ответа «Нет» копия будет удалена."
                );
                let asked = self.recovery.take();
                self.choose(question, move |a, yes| {
                    a.recovery = asked;
                    a.answer_recovery(yes);
                });
            }
        } else if self.recovery.is_some() {
            let (mut open, mut restore, mut remove) = (true, false, false);
            window(t!("Есть запасная копия")).open(&mut open).show(ctx, |ui| {
                ui.label(t!("Рядом с моделью лежит запасная копия новее неё: похоже, в прошлый раз правки не успели сохранить."));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    restore = ui.button(t!("Вернуть правки")).clicked();
                    remove = ui.button(t!("Удалить копию")).clicked();
                });
            });
            if restore || remove {
                self.answer_recovery(restore);
            } else if !open {
                self.recovery = None;
            }
        }
        if !self.choice.is_empty() {
            let (mut open, mut chosen) = (true, None);
            window(t!("Какую модель открыть?")).open(&mut open).show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for path in &self.choice {
                        if ui.button(file_name(path)).on_hover_text(path.display().to_string()).clicked() {
                            chosen = Some(path.clone());
                        }
                    }
                });
            });
            if chosen.is_some() || !open {
                self.choice.clear();
            }
            if let Some(path) = chosen {
                self.request(Pending::Open(path), ctx);
            }
        }
    }

    pub fn is_loading(&self) -> bool {
        self.loading.is_some()
    }

    pub(super) fn is_dirty(&self) -> bool {
        self.model.as_ref().is_some_and(|m| m.doc.is_dirty())
    }

    pub(super) fn prepare_options(&self) -> PrepareOptions {
        PrepareOptions { shared_toon_dir: self.toon_folder(), max_texture_size: self.gpu.device.limits().max_texture_dimension_2d }
    }

    /// Папка со стандартными toon-текстурами: из настроек, иначе рядом с программой.
    /// В настройках можно указать и папку самой MMD: там они лежат в `Data`.
    /// Прежний вид сначала смотрит туда, куда указывает `_data/_toon.txt`, как PMX Editor.
    fn toon_folder(&self) -> Option<PathBuf> {
        static NAMED: LazyLock<Option<PathBuf>> = LazyLock::new(|| std::env::current_exe().ok().and_then(|exe| named_toons(exe.parent()?)));
        if let (true, Some(folder)) = (self.legacy(), &*NAMED) {
            return Some(folder.clone());
        }
        let chosen = self.settings.toon_folder.as_ref().map(|folder| {
            let inner = folder.join("Data");
            if inner.join("toon01.bmp").is_file() { inner } else { folder.clone() }
        });
        chosen.or_else(|| self.shared_toon_dir.clone())
    }

    /// Записать, что файл открывают: и в журнал, и в список для архива.
    pub(super) fn touch(&mut self, path: &Path) {
        sabi_ui::crash::note(format!("открыть {}", path.display()));
        self.desk.opened(path);
    }

    /// Начать загрузку модели в фоне. Несохранённые изменения не проверяются.
    pub fn open(&mut self, path: PathBuf, ctx: &egui::Context) {
        self.error = None;
        // Старый редактор сначала спрашивал плагины, какое бы ни было расширение.
        if self.legacy() && !self.plugins_for("import", &path).is_empty() {
            return self.open_by_plugin(path);
        }
        // Служебному снимку отвечать некому.
        if self.legacy() && self.screenshot.is_none() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("x")) {
            return self.ask_size(path);
        }
        self.start_loading(path, None, ctx);
    }

    /// Читать файл в фоне; `size` — размер, который выбрали для .x.
    pub(super) fn start_loading(&mut self, path: PathBuf, size: Option<loader::Size>, ctx: &egui::Context) {
        self.touch(&path);
        self.loading = Some(loader::start(path, self.prepare_options(), self.legacy(), size, ctx.clone()));
    }

    /// Выполнить действие, предварительно спросив про несохранённые изменения.
    pub(super) fn request(&mut self, action: Pending, ctx: &egui::Context) {
        if self.is_dirty() {
            self.pending = Some(action);
        } else {
            self.perform(action, ctx);
        }
    }

    pub(super) fn perform(&mut self, action: Pending, ctx: &egui::Context) {
        match action {
            Pending::New => self.new_model(),
            Pending::Update => self.finish_update(ctx),
            Pending::Open(path) => self.open(path, ctx),
            Pending::OldImport { module, class, file } => self.old_import(&module, &class, &file),
            Pending::OpenDialog => {
                let dialog = if self.legacy() { self.dialog_at_file() } else { sabi_ui::files::FileDialog::new() };
                // Прочее, что программа умеет открывать, в прежнем виде берут из «Все файлы».
                let mut dialog = if self.legacy() {
                    dialog.add_filter(t!("Файлы моделей (*.pmx;*.pmd;*.x)"), &["pmx", "pmd", "x"]).add_filter(t!("Все файлы (*.*)"), &["*"])
                } else {
                    dialog
                        .add_filter(t!("Модели"), &["pmx", "pmd", "x", "obj", "fbx", "glb", "gltf", "vrm", "zip"])
                        .add_filter(t!("Все файлы"), &["*"])
                };
                if let Some(dir) = self.document().and_then(|d| d.path()).and_then(Path::parent) {
                    dialog = dialog.set_directory(dir);
                }
                if let Some(path) = dialog.pick_file() {
                    self.open(path, ctx);
                }
            }
            Pending::Close => {
                self.close_allowed = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// Сохранить в прежний файл; если его нет — спросить, куда.
    pub(super) fn save(&mut self) -> bool {
        match self.document().map(|d| d.path().is_some()) {
            // Старый редактор первый раз за запуск всегда спрашивает, куда писать.
            Some(true) if self.legacy() && !self.saved_once && !self.settings.one_window => self.save_as_dialog(),
            Some(true) if self.legacy() && !self.document().and_then(|d| d.path()).is_some_and(is_pmx) => self.save_as_dialog(),
            Some(true) => self.save_here(),
            Some(false) => self.save_as_dialog(),
            None => false,
        }
    }

    pub(super) fn save_as_dialog(&mut self) -> bool {
        let Some(model) = &self.model else { return false };
        let dialog = sabi_ui::files::FileDialog::new();
        let mut dialog = if self.legacy() {
            dialog.add_filter(t!("Файлы моделей (*.pmx)"), &["pmx"]).add_filter(t!("Все файлы (*.*)"), &["*"])
        } else {
            dialog.add_filter(t!("Модели PMX"), &["pmx"])
        };
        // Модель, переведённую из PMD, предлагается сохранить рядом под тем же именем, но как .pmx.
        let suggested = model.doc.path().map_or_else(|| model.source.with_extension("pmx"), Path::to_owned);
        if let Some(dir) = suggested.parent() {
            dialog = dialog.set_directory(dir);
        }
        // У новой модели имени ещё нет, и старый редактор его не придумывал.
        if !self.legacy() || model.file().is_some() {
            dialog = dialog.set_file_name(file_name(&suggested));
        }
        match dialog.save_file() {
            Some(path) => self.save_chosen(path),
            None => false,
        }
    }

    /// Сохранить в файл, который выбрали в окне. О чужом расширении старый редактор переспрашивал.
    pub fn save_chosen(&mut self, path: PathBuf) -> bool {
        if !self.legacy() || is_pmx(&path) {
            return self.save_as(path);
        }
        self.choose(t!("Расширение файла — не .pmx. Всё равно сохранить?"), move |app, yes| {
            if yes {
                app.save_as(path);
            }
        });
        false
    }

    /// Сохранить в указанный файл.
    pub fn save_as(&mut self, path: PathBuf) -> bool {
        self.fit_format();
        let losses = self.losses();
        if losses.is_empty() {
            return self.finish_save(path, VersionPolicy::Keep);
        }
        self.ask_losses(&losses, move |app, policy| {
            if let (VersionPolicy::Enough, Some(model)) = (policy, &mut app.model) {
                let count = model.doc.pmx().header.additional_uv_count;
                model.doc.set_format(2.1, count);
            }
            app.finish_save(path, policy);
        });
        false
    }

    /// Старый редактор переспрашивал, прежде чем потерять то, чего в 2.0 нет. При отказе он писал 2.1.
    fn ask_losses(&mut self, losses: &[&str], then: impl FnOnce(&mut App, VersionPolicy) + 'static) {
        let question = format!("{}\n\n{}", t!("При сохранении в PMX 2.0 будет заменено следующее. Продолжить?"), losses.join("\n"));
        self.choose_as(t!("Предупреждение"), question, move |app, yes| {
            if !yes {
                app.tell_as(t!("Подтверждение"), Sign::None, t!("Модель будет сохранена как PMX 2.1."));
            }
            then(app, if yes { VersionPolicy::Flat } else { VersionPolicy::Enough });
        });
    }

    /// Экспорт в .pmx прежнего вида: версия, число UV и вопрос о потерях — как при сохранении. Сама модель
    /// своего заголовка не меняет.
    pub(super) fn export_pmx(&mut self, mut p: Pmx, path: PathBuf) {
        (p.header.version, p.header.additional_uv_count) = self.wanted_format(&p);
        let losses = lost_in_old(&p);
        if losses.is_empty() {
            self.write_as(&p, &path, true);
            return;
        }
        self.ask_losses(&losses, move |app, policy| {
            if policy == VersionPolicy::Enough {
                p.header.version = 2.1;
            }
            let written = p.save_with(&path, &WriteOptions { version: policy, ..Default::default() });
            app.tell_written(&path, written.map_err(|e| e.to_string()));
        });
    }

    /// Сохранить в файл документа.
    fn save_here(&mut self) -> bool {
        let Some(path) = self.document().and_then(|d| d.path()).map(Path::to_owned) else { return false };
        self.save_as(path)
    }

    /// Чего модель лишится в файле 2.0 — строками вопроса.
    fn losses(&self) -> Vec<&'static str> {
        self.document().map(Document::pmx).filter(|_| self.legacy()).map(lost_in_old).unwrap_or_default()
    }

    fn finish_save(&mut self, path: PathBuf, version: VersionPolicy) -> bool {
        let Some(model) = &mut self.model else { return false };
        match model.doc.save_with(path, &WriteOptions { version, ..Default::default() }) {
            Ok(()) => {
                self.error = None;
                self.recovery = None;
                self.saved_once = true;
                let name = model.doc.path().map(file_name).unwrap_or_default();
                self.notice = Some((t!("Сохранено: {}", name), Instant::now()));
                self.drop_spare_copy();
                self.point_saved();
                self.keep_anchors();
                true
            }
            Err(e) => {
                let text =
                    if self.legacy() { t!("Не удалось сохранить\n{}", e) } else { t!("Не сохранено: {}", e) };
                self.error = Some(text);
                false
            }
        }
    }

    /// Есть ли на текущей вкладке выбранные строки, которые можно скопировать.
    pub(super) fn can_copy_rows(&self) -> bool {
        let Some(model) = &self.model else { return false };
        match self.tab.list() {
            Some(List::Textures) => false,
            Some(list) => model.selection.get(list).len() > 0,
            None if self.legacy() && self.tab == Tab::Vertices => self.form.vertices.len() > 0,
            None => matches!(self.tab, Tab::Vertices | Tab::Faces) && model.vertex_selection.contains(&true),
        }
    }

    /// Выбранные строки текущей вкладки текстом CSV — тем же, каким их копирует
    /// оригинальный редактор. `None`, если копировать нечего.
    pub fn copy_rows(&self) -> Option<String> {
        if !self.can_copy_rows() {
            return None;
        }
        let model = self.model.as_ref()?;
        let pmx = model.doc.pmx();
        let text = match self.tab.list() {
            Some(List::Materials) if self.legacy() && self.faces_in_csv => csv::materials_with_faces(pmx, &model.selection.material.all()),
            Some(list) => csv::rows(pmx, list, &model.selection.get(list).all()),
            // В прежнем виде выбор в списке вершин живёт отдельно от выбора в 3D-окне.
            None if self.legacy() && self.tab == Tab::Vertices => csv::vertices(pmx, &self.form.vertices.all()),
            None => csv::vertices(pmx, &model.selected_vertices()),
        };
        (!text.is_empty()).then_some(text)
    }

    /// Вставить строки CSV в список текущей вкладки: объект с именем, которое в
    /// списке уже есть, заменяет прежний, новые встают в конец.
    pub fn paste_rows(&mut self, text: &str) {
        if self.tab == Tab::Vertices {
            let classic = self.legacy();
            let report = self.edit("Вставить вершины", Sections::VERTICES, |p| csv::paste_vertices(p, text, classic));
            if let Some(report) = report {
                self.say(t!("Вставка: {}", report));
                self.choose_last_row();
            }
            return;
        }
        let paste = self.csv_rules();
        let (Some(list), Some(model)) = (self.tab.list(), &mut self.model) else { return };
        let report = model.doc.edit("Вставить из буфера", csv::sections(Some(list)), |p| paste(p, text, Some(list)));
        if !report.touched(list).is_empty() {
            model.selection.of(list).set_many(report.touched(list).iter().copied(), None);
            self.filter.clear();
            self.reveal = true;
        }
        self.notice = Some((t!("Вставка: {}", report), Instant::now()));
        self.choose_last_row();
    }

    /// По каким правилам текст CSV применяется к модели.
    fn csv_rules(&self) -> fn(&mut Pmx, &str, Option<List>) -> csv::Pasted {
        if self.legacy() { csv::paste_classic } else { csv::paste }
    }

    /// После вставки строк старый редактор выбирал последнюю строку списка, что бы ни вставили.
    fn choose_last_row(&mut self) {
        if !self.legacy() {
            return;
        }
        let Some(model) = &mut self.model else { return };
        if let Some(list) = self.tab.list() {
            let last = list.len(model.doc.pmx()).checked_sub(1);
            model.selection.of(list).set(last);
        } else {
            let last = model.doc.pmx().vertices.len().checked_sub(1);
            self.form.vertices.set(last);
            model.remember_selection();
            model.select_vertices(last, SelectMode::Replace);
        }
        self.reveal = true;
    }

    /// Записать всю модель в файл CSV.
    pub fn export_csv(&mut self, path: PathBuf) -> bool {
        let Some(model) = &self.model else { return false };
        let pmx = model.doc.pmx();
        match std::fs::write(&path, csv::to_file_bytes(&csv::model(pmx))) {
            Ok(()) => {
                self.notice = Some((t!("Модель записана в {}", file_name(&path)), Instant::now()));
                true
            }
            Err(e) => {
                let text = if self.legacy() {
                    t!("Не удалось сохранить.\n{}", e)
                } else {
                    t!("не удалось записать CSV: {}", e)
                };
                self.error = Some(text);
                false
            }
        }
    }

    /// Применить файлы CSV, показав окошко, что программа занята.
    pub(super) fn load_csv(&mut self, paths: Vec<PathBuf>) {
        self.busily(t!("Выполняется"), move |app| app.import_tables(paths));
    }

    /// Применить файл CSV к открытой модели: одноимённое заменяется, новое добавляется.
    pub fn import_csv(&mut self, path: PathBuf) {
        self.import_tables(vec![path]);
    }

    /// Применить несколько файлов CSV подряд — одним шагом истории.
    pub(super) fn import_tables(&mut self, paths: Vec<PathBuf>) {
        let (paste, legacy) = (self.csv_rules(), self.legacy());
        let Some(model) = &mut self.model else {
            self.error = Some(t!("Чтобы импортировать CSV, сначала откройте или создайте модель").to_owned());
            return;
        };
        self.error = None;
        let mut texts = Vec::new();
        for path in paths {
            match std::fs::read(&path) {
                Ok(bytes) => texts.push((file_name(&path), csv::from_file_bytes(&bytes))),
                Err(e) => {
                    // О чтении старый редактор говорил теми же словами, что и о записи.
                    let text = t!("{}: не удалось прочитать файл: {}", file_name(&path), e);
                    self.error = Some(if legacy { t!("Не удалось сохранить.\n{}", text) } else { text });
                }
            }
        }
        if texts.is_empty() {
            return;
        }
        let said: Vec<String> = model.doc.edit("Импорт из CSV", Sections::ALL, |p| {
            texts.iter().map(|(name, text)| t!("Импорт {}: {}", name, paste(p, text, None))).collect()
        });
        self.notice = Some((said.join("; "), Instant::now()));
    }

    /// Вся модель текстом CSV — в буфер обмена.
    pub(super) fn copy_model_csv(&mut self, ctx: &egui::Context) {
        if let Some(document) = self.document() {
            ctx.copy_text(csv::model(document.pmx()));
        }
    }

    /// CSV из буфера обмена — во все списки модели. `false` — вставляли не для этого.
    pub(super) fn model_from(&mut self, text: &str) -> bool {
        if !self.classic.takes_model() {
            return false;
        }
        let paste = self.csv_rules();
        if let Some(report) = self.edit("Вставить из буфера", Sections::ALL, |p| paste(p, text, None)) {
            self.say(t!("Вставка: {}", report));
        }
        true
    }

    pub(super) fn csv_dialog(&self) -> sabi_ui::files::FileDialog {
        let dialog = sabi_ui::files::FileDialog::new();
        let dialog = if self.legacy() {
            dialog.add_filter(t!("Файлы csv (*.csv)"), &["csv"]).add_filter(t!("Все файлы (*.*)"), &["*"])
        } else {
            dialog.add_filter(t!("Текст CSV"), &["csv"])
        };
        match self.model.as_ref().map(OpenModel::base_dir) {
            Some(dir) => dialog.set_directory(dir),
            None => dialog,
        }
    }

    /// Куда записать CSV. Имени файла старый редактор не предлагал.
    pub(super) fn save_csv_dialog(&self, name: &str) -> Option<PathBuf> {
        let dialog = self.csv_dialog();
        if self.legacy() { dialog.save_file() } else { dialog.set_file_name(name).save_file() }
    }

    /// Забрать результат фоновой загрузки, если он готов.
    pub(super) fn poll_loading(&mut self) {
        let Some(loading) = &self.loading else { return };
        let outcome = match loading.result.try_recv() {
            Ok(outcome) => outcome,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(t!("загрузка прервалась из-за внутренней ошибки").to_owned()),
        };
        let path = self.loading.take().map(|l| l.path).unwrap_or_default();
        match outcome {
            Ok(Outcome::Model(loaded)) => {
                let readme = form::readme::named(&loaded.pmx, &loaded.path);
                self.install(*loaded);
                self.show_readme(readme);
                self.look_for_spare_copy();
                // Возвращённая новая модель: после её сохранения копия больше не нужна.
                if self.spare_copy_path().is_some_and(|copy| copy == path) {
                    self.spare_copy = Some((path, None));
                }
            }
            Ok(Outcome::Choice(models)) => self.choice = models,
            Err(message) => {
                let text = format!("{}: {}", file_name(&path), crate::i18n::dynamic(&message));
                let message = if self.legacy() { t!("Не удалось открыть файл.\n{}", text) } else { text };
                let Some(part) = crate::loader::read_part(&path).filter(|_| self.legacy()) else { return self.error = Some(message) };
                self.ask_broken(move |a, yes| if yes { a.install_file(part, path) } else { a.error = Some(message) });
            }
        }
    }

    /// Файл повреждён: открыть ли то, что из него прочиталось.
    pub(super) fn ask_broken(&mut self, then: impl FnOnce(&mut App, bool) + 'static) {
        self.choose(t!("Произошла ошибка при загрузке. Игнорировать?"), then);
    }

    pub(super) fn install(&mut self, loaded: Loaded) {
        if !loaded.fresh {
            self.settings.remember(&loaded.path);
            self.store_settings();
        }
        let Loaded { path, pmx, prepared, read_warnings, source_format, fresh, issues, elapsed } = loaded;
        self.part_anchors();
        self.bridge.forget_model();
        self.desk.forget();
        self.forget_object();
        self.form.guide.forget();
        self.form.forget_limits();
        // Старый редактор искал эффект рядом с моделью при каждом открытии.
        if self.legacy() || self.model.as_ref().is_none_or(|m| m.source != path) {
            self.pick_effects((!fresh).then_some(&path));
        }
        self.effects.forget_textures();
        let gpu = self.renderer.upload(&self.gpu.device, &self.gpu.queue, &prepared);
        let vertex_count = pmx.vertices.len();
        self.model = Some(OpenModel {
            hidden: vec![false; pmx.materials.len()],
            hidden_names: self.legacy().then(|| material_names(&pmx)),
            material_clip: None,
            kept: Default::default(),
            doc: Document::new(pmx, (source_format == ModelFormat::Pmx && !fresh).then(|| path.clone())),
            source: path,
            source_format,
            fresh,
            gpu,
            issues,
            checked_revision: 0,
            read_notes: read_warnings,
            texture_notes: prepared.problems,
            selection: Selection::default(),
            vertex_selection: vec![false; vertex_count],
            selection_version: 0,
            morph_weights: Vec::new(),
            morph_edit: false,
            highlighted: None,
            face_pick: None,
            faces_follow: true,
            faces_kept: None,
            old_drawn: None,
            past_selection: Vec::new(),
            sets: Vec::new(),
            masked: vec![false; vertex_count],
            mask_version: 0,
            mask_shown: 0,
            faces_serial: 0,
            wire: None,
            wire_shown: false,
            load_time: elapsed,
            serial: self.next_serial(),
        });
        // Галочку «Материал» у мягких тел старый редактор снимал с каждой новой моделью, и видно было всё.
        if self.legacy() && std::mem::take(&mut self.form.soft.only) {
            self.switch_materials(false);
        }
        self.carry_mask();
        self.transform = None;
        // Старый редактор не подгонял камеру под модель, а ставил её в исходное положение.
        // Новую модель он показывал оттуда, откуда смотрели.
        self.frame_model = !self.legacy();
        if self.legacy() && !fresh && self.player.is_none() {
            self.camera_home();
        }
        self.old.handle.at = None;
        self.frames_with_model = 0;
        self.filter.clear();
        // Сообщение о прежней модели к новой не относится.
        self.notice = None;
        self.motion = None;
        self.saved_once = false;
        if self.legacy() {
            self.tab = Tab::Info;
        }
        self.recovery = None;
        self.spare_copy = None;
        // Движение относится к прежней модели.
        self.playback = None;
        self.pose_history = Default::default();
        self.begin_timeline();
        let beside = self.model.as_ref().filter(|m| !m.fresh).map(|m| m.source.clone());
        self.meet_anchors(beside.as_deref());
        self.forget_jump();
        if !fresh {
            self.archive_opened();
        }
    }

    pub(super) fn copy_rows_to_clipboard(&mut self, ctx: &egui::Context) {
        if let Some(text) = self.copy_rows() {
            let rows = text.lines().filter(|line| !line.starts_with(';')).count();
            ctx.copy_text(text);
            self.notice = Some((t!("Скопировано строк CSV: {}", rows), Instant::now()));
        }
    }

    /// Создать пустую модель вместо открытой. На диске её нет, пока её не сохранят.
    pub fn new_model(&mut self) {
        let mut blank = if self.legacy() { merge::cleared() } else { merge::blank() };
        if self.legacy() && crate::i18n::is_russian() {
            // Так кость новой модели зовётся в русском PMX Editor.
            blank.bones[0].name = "Центр".to_owned();
        }
        self.install_new(blank, PathBuf::from(t!("Новая модель.pmx")));
    }

    /// Показать модель, которой ещё нет на диске. Её текстуры ищутся рядом с `path`.
    pub(super) fn install_new(&mut self, pmx: Pmx, path: PathBuf) {
        self.install_read(pmx, path, ModelFormat::Pmx, true);
    }

    /// Показать модель, уже прочитанную из файла `path`, так же как её открыли бы из меню.
    pub(super) fn install_file(&mut self, pmx: Pmx, path: PathBuf) {
        let format = crate::loader::format_of(&path);
        self.install_read(pmx, path, format, false);
        self.look_for_spare_copy();
    }

    fn install_read(&mut self, pmx: Pmx, path: PathBuf, source_format: ModelFormat, fresh: bool) {
        let started = Instant::now();
        let folder = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let prepared = pmx_render::prepare(&pmx, folder, &self.prepare_options());
        let issues = pmx::check(&pmx);
        self.loading = None;
        self.error = None;
        self.install(Loaded { path, pmx, prepared, read_warnings: Vec::new(), source_format, fresh, issues, elapsed: started.elapsed() });
    }

    /// Прочитать вторую модель и показать окно её добавления в открытую.
    pub fn request_append(&mut self, path: PathBuf) {
        if self.model.is_none() {
            return;
        }
        match self.append.stage(&path) {
            Ok(()) => self.error = None,
            Err(problem) => self.error = Some(problem),
        }
    }

    /// Вопрос о несохранённых изменениях перед открытием другой модели или выходом.
    pub(super) fn unsaved_dialog(&mut self, ctx: &egui::Context) {
        if self.pending.is_none() {
            return;
        }
        if self.legacy() {
            let Some(action) = self.pending.take() else { return };
            // Крестик, нажатый ещё раз, второго вопроса не задаёт.
            if self.messages.is_empty() {
                // Старый редактор спрашивал об одном и том же разными словами.
                let question = match action {
                    Pending::Open(_) | Pending::OpenDialog => t!("Есть несохранённые изменения, продолжить?"),
                    Pending::OldImport { .. } => t!("Несохранённые изменения будут потеряны. Продолжить?"),
                    Pending::New | Pending::Close | Pending::Update => t!("Все несохранённые изменения будут потеряны. Продолжить?"),
                };
                self.agree(question, move |a, ctx| {
                    a.keep_point(pmx_doc::points::Kind::Discarded, None);
                    if a.spare_copy.as_ref().is_some_and(|(_, job)| job.is_some()) {
                        a.drop_spare_copy();
                    }
                    a.perform(action, ctx);
                });
            }
            return;
        }
        let name = self.model.as_ref().map(OpenModel::display_name).unwrap_or_default();
        #[derive(PartialEq)]
        enum Answer {
            Save,
            Discard,
            Cancel,
        }
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique("несохранённые изменения")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(t!("Сохранить изменения?"));
            ui.add_space(6.0);
            ui.label(t!("В модели «{}» есть несохранённые изменения.", name));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button(t!("Сохранить")).clicked() {
                    answer = Some(Answer::Save);
                }
                if ui.button(t!("Не сохранять")).clicked() {
                    answer = Some(Answer::Discard);
                }
                if ui.button(t!("Отмена")).clicked() {
                    answer = Some(Answer::Cancel);
                }
            });
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(Answer::Cancel);
        }
        let Some(answer) = answer else { return };
        let Some(action) = self.pending.take() else { return };
        if answer == Answer::Discard {
            self.keep_point(pmx_doc::points::Kind::Discarded, None);
        }
        // Копия, оставшаяся с прошлого раза, при отказе не пропадает: стирается только записанная сейчас.
        if answer == Answer::Discard && self.spare_copy.as_ref().is_some_and(|(_, job)| job.is_some()) {
            self.drop_spare_copy();
        }
        // Если сохранить не удалось, действие отменяется: терять правки нельзя.
        if answer == Answer::Discard || (answer == Answer::Save && self.save()) {
            self.perform(action, ctx);
        }
    }

    /// Служебный режим: снять окно после того, как модель показана, и выйти.
    pub(super) fn screenshot_step(&mut self, ctx: &egui::Context) {
        if self.screenshot.is_none() {
            return;
        }
        if let Some(error) = &self.error {
            eprintln!("{error}");
            std::process::exit(1);
        }
        if self.frames_with_model < 3 {
            ctx.request_repaint();
            return;
        }
        let Some(path) = self.screenshot.take() else { return };
        let closer = ctx.clone();
        self.close_allowed = true;
        ctx.request_screenshot(move |image| {
            let [width, height] = image.resolution();
            let result = image::save_buffer(&path, image.as_raw(), width as u32, height as u32, image::ColorType::Rgba8);
            if let Err(e) = result {
                eprintln!("не удалось сохранить снимок: {e}");
            }
            closer.send_viewport_cmd(egui::ViewportCommand::Close);
        });
        ctx.request_repaint();
    }
}

/// Расширение `.pmx` в любом регистре.
fn is_pmx(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pmx"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_folder_can_be_named_by_a_file_beside_the_program() {
        let root = std::env::temp_dir().join(format!("sabi-data-{}", std::process::id()));
        let own = root.join("мои данные");
        std::fs::create_dir_all(&own).unwrap();
        let plain = data_of(&root);
        let named = ["  мои данные \r\nдругое", &own.display().to_string(), "нет такой", "", "\r\nмои данные"].map(|text| {
            std::fs::write(root.join("_data.path"), text).unwrap();
            data_of(&root)
        });
        std::fs::write(root.join("_data.path"), "мои данные").unwrap();
        std::fs::write(own.join("_toon.txt"), "мои данные").unwrap();
        let toons = named_toons(&root);
        std::fs::remove_dir_all(&root).unwrap();
        let usual = root.join("_data");
        assert_eq!((plain, named), (usual.clone(), [own.clone(), own.clone(), usual.clone(), usual.clone(), usual]));
        assert_eq!(toons, Some(own));
    }

    #[test]
    fn the_toon_folder_is_read_from_the_file_of_the_old_editor() {
        let root = std::env::temp_dir().join(format!("sabi-toon-{}", std::process::id()));
        let own = root.join("другая");
        std::fs::create_dir_all(root.join("_data").join("toon")).unwrap();
        std::fs::create_dir_all(&own).unwrap();
        let named = |text: &str| {
            std::fs::write(root.join("_data").join("_toon.txt"), text).unwrap();
            named_toons(&root)
        };
        let found = [
            named("; пояснение\r\n\r\n  _data\\toon \r\nдругая\r\n"),
            named(&own.display().to_string()),
            named("нет такой"),
            named("; пусто\r\n"),
        ];
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(found, [Some(root.join("_data\\toon")), Some(own), None, None]);
        assert_eq!(named_toons(&root), None);
    }
}
