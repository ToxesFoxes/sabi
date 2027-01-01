//! Файл «прочти меня», названный в теге `<readme>` английского комментария модели: прежний вид
//! показывает его, когда модель открыли, добавили или взяли из неё вершины.

use std::collections::VecDeque;

use mmd_format::text::decode_named;

use super::tool::stretch_as;
use super::*;

/// Файлы, которые старый редактор не открывал и не предлагал.
const SCRIPTS: [&str; 9] = ["exe", "bat", "asp", "js", "vbs", "wsf", "wsh", "cmd", "url"];

#[derive(Default)]
pub(in crate::app) struct Readme {
    /// Файлы, до которых очередь ещё не дошла.
    queue: VecDeque<PathBuf>,
    shown: Option<Shown>,
}

struct Shown {
    path: PathBuf,
    utf8: bool,
    text: String,
}

impl Readme {
    pub(in crate::app) fn waits(&self) -> bool {
        self.shown.is_some() || !self.queue.is_empty()
    }
}

fn read(path: &Path, utf8: bool) -> std::io::Result<String> {
    Ok(decode_named(&std::fs::read(path)?, utf8).replace("\r\n", "\n"))
}

fn ends_with(path: &Path, kinds: &[&str]) -> bool {
    path.extension().is_some_and(|e| kinds.iter().any(|k| e.eq_ignore_ascii_case(k)))
}

/// Файлы из тегов модели, прочитанной из `model`. Короткий путь считается от папки модели.
pub(in crate::app) fn named(p: &Pmx, model: &Path) -> Vec<PathBuf> {
    let folder = model.parent().unwrap_or(Path::new(""));
    let whole = |path: &str| {
        let path = if cfg!(windows) { path.to_owned() } else { path.replace('\\', "/") };
        folder.join(path).components().collect::<PathBuf>()
    };
    let files = pmx_doc::tags::values(&p.info.comment_en, "readme").into_iter().map(whole);
    files.filter(|path| path.is_file() && !ends_with(path, &SCRIPTS)).collect()
}

impl App {
    /// Показать эти файлы один за другим. Новый вид тег не читает.
    pub(in crate::app) fn show_readme(&mut self, files: Vec<PathBuf>) {
        if self.legacy() {
            self.form.readme.queue.extend(files);
        }
    }

    pub(in crate::app) fn readme_ui(&mut self, ctx: &egui::Context) {
        if !self.legacy() {
            self.form.readme = Readme::default();
            return;
        }
        if self.form.readme.shown.is_none() && self.messages.is_empty() && self.error.is_none() {
            self.next_readme(ctx);
        }
        let Some(shown) = &mut self.form.readme.shown else { return };
        let (mut open, mut done) = (true, false);
        let title = shown.path.display().to_string();
        stretch_as(ctx, "прочти меня", &title, (vec2(666.0, 505.0), vec2(300.0, 200.0)), None, &mut open, |f, size| {
            f.c.ui.painter().rect_filled(f.at(0.0, 0.0, size.x, 26.0), 0.0, Color32::from_gray(250));
            let names = ["ShiftJIS", "UTF8"].map(str::to_owned);
            if let Some(n) = f.combo(t!("Кодировка файла"), 9.0, 2.0, 121.0, &names, Some(usize::from(shown.utf8))) {
                shown.utf8 = n == 1;
                // Файл могли уже убрать: тогда остаётся прежний текст.
                if let Ok(text) = read(&shown.path, shown.utf8) {
                    shown.text = text;
                }
            }
            f.reading(t!("Текст файла"), f.at(0.0, 29.0, size.x, size.y - 73.0), &shown.text);
            done = f.press(size.x - 87.0, size.y - 35.0, 75.0, 23.0, "OK");
        });
        if done || !open {
            self.form.readme.shown = None;
        }
    }

    /// Перейти к следующему файлу: текст показать, о прочем сначала спросить.
    fn next_readme(&mut self, ctx: &egui::Context) {
        let Some(path) = self.form.readme.queue.pop_front() else { return };
        if ends_with(&path, &["txt"]) {
            match read(&path, false) {
                Ok(text) => self.form.readme.shown = Some(Shown { path, utf8: false, text }),
                Err(e) => self.error = Some(format!("{}: {e}", file_name(&path))),
            }
            return;
        }
        let question =
            t!("В теге <readme> указан не текстовый файл.\n\n{}\n\nОткрыть его? ※Файл может оказаться вредоносным.", path.display());
        self.confirm(question, ctx, move |a, _| a.open_outside(&path));
    }
}
