//! «Загрузка внешних плагинов»: плагин старого редактора из любой папки, не только из `_plugin`.

use super::tool::widen;
use super::*;
use crate::app::bridge::OldPlugin;

pub(in crate::app) struct Launcher {
    shown: bool,
    /// Что в поле пути: его пишут руками или перетаскиванием, а выбор кнопкой «...» поля не меняет.
    path: String,
    /// Открытая библиотека.
    loaded: PathBuf,
    found: Vec<OldPlugin>,
    chosen: usize,
    /// Запускать сразу после загрузки; запускать и после подготовительной части.
    at_once: bool,
    go_on: bool,
    /// Новый вид плагинов: такой можно выгрузить и загрузить заново, не закрывая редактор.
    fresh: bool,
    /// Плагин загружен и его можно запустить.
    live: bool,
    /// Библиотека, которую загрузят, как только хозяин плагинов будет готов.
    waiting: Option<PathBuf>,
}

impl Default for Launcher {
    fn default() -> Self {
        let path = String::new();
        let found = Vec::new();
        let loaded = PathBuf::new();
        Self { shown: false, path, loaded, found, chosen: 0, at_once: false, go_on: true, fresh: false, live: false, waiting: None }
    }
}

/// Папка старого редактора, внутри которой лежит файл.
fn editor_of(path: &Path) -> Option<PathBuf> {
    path.ancestors().skip(1).find(|p| p.join("Lib").join("PEPlugin").join("PEPlugin.dll").is_file()).map(Path::to_owned)
}

impl App {
    pub(in crate::app) fn launcher_shown(&mut self) {
        self.form.launcher.shown = true;
    }

    /// Загрузить плагины из этой библиотеки.
    pub fn open_plugin_file(&mut self, path: &Path, ctx: &egui::Context) {
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll")) {
            return;
        }
        self.release_plugin();
        let s = &mut self.form.launcher;
        (s.found, s.chosen, s.fresh, s.live) = (Vec::new(), 0, false, false);
        s.loaded = path.to_owned();
        s.waiting = Some(path.to_owned());
        if self.settings.old_editor.is_none() {
            // Плагинам нужны библиотеки редактора: обычно он лежит вокруг них.
            let Some(editor) = editor_of(path) else {
                self.show_bridge(ctx);
                return;
            };
            let next = crate::settings::Settings { old_editor: Some(editor), ..self.settings.clone() };
            self.change_settings(next, ctx);
        }
        self.start_bridge(ctx);
    }

    fn release_plugin(&mut self) {
        let s = &mut self.form.launcher;
        if std::mem::take(&mut s.live) && s.fresh {
            let path = s.loaded.display().to_string();
            self.tell(&["release", &path]);
        }
    }

    /// Хозяин прочитал библиотеку.
    pub(in crate::app) fn plugin_file_read(&mut self, found: Vec<OldPlugin>) {
        let legacy = self.legacy();
        let s = &mut self.form.launcher;
        s.fresh = found.iter().any(|p| p.renewed());
        // Когда есть новые плагины, старых в той же библиотеке редактор не показывал.
        s.found = found.into_iter().filter(|p| p.renewed() == s.fresh).collect();
        (s.live, s.chosen) = (!s.found.is_empty(), 0);
        if !s.live && legacy {
            // Если библиотека не загрузилась, об этом уже сказано: одно сообщение идёт за другим.
            self.alarm(t!("Нет рабочих плагинов."));
        } else if !s.live {
            self.error = Some(t!("Нет рабочих плагинов.").to_owned());
        } else if s.at_once {
            self.run_plugin_file();
        }
    }

    /// Названия плагинов открытой библиотеки.
    pub fn plugin_file(&self) -> Option<Vec<String>> {
        let s = &self.form.launcher;
        s.live.then(|| s.found.iter().map(|p| p.menu.clone()).collect())
    }

    pub fn run_plugin_file(&mut self) {
        let s = &self.form.launcher;
        let Some(plugin) = s.found.get(s.chosen).filter(|_| s.live) else { return };
        let (path, class) = plugin.place();
        let words = ["start".to_owned(), path.to_owned(), class.to_owned(), u8::from(s.go_on).to_string()];
        self.tell(&words.each_ref().map(String::as_str));
    }

    pub(in crate::app) fn old_launcher(&mut self, ctx: &egui::Context) {
        if self.bridge_ready()
            && let Some(path) = self.form.launcher.waiting.take()
        {
            self.tell(&["load", &path.display().to_string()]);
        }
        if !self.form.launcher.shown || !self.legacy() {
            return;
        }
        let mut s = std::mem::take(&mut self.form.launcher);
        let (mut open, mut load, mut ask, mut run, mut again) = (true, None, false, false, false);
        widen(ctx, t!("Загрузка внешних плагинов"), vec2(474.0, 107.0), None, &mut open, |f, width| {
            // Путь и список тянутся вместе с окном, остальное держится его правого края.
            let more = width - 474.0;
            f.label(15.0, 15.0, 36.0, "DLL :");
            if let Some(typed) = f.line(t!("Файл плагина"), 52.0, 12.0, 325.0 + more, &s.path) {
                s.path = typed;
            }
            let ui = &f.c.ui;
            if ui.memory(|m| m.focused().is_some()) && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !s.path.is_empty() {
                load = Some(PathBuf::from(&s.path));
            }
            ask = f.press(378.0 + more, 10.0, 25.0, 23.0, "...");
            f.when(s.fresh, |f| {
                again = f.press(409.0 + more, 10.0, 57.0, 23.0, if s.fresh && !s.live { t!("Загр.") } else { t!("Отмена") });
            });
            f.when(s.live, |f| {
                f.label(14.0, 52.0, 158.0, t!("Имя:"));
                s.at_once ^= f.check(265.0 + more, 51.0, 110.0, t!("Запустить"), s.at_once);
                f.when(!s.fresh, |f| s.go_on ^= f.check(383.0 + more, 51.0, 88.0, t!("Продолжить"), s.go_on));
                let names: Vec<String> = s.found.iter().map(|p| p.menu.clone()).collect();
                if let Some(n) = f.combo(t!("Плагины библиотеки"), 19.0, 72.0, 380.0 + more, &names, Some(s.chosen)) {
                    s.chosen = n;
                }
                run = f.press(405.0 + more, 70.0, 57.0, 23.0, t!("Пуск"));
            });
            if let Some(path) = f.c.ui.input(|i| i.raw.dropped_files.first().map(|d| d.path().to_owned())) {
                if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll")) {
                    s.path = path.display().to_string();
                }
                load = Some(path);
            }
        });
        s.shown = open;
        let (path, live) = (PathBuf::from(&s.path), s.live);
        self.form.launcher = s;
        if ask {
            let mut dialog = sabi_ui::files::FileDialog::new().add_filter(t!("Файлы DLL"), &["dll"]).add_filter(t!("Все файлы"), &["*"]);
            if let Some(folder) = path.parent().filter(|p| p.is_dir()) {
                dialog = dialog.set_directory(folder);
            }
            load = dialog.pick_file();
        }
        if again {
            if live { self.release_plugin() } else { load = Some(path) }
        }
        if let Some(path) = load {
            self.open_plugin_file(&path, ctx);
        }
        if run {
            self.run_plugin_file();
        }
    }
}
