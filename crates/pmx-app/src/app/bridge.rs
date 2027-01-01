//! Плагины старого редактора (`.dll`). Их выполняет отдельная маленькая
//! программа-хозяин (`bridge/Host.cs`): она собирается компилятором из состава
//! Windows, загружает плагины из папки старого редактора и спрашивает у нас
//! модель, выбор и камеру строками через стандартный ввод и вывод. Упавший
//! плагин роняет хозяина, а не редактор.

use std::hash::{Hash, Hasher};
use std::io::{BufRead, BufReader, Write};
use std::process::{ChildStdin, Command as Process, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};

use pmx_doc::ops::classic as old_ops;
use pmx_doc::primitive::{Figure, FigureOptions};
use pmx_render::glam::Mat4;

use super::guests::Guests;
use super::*;

mod ask;
mod part;

/// Сколько в одном кадре отвечать плагину, который спрашивает одно за другим.
const TALK: Duration = Duration::from_millis(12);
/// Сколько ждать, пока плагины закончат перед выходом.
const FAREWELL: Duration = Duration::from_millis(2500);
const HOST: [(&str, &str); 4] = [
    ("Host.cs", include_str!("../../bridge/Host.cs")),
    ("Linked.cs", include_str!("../../bridge/Linked.cs")),
    ("Motion.cs", include_str!("../../bridge/Motion.cs")),
    ("Vme.cs", include_str!("../../bridge/Vme.cs")),
];
/// Не показывать консольное окно хозяина.
#[cfg(windows)]
const NO_WINDOW: u32 = 0x0800_0000;

/// Плагин, о котором рассказал хозяин.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OldPlugin {
    /// `plugin`, `cplugin`, `import`, `export` или `check`.
    kind: String,
    path: String,
    class: String,
    pub menu: String,
    hint: String,
    extension: String,
}

impl OldPlugin {
    /// Плагин нового вида: его можно выгрузить и загрузить заново.
    pub(super) fn renewed(&self) -> bool {
        self.kind == "cplugin"
    }

    pub(super) fn place(&self) -> (&str, &str) {
        (&self.path, &self.class)
    }

    fn new(words: &[&str]) -> Self {
        let word = |i: usize| words.get(i).copied().unwrap_or_default().to_owned();
        Self {
            kind: word(0),
            path: word(1),
            class: word(2),
            menu: word(3),
            hint: format!("{} {}", word(5), word(4)).trim().to_owned(),
            extension: word(6).trim_start_matches(['*', '.']).to_owned(),
        }
    }
}

enum Event {
    Started(ChildStdin),
    Line(Vec<String>),
    Stopped(Option<String>),
}

#[derive(Default)]
pub(super) struct Bridge {
    pub shown: bool,
    events: Option<Receiver<Event>>,
    input: Option<ChildStdin>,
    pub plugins: Vec<OldPlugin>,
    /// Плагины библиотеки, которую читают для окна «Загрузка внешних плагинов».
    outside: Vec<OldPlugin>,
    ready: bool,
    /// Что пошло не так: показывается в окне плагинов.
    notes: Vec<String>,
    /// Windows не пустила файлы, помеченные как скачанные.
    blocked: bool,
    /// Модель, уже записанная для хозяина, и состояние документа, которое в ней лежит.
    written: Option<(PathBuf, u64)>,
    /// Состояние документа после правки плагина, которая открыла шаг отмены: пока оно то же, правки под замком
    /// вливаются в этот шаг.
    step: Option<u64>,
    pub cursor: [f32; 3],
    /// Открыто окно плагина, которое ждёт ответа, и замершие из-за него окна редактора.
    modal: bool,
    frozen: Option<sabi_ui::native::Frozen>,
    /// Плагин ждёт, пока человек ответит в окне редактора; внутри — ждал ли тогда сам редактор окна плагина.
    owed: Option<bool>,
    /// Чем отвечать плагинам, пока окно уже закрывается.
    ctx: Option<egui::Context>,
}

impl Bridge {
    /// Открыта другая модель: у неё свой счёт состояний.
    pub fn forget_model(&mut self) {
        (self.written, self.step) = (None, None);
    }
}

fn pack(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\t', "\\t").replace('\r', "\\r").replace('\n', "\\n")
}

fn unpack(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (c, if c == '\\' { chars.next() } else { None }) {
            ('\\', Some('t')) => out.push('\t'),
            ('\\', Some('n')) => out.push('\n'),
            ('\\', Some('r')) => out.push('\r'),
            ('\\', Some(other)) => out.push(other),
            _ => out.push(c),
        }
    }
    out
}

pub(super) fn numbers<T: std::str::FromStr>(text: &str) -> Vec<T> {
    text.split(',').filter_map(|n| n.trim().parse().ok()).collect()
}

pub(super) fn joined<T: std::fmt::Display>(list: impl IntoIterator<Item = T>) -> String {
    list.into_iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")
}

pub(super) fn temp_folder() -> Result<PathBuf, String> {
    let folder = std::env::temp_dir().join("Sabi");
    std::fs::create_dir_all(&folder).map_err(|e| t!("не удалось записать {}: {}", folder.display(), e))?;
    Ok(folder)
}

fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Process {
    #[allow(unused_mut, reason = "вне Windows окна не прячут")]
    let mut process = Process::new(program);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut process, NO_WINDOW);
    process
}

/// Собрать хозяина, если для этой папки он ещё не собран.
fn build_host(editor: &Path, cache: &Path, trust: bool) -> Result<PathBuf, String> {
    let library = editor.join("Lib").join("PEPlugin").join("PEPlugin.dll");
    if !library.is_file() {
        return Err(t!("в папке нет Lib/PEPlugin/PEPlugin.dll: это не папка старого PMX Editor").to_owned());
    }
    // Разрядность — та же, что у самого редактора: под неё сделаны его плагины.
    let config = std::fs::read_to_string(editor.join("PmxEditor.exe.config")).unwrap_or_default();
    let platform = if config.contains("SlimDX/x64") { "x64" } else { "x86" };
    let mut hasher = std::hash::DefaultHasher::new();
    (HOST, platform, editor, std::fs::metadata(&library).ok().map(|m| m.len())).hash(&mut hasher);
    let program = cache.join(format!("PmxPlugins-{platform}-{:016x}.exe", hasher.finish()));
    let failed = |e: std::io::Error| t!("не удалось записать {}: {}", program.display(), e);
    std::fs::create_dir_all(cache).map_err(failed)?;
    if !program.is_file() {
        let sources = HOST.map(|(name, _)| cache.join(name));
        for (path, (_, text)) in sources.iter().zip(HOST) {
            std::fs::write(path, text).map_err(failed)?;
        }
        let windows = std::env::var_os("WINDIR").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        let framework = windows.join("Microsoft.NET");
        let compiler =
            ["Framework64", "Framework"].map(|f| framework.join(f).join(r"v4.0.30319\csc.exe")).into_iter().find(|p| p.is_file());
        let compiler = compiler.ok_or_else(|| t!("в системе нет .NET Framework 4: без него старые плагины не работают").to_owned())?;
        let option = |name: &str, path: &Path| {
            let mut text = std::ffi::OsString::from(name);
            text.push(path);
            text
        };
        let output = quiet(compiler)
            .args(["/nologo", "/utf8output", "/codepage:65001", "/target:winexe", "/optimize"])
            .arg(format!("/platform:{platform}"))
            .arg(option("/out:", &program))
            .arg(option("/r:", &library))
            .arg(option("/r:", &editor.join("Lib").join("SlimDX").join(platform).join("SlimDX.dll")))
            .args(sources)
            .output()
            .map_err(|e| t!("не удалось собрать хозяина плагинов: {}", e))?;
        if !output.status.success() {
            return Err(t!("не удалось собрать хозяина плагинов: {}", String::from_utf8_lossy(&output.stdout).trim()));
        }
    }
    // Без согласия человека Windows не даёт загружать библиотеки, помеченные как скачанные.
    let runtime = if trust { "<runtime><loadFromRemoteSources enabled=\"true\"/></runtime>" } else { "" };
    let config = format!("<?xml version=\"1.0\"?><configuration>{runtime}</configuration>");
    std::fs::write(program.with_extension("exe.config"), config).map_err(failed)?;
    Ok(program)
}

/// Где лежат плагины: папка редактора, папки из его `user.path` и своя.
fn roots(editor: &Path, more: Option<PathBuf>) -> Vec<PathBuf> {
    let mut folders = vec![editor.join("_plugin")];
    let listed = std::fs::read_to_string(editor.join("_plugin").join("user.path")).unwrap_or_default();
    folders.extend(
        listed.lines().map(|l| l.trim_start_matches('\u{feff}').trim()).filter(|l| !l.is_empty() && !l.starts_with(';')).map(PathBuf::from),
    );
    folders.extend(more);
    folders
}

/// Папки меню, в которых стоит плагин из этого файла: те же, что внутри папки плагинов.
fn shelf(path: &Path, roots: &[PathBuf]) -> Vec<String> {
    let inside = roots.iter().find_map(|r| path.parent()?.strip_prefix(r).ok());
    inside.map(|p| p.iter().map(|part| part.to_string_lossy().into_owned()).collect()).unwrap_or_default()
}

/// Подпись из оригинала: «Линейка (&M)» — название и клавиша доступа.
fn lettered(text: &str) -> (String, Option<egui::Key>) {
    let Some(at) = text.find('&') else { return (text.to_owned(), None) };
    let key = text[at + 1..].chars().next().and_then(|c| egui::Key::from_name(&c.to_uppercase().to_string()));
    let bracket =
        key.and_then(|_| text.strip_suffix(')')).and_then(|t| t.rsplit_once("(&")).filter(|(_, letter)| letter.chars().count() == 1);
    (bracket.map_or_else(|| text.replacen('&', "", 1), |(name, _)| name.trim_end().to_owned()), key)
}

/// Подменю плагинов: сначала вложенные папки и плагины по порядку.
#[derive(Default)]
struct Shelf {
    folders: Vec<(String, Shelf)>,
    plugins: Vec<OldPlugin>,
}

impl Shelf {
    fn put(&mut self, place: &[String], plugin: OldPlugin) {
        let Some((first, rest)) = place.split_first() else { return self.plugins.push(plugin) };
        let at = self.folders.iter().position(|(name, _)| name == first).unwrap_or_else(|| {
            self.folders.push((first.clone(), Self::default()));
            self.folders.len() - 1
        });
        self.folders[at].1.put(rest, plugin);
    }

    fn show(&self, ui: &mut egui::Ui, chosen: &mut Option<OldPlugin>) {
        use sabi_ui::menu::{Row, SUBMENU, row};
        let line = Row { enabled: true, gap: " ", ..Row::default() };
        for (name, inner) in &self.folders {
            let response = row(ui, Row { name, keys: SUBMENU, ..line });
            egui::containers::menu::SubMenu::new().show(ui, &response, |ui| inner.show(ui, chosen));
        }
        let room = (ui.ctx().content_rect().height() - 40.0).max(200.0);
        egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
            for plugin in &self.plugins {
                let (name, key) = lettered(&plugin.menu);
                if row(ui, Row { name: &name, key, ..line }).clicked() {
                    ui.close();
                    *chosen = Some(plugin.clone());
                }
            }
        });
    }
}

/// Запустить хозяина и пересказывать его строки, пока он жив.
fn serve(editor: &Path, cache: &Path, trust: bool, more: Option<PathBuf>, sender: &Sender<Event>, wake: &dyn Fn()) -> Result<(), String> {
    let program = build_host(editor, cache, trust)?;
    let mut child = quiet(program)
        .arg(editor)
        .args(roots(editor, more))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| t!("не удалось запустить хозяина плагинов: {}", e))?;
    if let Some(input) = child.stdin.take() {
        let _ = sender.send(Event::Started(input));
    }
    if let Some(output) = child.stdout.take() {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            // Окно закрыли: ответов больше не будет. Ввод хозяина закрылся вместе с ним, и он выходит сам.
            if sender.send(Event::Line(line.split('\t').map(unpack).collect())).is_err() {
                break;
            }
            wake();
        }
    }
    let _ = child.wait();
    Ok(())
}

impl App {
    /// Запустить хозяина плагинов, если папка старого редактора указана.
    pub(super) fn start_bridge(&mut self, ctx: &egui::Context) {
        let Some(editor) = self.settings.old_editor.clone().filter(|_| self.bridge.events.is_none()) else { return };
        let home = self.settings_path.as_deref().and_then(Path::parent).map_or_else(std::env::temp_dir, Path::to_owned);
        let (trust, more) = (self.settings.trust_downloaded, self.settings.plugin_folder.clone());
        let (sender, events) = channel();
        self.bridge = Bridge { shown: self.bridge.shown, events: Some(events), ctx: Some(ctx.clone()), ..Bridge::default() };
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = serve(&editor, &home.join("bridge"), trust, more, &sender, &|| ctx.request_repaint());
            let _ = sender.send(Event::Stopped(result.err()));
            ctx.request_repaint();
        });
    }

    pub(super) fn bridge_ready(&self) -> bool {
        self.bridge.ready
    }

    /// Плагины импорта или экспорта для этого расширения.
    pub(super) fn plugins_for(&self, kind: &str, path: &Path) -> Vec<OldPlugin> {
        let end = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let fits = |p: &&OldPlugin| p.kind == kind && !end.is_empty() && p.extension.to_lowercase() == end;
        self.bridge.plugins.iter().filter(fits).cloned().collect()
    }

    /// Форматы, которые умеют плагины: название и расширение.
    pub(super) fn plugin_formats(&self, kind: &str) -> Vec<(String, String)> {
        self.bridge.plugins.iter().filter(|p| p.kind == kind).map(|p| (p.menu.clone(), p.extension.clone())).collect()
    }

    /// Спросить проверяющие плагины о модели; ответы придут с номером `turn`.
    pub(super) fn ask_checkers(&mut self, turn: &str) {
        if !self.bridge.ready {
            return;
        }
        let checkers: Vec<OldPlugin> = self.bridge.plugins.iter().filter(|p| p.kind == "check").cloned().collect();
        for plugin in checkers {
            self.tell(&["verify", &plugin.path, &plugin.class, turn]);
        }
    }

    /// Закрыть хозяина вместе с его окнами. Плагины напоследок записывают свои настройки и спрашивают для
    /// этого редактор, поэтому ответы нужны им до самого конца.
    pub(super) fn stop_bridge(&mut self) {
        self.pay_plugin(Err(t!("Отмена").to_owned()));
        self.tell(&["quit"]);
        let until = Instant::now() + FAREWELL;
        while let (Some(events), Some(ctx), true) = (&self.bridge.events, self.bridge.ctx.clone(), self.bridge.input.is_some()) {
            match events.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(Event::Line(words)) if words[0] == "ask" => {
                    let words: Vec<&str> = words.iter().map(String::as_str).collect();
                    self.bridge_line(&words, &ctx);
                }
                Ok(Event::Stopped(_)) | Err(_) => break,
                Ok(_) => {}
            }
        }
        self.bridge = Bridge { shown: self.bridge.shown, ..Bridge::default() };
        self.guests = Guests::default();
    }

    pub(super) fn tell(&mut self, words: &[&str]) {
        if let Some(input) = &mut self.bridge.input {
            let line = words.iter().map(|w| pack(w)).collect::<Vec<_>>().join("\t");
            // Хозяин мог уже закрыться: об этом скажет событие «остановился».
            let _ = writeln!(input, "{line}").and_then(|()| input.flush());
        }
    }

    pub(super) fn poll_bridge(&mut self, ctx: &egui::Context) {
        // Прежний редактор загружал плагины при запуске.
        let idle = self.bridge.events.is_none() && self.bridge.notes.is_empty() && !self.bridge.blocked;
        if idle && self.legacy() && self.model.is_some() {
            self.start_bridge(ctx);
        }
        // Окно с вопросом исчезло без ответа, например вместе с моделью.
        if !self.port.asks() {
            self.pay_plugin(Err(t!("Отмена").to_owned()));
        }
        // Открытые меню плагинов закрываются щелчком мимо них, но наших щелчков хозяин не видит.
        if self.guests.listening() && ctx.input(|i| i.pointer.any_pressed()) {
            self.tell(&["menus"]);
        }
        // Плагин спрашивает понемногу и ждёт каждого ответа. Пока он в разговоре, ему отвечают сразу, а не раз
        // в кадр: иначе одно движение мыши растянулось бы на десяток кадров.
        let until = Instant::now() + TALK;
        let mut talking = self.guests.answering();
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if talking && left.is_zero() {
                ctx.request_repaint();
                return;
            }
            let Some(events) = &self.bridge.events else { return };
            let next = events.recv_timeout(if talking { left } else { Duration::ZERO });
            let event = match next {
                Ok(event) => event,
                Err(RecvTimeoutError::Disconnected) => Event::Stopped(None),
                Err(RecvTimeoutError::Timeout) => return,
            };
            match event {
                Event::Started(input) => self.bridge.input = Some(input),
                Event::Line(words) => {
                    let words: Vec<&str> = words.iter().map(String::as_str).collect();
                    self.bridge_line(&words, ctx);
                    talking = words[0] == "ask" || self.guests.answering();
                }
                Event::Stopped(problem) => {
                    let blocked = self.bridge.blocked;
                    let mut notes = std::mem::take(&mut self.bridge.notes);
                    notes.extend(problem);
                    if self.bridge.ready {
                        notes.push(t!("Хозяин плагинов закрылся").to_owned());
                    }
                    // Модели плагинов уходят вместе с ними.
                    self.guests = Guests::default();
                    // Папка остаётся в настройках; запустить снова можно кнопкой.
                    self.bridge = Bridge { shown: self.bridge.shown || !notes.is_empty() || blocked, notes, blocked, ..Bridge::default() };
                }
            }
        }
    }

    pub fn bridge_line(&mut self, words: &[&str], ctx: &egui::Context) {
        let word = |i: usize| words.get(i).copied().unwrap_or_default();
        match word(0) {
            "ask" => match self.answer_plugin(&words[1..], ctx) {
                // Ответ придёт, когда человек закроет окно.
                Ok(_) if self.bridge.owed.is_some() => {}
                Ok(reply) => {
                    let mut line = vec!["ok"];
                    line.extend(reply.iter().map(String::as_str));
                    self.tell(&line);
                }
                Err(message) => self.tell(&["err", &message]),
            },
            "plugin" => self.bridge.plugins.push(OldPlugin::new(&words[1..])),
            "outside" => self.bridge.outside.push(OldPlugin::new(&words[1..])),
            "loaded" => {
                let found = std::mem::take(&mut self.bridge.outside);
                self.plugin_file_read(found);
            }
            "handled" => self.guest_answered(),
            "ready" => self.bridge.ready = true,
            "blocked" => {
                self.bridge.blocked = true;
                self.bridge.shown = true;
            }
            // Старый редактор говорил об этом сразу, и о библиотеках не для .NET тоже.
            "bad" if self.legacy() => {
                let file = file_name(Path::new(word(1)));
                self.alarm(t!("{} не удалось загрузить.\n\n{}", file, word(2)));
            }
            "bad" if word(3).is_empty() => {}
            "bad" => self.bridge.notes.push(format!("{}: {}", file_name(Path::new(word(1))), word(3))),
            "missing" => self.bridge.notes.push(t!("плагин попросил то, чего здесь нет: {}", word(1))),
            "checked" => self.form.check.add(word(1), word(2), word(3)),
            "note" => self.bridge.notes.push(format!("{}: {}", word(1), word(2))),
            "error" | "empty" if self.waits_import() => {
                self.import_failed(t!("Не удалось прочитать {}: {}", file_name(Path::new(word(2))), word(1)));
            }
            "error" => self.error = Some(if word(1).is_empty() { word(2).to_owned() } else { format!("{}: {}", word(1), word(2)) }),
            "empty" => self.error = Some(t!("{}: плагин не смог прочитать файл {}", word(1), file_name(Path::new(word(2))))),
            "fatal" => self.bridge.notes.push(word(1).to_owned()),
            "done" => self.say(t!("Плагин «{}» запущен", word(1))),
            "imported" => {
                match std::fs::read(word(1)).map_err(|e| e.to_string()).and_then(|b| Pmx::from_bytes(&b).map_err(|e| e.to_string())) {
                    Ok(pmx) if self.waits_import() => self.import_read(pmx),
                    Ok(pmx) => {
                        let path = PathBuf::from(word(2));
                        self.show_readme(super::form::readme::named(&pmx, &path));
                        self.install_new(pmx, path);
                    }
                    Err(message) if self.waits_import() => self.import_failed(message),
                    Err(message) => self.error = Some(message),
                }
            }
            _ => {}
        }
    }

    /// Ответить на вопрос плагина. Первое слово — что спрашивают.
    pub fn answer_plugin(&mut self, words: &[&str], ctx: &egui::Context) -> Result<Vec<String>, String> {
        let word = |i: usize| words.get(i).copied().unwrap_or_default();
        // На эти вопросы есть ответ и без модели.
        match word(0) {
            "redraw" => {
                ctx.request_repaint();
                return Ok(Vec::new());
            }
            "camera" => return self.camera_words(word(1)),
            "guest" => return self.guest_command(&words[1..], ctx),
            // У «Дополнительного окна» и «Трансформации» свои параметры.
            "view" => {
                let place = match word(3) {
                    "transform" if self.legacy() => self.transform_app(),
                    "second" if self.legacy() => self.second_app().ok_or_else(|| t!("Сначала откройте модель").to_owned())?,
                    _ => self,
                };
                ctx.request_repaint();
                return match word(1) {
                    "load" => {
                        let text = std::fs::read_to_string(word(2)).unwrap_or_default();
                        Ok(vec![u8::from(place.put_look(&text)).to_string()])
                    }
                    "save" => {
                        let text = place.look_text();
                        std::fs::write(word(2), text).map_err(|e| t!("не удалось записать {}: {}", word(2), e))?;
                        Ok(Vec::new())
                    }
                    "reset" => {
                        place.reset_look();
                        Ok(Vec::new())
                    }
                    name => place.view_option(name, &numbers(word(2)), ctx),
                };
            }
            "player" => return self.player_words(&words[1..], ctx),
            "window" => return self.window_words(word(1), word(2), words.get(3).copied(), ctx),
            // Точка, вокруг которой вращают камеру: вид от неё не сдвигается. В новом виде это то, куда он смотрит.
            "pivot" if self.legacy() => {
                let [x, y, z] = numbers::<f32>(word(1))[..] else {
                    return Err(t!("неверное положение камеры").to_owned());
                };
                if [x, y, z].iter().any(|v| !v.is_finite()) {
                    return Err(t!("неверное положение камеры").to_owned());
                }
                self.old.turn_about = Vec3::new(x, y, z);
                return Ok(Vec::new());
            }
            "look" | "pivot" => {
                let v = numbers::<f32>(word(1));
                if v.iter().any(|x| !x.is_finite()) || !matches!(v.len(), 3 | 9) {
                    return Err(t!("неверное положение камеры").to_owned());
                }
                let target = Vec3::new(v[0], v[1], v[2]);
                if v.len() == 9 {
                    self.look_from(Vec3::new(v[3], v[4], v[5]), target, Some(Vec3::new(v[6], v[7], v[8])));
                } else {
                    self.camera.target = target;
                }
                return Ok(Vec::new());
            }
            // Только место камеры или только верх кадра.
            "eye" | "up" => {
                let [x, y, z] = numbers::<f32>(word(1))[..] else {
                    return Err(t!("неверное положение камеры").to_owned());
                };
                if [x, y, z].iter().any(|v| !v.is_finite()) {
                    return Err(t!("неверное положение камеры").to_owned());
                }
                let new = Vec3::new(x, y, z);
                let (eye, up) = if word(0) == "eye" { (new, None) } else { (self.camera.eye(), Some(new)) };
                self.look_from(eye, self.camera.target, up);
                return Ok(Vec::new());
            }
            "cursor" => {
                if let [x, y, z] = numbers::<f32>(word(1))[..] {
                    self.bridge.cursor = [x, y, z];
                }
                return Ok(Vec::new());
            }
            "colors" => {
                let list = super::form::kinds::asked(word(1)).ok_or_else(|| t!("плагин попросил то, чего здесь нет: {}", word(1)))?;
                return Ok(vec![joined(list.iter().flatten())]);
            }
            "figure" => return figure_file(word(1), &numbers(word(2))),
            // Старый редактор открывал файл сразу и без вопросов. Сначала его прочитают плагины импорта, поэтому дальше — `bring`.
            "open" if self.legacy() => return Ok(vec!["bring".to_owned()]),
            "open" => {
                self.request(Pending::Open(PathBuf::from(word(1))), ctx);
                return Ok(Vec::new());
            }
            "inner" if self.model.is_some() => {
                return self
                    .inner_list(word(1), words.get(2).copied())
                    .ok_or_else(|| t!("плагин попросил то, чего здесь нет: {}", word(1)));
            }
            _ => {
                if let Some(answer) = self.form_words(words, ctx) {
                    return answer;
                }
            }
        }
        let legacy = self.legacy();
        let Some(model) = &mut self.model else { return Err(t!("Сначала откройте модель").to_owned()) };
        let pmx = model.doc.pmx();
        let list = |name: &str| pmx_script::LISTS.iter().find(|(_, n)| *n == name).map(|(l, _)| *l);
        match word(0) {
            // «Сохранить» дальше пишет по новому пути, а до первого сохранения с него начинается окно выбора.
            "path" if legacy => {
                if let Some(path) = words.get(1).map(PathBuf::from) {
                    if !path.as_os_str().is_empty() {
                        model.source.clone_from(&path);
                        model.fresh = false;
                    }
                    model.doc.set_path(Some(path).filter(|p| !p.as_os_str().is_empty()));
                }
                Ok(vec![model.file().map(|p| p.display().to_string()).unwrap_or_default()])
            }
            "path" => Ok(vec![model.doc.path().map(|p| p.display().to_string()).unwrap_or_default()]),
            "state" => {
                let revision = model.doc.revision();
                let path = temp_folder()?.join(format!("model-{}.pmx", std::process::id()));
                if self.bridge.written.as_ref().is_none_or(|(_, r)| *r != revision) {
                    // PEPlugin.dll читает в морфах двухбайтный номер вершины со знаком и теряет всё, что дальше
                    // 32767-й. С четырьмя байтами терять нечего.
                    let mut wide = pmx.clone();
                    wide.header.index_sizes.vertex = pmx::IndexSize::Four;
                    let bytes = wide.to_bytes_with(&pmx::WriteOptions::ENOUGH).map_err(|e| e.to_string())?;
                    std::fs::write(&path, bytes).map_err(|e| t!("не удалось записать {}: {}", path.display(), e))?;
                    self.bridge.written = Some((path.clone(), revision));
                }
                Ok(vec![path.display().to_string(), model.doc.path().unwrap_or(&model.source).display().to_string()])
            }
            "update" => {
                let bytes = std::fs::read(word(1)).map_err(|e| t!("не удалось прочитать файл: {}", e))?;
                let mut next = Pmx::from_bytes(&bytes).map_err(|e| e.to_string())?;
                keep_untouched(pmx, &mut next);
                let picked = Some(word(4)).filter(|list| *list != "*" && words.len() > 4).map(numbers::<usize>);
                let old = word(5) == "old";
                // Заголовок, который называет плагин; у прежнего вида модели своего нет.
                if old {
                    next.header = pmx.header.clone();
                } else if let (Ok(version), Ok(sets)) = (word(5).parse::<f32>(), word(6).parse::<u8>()) {
                    let least = if legacy { 2.0 } else { next.required_version() };
                    if (2.0..=2.1).contains(&version) {
                        next.header.version = version.max(least);
                    }
                    next.header.additional_uv_count = sets.min(4);
                }
                if legacy {
                    old_ops::normalize_weights(&mut next, false, &mut pmx_doc::places::Kept::default());
                }
                let mut next = part::merged(pmx, next, word(3), picked.as_deref());
                if legacy && old && matches!(word(3), "all" | "chains") {
                    ik_limits().fill(&mut next);
                    old_ops::raise_layers(&mut next);
                }
                let before = model.doc.revision();
                // Пока плагин держит отмену, его правки складываются в шаг, открытый до замка. Если та правка
                // ничего не изменила, шаг открывает первая под замком.
                if word(2) == "1" && self.bridge.step == Some(before) {
                    model.doc.extend("Плагин", Sections::ALL, |p| *p = next);
                } else {
                    model.doc.edit("Плагин", Sections::ALL, |p| *p = next);
                }
                let after = model.doc.revision();
                self.bridge.step = (after != before).then_some(after);
                model.reconcile();
                Ok(Vec::new())
            }
            "count" => Ok(vec![
                match word(1) {
                    "vertices" => pmx.vertices.len(),
                    "faces" => pmx.faces.len() / 3,
                    "undo" => model.doc.undo_steps(),
                    "redo" => model.doc.redo_steps(),
                    name => list(name).map_or(0, |l| l.len(pmx)),
                }
                .to_string(),
            ]),
            "selected" => Ok(vec![match word(1) {
                "vertices" => joined(model.selected_vertices()),
                "faces" => joined(model.chosen_faces()),
                "unmasked" => joined(model.masked.iter().enumerate().filter(|(_, masked)| !**masked).map(|(i, _)| i)),
                "shown" => joined(model.hidden.iter().enumerate().filter(|(_, hidden)| !**hidden).map(|(i, _)| i)),
                name => list(name).map(|l| joined(model.selection.get(l).all())).unwrap_or_default(),
            }]),
            "select" => {
                let picked = numbers::<usize>(word(2));
                match word(1) {
                    "vertices" => model.select_vertices(picked, SelectMode::Replace),
                    "unmasked" => {
                        // Пустой список у старого редактора значил «показать всё».
                        let mut mask = vec![!picked.is_empty(); pmx.vertices.len()];
                        picked.iter().for_each(|i| mask.get_mut(*i).into_iter().for_each(|m| *m = false));
                        model.set_mask(mask);
                    }
                    // Выбранные грани у старого редактора — отдельный выбор, вершин он не трогал.
                    "faces" if legacy => {
                        let count = pmx.faces.len() / 3;
                        model.choose_faces(picked.into_iter().filter(|i| *i < count).collect());
                    }
                    "faces" => {
                        let all = mesh::triangles(pmx);
                        let corners = picked.iter().filter_map(|i| all.get(*i)).flat_map(|t| &pmx.faces[t.start..t.start + 3]);
                        let corners: Vec<usize> = corners.map(|v| *v as usize).collect();
                        model.select_vertices(corners, SelectMode::Replace);
                    }
                    name => {
                        if let Some(l) = list(name) {
                            self.select_many(l, &picked);
                        }
                    }
                }
                Ok(Vec::new())
            }
            "resize" => {
                let factor: f32 = word(1).parse().unwrap_or(1.0);
                model.doc.edit("Размер модели", Sections::ALL, |p| {
                    match legacy {
                        true => pmx_doc::merge::resize(p, factor),
                        false => pmx_doc::merge::transform(p, factor, [0.0; 3]),
                    }
                    if word(2) == "1" && factor > 0.0 {
                        p.materials.iter_mut().for_each(|m| m.edge_size *= factor);
                    }
                });
                model.reconcile();
                Ok(Vec::new())
            }
            "undo" => {
                self.undo_model();
                Ok(Vec::new())
            }
            "redo" => {
                self.redo_model();
                Ok(Vec::new())
            }
            // Копия на диске: сама модель остаётся под своим именем и такой же несохранённой.
            "copy" => {
                let path = Path::new(word(2));
                let written = match word(1) {
                    "pmd" => {
                        mmd_format::pmd::from_pmx(pmx).and_then(|(pmd, _)| std::fs::write(path, pmd.to_bytes()).map_err(|e| e.to_string()))
                    }
                    _ => pmx.save(path).map_err(|e| e.to_string()),
                };
                written.map(|()| Vec::new()).map_err(|e| t!("не удалось записать {}: {}", path.display(), e))
            }
            other => Err(t!("плагин попросил то, чего здесь нет: {}", other)),
        }
    }

    fn camera_words(&self, what: &str) -> Result<Vec<String>, String> {
        let area = self.view_area.size().max(egui::vec2(1.0, 1.0));
        // Матрицы D3D пишутся по строкам и умножаются слева — это столбцы здешних матриц подряд.
        let matrix = |m: Mat4| m.to_cols_array().to_vec();
        let view = self.camera.view();
        let axis = |i: usize| view.row(i).truncate();
        let values = match what {
            "pivot" if self.legacy() => self.old.turn_about.to_array().to_vec(),
            "target" | "pivot" => self.camera.target.to_array().to_vec(),
            "position" => self.camera.eye().to_array().to_vec(),
            "up" => axis(1).to_array().to_vec(),
            "axes" => [axis(0), axis(1), axis(2)].iter().flat_map(|a| a.to_array()).collect(),
            "view" => matrix(view),
            "projection" => matrix(self.camera.projection(area.x / area.y)),
            "size" => self.guest_area().1.to_vec(),
            "screen" => self.guest_area().0.to_vec(),
            "cursor" => self.bridge.cursor.to_vec(),
            other => return Err(t!("плагин попросил то, чего здесь нет: {}", other)),
        };
        Ok(vec![joined(values)])
    }

    /// Настройка 3D-вида для плагина; непустые числа её меняют.
    fn view_option(&mut self, name: &str, new: &[f32], ctx: &egui::Context) -> Result<Vec<String>, String> {
        fn flag(place: &mut bool, new: &[f32]) -> Vec<f32> {
            if let [v] = new {
                *place = *v != 0.0;
            }
            vec![f32::from(*place)]
        }
        fn three(place: &mut [f32; 3], new: &[f32]) -> Vec<f32> {
            if let Ok(v) = new.try_into() {
                *place = v;
            }
            place.to_vec()
        }
        fn size(place: &mut f32, new: &[f32]) -> Vec<f32> {
            if let [v] = new {
                *place = v.clamp(0.0, 100.0);
            }
            vec![*place]
        }
        if new.iter().any(|x| !x.is_finite()) {
            return Err(t!("неверное положение камеры").to_owned());
        }
        let known = if name == "smooth" { self.sample_counts() } else { Vec::new() };
        let shown = crate::theme::view_background(&self.settings, ctx.global_style().visuals.dark_mode);
        let (light, legacy) = (self.usual_light(), self.legacy());
        let show = self.settings.show_mut();
        let values = match name {
            "background" => {
                let mut now = shown;
                let values = three(&mut now, new);
                if new.len() == 3 {
                    show.background = Some(now);
                }
                values
            }
            "light" => three(&mut show.light_color, new),
            // Числа проходят через ползунки от -1 до 1, доли после сотых отбрасываются. Вектор длиннее
            // укорачивается целиком: PMX Editor бросал его на полпути, и свет светил не туда.
            "direction" if legacy && new.len() == 3 => {
                let most = new.iter().fold(1.0_f32, |most, x| most.max(x.abs()));
                show.light = [0, 1, 2].map(|n| (new[n] / most * 100.0).trunc() / 100.0);
                show.light.to_vec()
            }
            // Нулевое направление света ничего бы не осветило.
            "direction" if new.len() == 3 && new.iter().all(|x| *x == 0.0) => show.light.to_vec(),
            "direction" => three(&mut show.light, new),
            "light_reset" => {
                let usual = crate::settings::Display::classic();
                (show.light, show.light_color) = (usual.light, light);
                Vec::new()
            }
            "ambient" => three(&mut show.old.ambient, new),
            "dot_color" => three(&mut show.dot_color, new),
            "mark_color" => three(&mut show.mark_color, new),
            "normal_color" => three(&mut show.old.normal_color, new),
            "chosen_normal_color" => three(&mut show.old.chosen_normal_color, new),
            "none_color" => three(&mut show.old.none_color, new),
            "marks" => flag(&mut show.marks, new),
            "hidden_bones" => flag(&mut show.hidden_bones, new),
            "chosen_faces" => flag(&mut show.old.faces, new),
            "chosen_normals" => flag(&mut show.old.chosen_normals, new),
            "solids" => flag(&mut show.old.solids, new),
            "weights" => flag(&mut show.old.weight_colors, new),
            "weighted_only" => flag(&mut show.old.weighted_only, new),
            "shaded" => flag(&mut show.old.shaded, new),
            "joint_size" => size(&mut show.old.joint_size, new),
            "dot_size" => {
                if let [v] = new {
                    show.dot_size = v.clamp(0.1, 100.0);
                    show.mark_size = show.dot_size;
                }
                vec![show.dot_size]
            }
            "fov" => {
                if let [v] = new
                    && *v > 0.0
                {
                    show.fov = v.clamp(1.0, 180.0);
                }
                vec![show.fov]
            }
            // Степень двойки: 0 — без сглаживания. Чего видеокарта не держит, то его не меняет.
            "smooth" => {
                if let [v] = new
                    && let Some(samples) = Some(1_u32 << (*v as u32).min(4)).filter(|n| known.contains(n))
                {
                    (show.old.smooth, show.old.samples) = (samples > 1, samples.max(2));
                }
                vec![if show.old.smooth { show.old.samples.max(1).ilog2() as f32 } else { 0.0 }]
            }
            "fill" => {
                use crate::settings::OldMode;
                let modes = [OldMode::Solid, OldMode::Flat, OldMode::Wire, OldMode::SolidWire, OldMode::EdgeWire];
                if let [v] = new
                    && let Some(mode) = modes.get(*v as usize)
                {
                    show.old.mode = *mode;
                }
                // Показ весов и UV этими словами не назвать: плагину он сплошная заливка.
                vec![modes.iter().position(|mode| *mode == show.old.mode).unwrap_or(0) as f32]
            }
            "toon" => {
                if let [v] = new {
                    show.old.toon = (*v as u8).min(2);
                }
                vec![f32::from(show.old.toon)]
            }
            "points" => flag(&mut show.points, new),
            "normals" => flag(&mut show.normals, new),
            "normal_length" => size(&mut show.normal_length, new),
            "edge_scale" => size(&mut show.edge_scale, new),
            "bones" => flag(&mut self.show_bones, new),
            "bodies" => flag(&mut self.show_bodies, new),
            "joints" => flag(&mut self.show_joints, new),
            "edges" => flag(&mut self.show_edges, new),
            other => return Err(t!("плагин попросил то, чего здесь нет: {}", other)),
        };
        Ok(vec![joined(values)])
    }

    /// Плагины, у которых в меню прежнего вида есть строка. Проверяющие работают в окне проверки, а импорт
    /// и экспорт — в своих.
    fn shelved(&self) -> impl Iterator<Item = &OldPlugin> {
        let of = |kind: &'static str| self.bridge.plugins.iter().filter(move |p| p.kind == kind && !p.menu.is_empty());
        of("plugin").chain(of("cplugin"))
    }

    /// Плагинам неоткуда взяться: папка старого редактора не указана или его хозяин не запустился.
    fn lacks_editor(&self) -> bool {
        let b = &self.bridge;
        self.settings.old_editor.is_none() || (b.events.is_none() && (!b.notes.is_empty() || b.blocked))
    }

    /// Есть ли что показать в меню «Плагины»: без плагинов оно у старого редактора серое.
    pub(super) fn has_plugins(&self) -> bool {
        self.lacks_editor() || self.shelved().next().is_some()
    }

    /// Меню «Плагины» прежнего вида: папки и подписи те же, что в старом редакторе.
    pub(super) fn plugin_shelves(&mut self, ui: &mut egui::Ui) {
        if self.lacks_editor() && super::legacy::menu_row(ui, "Плагины старого редактора…", "", None, true).clicked()
        {
            ui.close();
            self.bridge.shown = true;
        }
        let Some(editor) = self.settings.old_editor.clone() else { return };
        let roots = roots(&editor, self.settings.plugin_folder.clone());
        let mut shelf = Shelf::default();
        for plugin in self.shelved() {
            shelf.put(&self::shelf(Path::new(&plugin.path), &roots), plugin.clone());
        }
        let mut chosen = None;
        shelf.show(ui, &mut chosen);
        if let Some(plugin) = chosen {
            let ctx = ui.ctx().clone();
            self.start_old_plugin(&plugin, &ctx);
        }
    }

    /// Пункты меню для плагинов старого редактора.
    pub(super) fn old_plugin_menu(&mut self, ui: &mut egui::Ui) {
        if self.settings.old_editor.is_none() {
            return;
        }
        let ctx = ui.ctx().clone();
        if self.bridge.events.is_none() && self.bridge.notes.is_empty() && !self.bridge.blocked {
            self.start_bridge(&ctx);
        }
        let mut chosen = None;
        ui.menu_button(t!("Плагины старого редактора"), |ui| {
            if self.bridge.plugins.is_empty() {
                ui.weak(if self.bridge.events.is_some() && !self.bridge.ready {
                    t!("Загружаются…")
                } else {
                    t!("Плагинов не найдено")
                });
            }
            let room = (ctx.content_rect().height() - 80.0).max(200.0);
            egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
                for plugin in self.bridge.plugins.iter().filter(|p| !p.menu.is_empty()) {
                    let title = match plugin.kind.as_str() {
                        "import" => t!("Импорт: {}", plugin.menu),
                        "export" => t!("Экспорт: {}", plugin.menu),
                        "check" => t!("Проверка: {}", plugin.menu),
                        _ => plugin.menu.clone(),
                    };
                    let ready = plugin.kind == "import" || self.model.is_some();
                    if ui.add_enabled(ready, egui::Button::new(title)).on_hover_text(plugin.hint.as_str()).clicked() {
                        ui.close();
                        chosen = Some(plugin.clone());
                    }
                }
            });
        });
        if let Some(plugin) = chosen {
            self.start_old_plugin(&plugin, &ctx);
        }
    }

    fn start_old_plugin(&mut self, plugin: &OldPlugin, ctx: &egui::Context) {
        let words = |command: &'static str| [command, plugin.path.as_str(), plugin.class.as_str()];
        let dialog = || self.dialog_here().add_filter(plugin.menu.as_str(), &[plugin.extension.as_str()]);
        match plugin.kind.as_str() {
            "import" => {
                if let Some(path) = dialog().pick_file() {
                    self.request(Pending::OldImport { module: plugin.path.clone(), class: plugin.class.clone(), file: path }, ctx);
                }
            }
            "export" => {
                if let Some(path) = dialog().save_file() {
                    let [a, b, c] = words("export");
                    self.tell(&[a, b, c, &path.display().to_string()]);
                }
            }
            "check" => {
                self.bridge.shown = true;
                self.tell(&words("check"));
            }
            _ => self.tell(&words("run")),
        }
    }

    pub(super) fn old_import(&mut self, module: &str, class: &str, file: &Path) {
        self.tell(&["import", module, class, &file.display().to_string()]);
    }

    /// Окно, где указывают папку старого редактора и видно, что случилось с его плагинами.
    pub(super) fn bridge_ui(&mut self, ctx: &egui::Context) {
        if !self.bridge.shown {
            return;
        }
        let mut open = true;
        let mut next = self.settings.clone();
        let mut again = false;
        crate::pane::Window::new(t!("Плагины старого редактора")).open(&mut open).default_pos(egui::pos2(440.0, 130.0)).default_width(460.0).show(ctx, |ui| {
            ui.label(t!("Плагины .dll работают через библиотеки старого PMX Editor. Укажите папку, где он лежит: сам он не запускается и не меняется."));
            ui.horizontal(|ui| {
                ui.label(next.old_editor.as_ref().map_or_else(|| t!("папка не указана").to_owned(), |p| p.display().to_string()));
                if ui.button(t!("Указать…")).clicked()
                    && let Some(folder) = sabi_ui::files::FileDialog::new().pick_folder()
                {
                    next.old_editor = Some(folder);
                }
                if next.old_editor.is_some() && ui.button(t!("Сбросить")).clicked() {
                    next.old_editor = None;
                }
            });
            ui.weak(t!("Плагин — это программа: он может всё, что можете вы. Подключайте только те, которым доверяете."));
            if self.bridge.blocked {
                ui.colored_label(
                    WARNING_COLOR,
                    t!("Windows не дала загрузить файлы: они помечены как скачанные из интернета. Если вы им доверяете, включите разрешение ниже."),
                );
            }
            ui.checkbox(&mut next.trust_downloaded, t!("Загружать и те плагины, что скачаны из интернета"));
            ui.separator();
            if self.bridge.ready {
                ui.label(t!("Найдено плагинов: {}", self.bridge.plugins.len()));
            } else if self.bridge.events.is_some() {
                ui.label(t!("Загружаются…"));
                ui.ctx().request_repaint_after(Duration::from_millis(200));
            }
            for note in &self.bridge.notes {
                ui.colored_label(WARNING_COLOR, note);
            }
            again = ui.add_enabled(next.old_editor.is_some(), egui::Button::new(t!("Загрузить заново"))).clicked();
        });
        self.bridge.shown = open;
        let changed = (&next.old_editor, next.trust_downloaded) != (&self.settings.old_editor, self.settings.trust_downloaded);
        if changed {
            self.change_settings(next, ctx);
        }
        if changed || again {
            self.stop_bridge();
            self.start_bridge(ctx);
        }
    }

    /// Загружены ли плагины старого редактора: их имена классов.
    pub fn old_plugins(&self) -> Option<Vec<String>> {
        self.bridge.ready.then(|| self.bridge.plugins.iter().map(|p| p.class.clone()).collect())
    }

    /// Что сказал хозяин плагинов, если что-то пошло не так.
    pub fn old_plugin_notes(&self) -> &[String] {
        &self.bridge.notes
    }

    /// Запустить плагин по имени класса; импорту и экспорту нужен ещё файл.
    pub fn run_old_plugin(&mut self, class: &str, file: Option<&Path>) -> bool {
        let Some(plugin) = self.bridge.plugins.iter().find(|p| p.class == class) else { return false };
        let command = match plugin.kind.as_str() {
            kind @ ("import" | "export" | "check") => kind,
            _ => "run",
        };
        let (command, path) = (command.to_owned(), plugin.path.clone());
        let file = file.map(|f| f.display().to_string()).unwrap_or_default();
        self.tell(&[&command, &path, class, &file]);
        true
    }

    pub(super) fn show_bridge(&mut self, ctx: &egui::Context) {
        self.bridge.shown = true;
        self.start_bridge(ctx);
    }
}

/// Вернуть то, что изменил не плагин, а библиотека старого редактора: она заново собирает таблицу
/// текстур (повторы и неиспользуемые пропадают) пересчитывает оси костей с ошибкой округления и по-своему записывает кости без конца.
fn keep_untouched(old: &Pmx, next: &mut Pmx) {
    let mut table = old.textures.clone();
    let names = std::mem::take(&mut next.textures);
    let mut place = |index: &mut i32, before: Option<i32>| {
        let Some(name) = usize::try_from(*index).ok().and_then(|i| names.get(i)) else { return };
        let same = |i: &i32| usize::try_from(*i).ok().and_then(|i| old.textures.get(i)) == Some(name);
        *index = before.filter(same).unwrap_or_else(|| {
            let found = table.iter().position(|t| t == name).unwrap_or_else(|| {
                table.push(name.clone());
                table.len() - 1
            });
            found as i32
        });
    };
    for (i, m) in next.materials.iter_mut().enumerate() {
        let before = old.materials.get(i).filter(|b| b.name == m.name);
        place(&mut m.texture, before.map(|b| b.texture));
        place(&mut m.sphere, before.map(|b| b.sphere));
        if let pmx::Toon::Texture(toon) = &mut m.toon {
            let before = before.and_then(|b| if let pmx::Toon::Texture(t) = b.toon { Some(t) } else { None });
            place(toon, before);
        }
    }
    next.textures = table;
    next.header.index_sizes = old.header.index_sizes;
    for (b, before) in next.bones.iter_mut().zip(&old.bones).filter(|(b, before)| b.name == before.name) {
        // «Конца нет» библиотека всегда записывает ссылкой на кость −1, даже если это был нулевой сдвиг.
        let tail = pmx::BoneFlags::TAIL_IS_BONE;
        if b.flags.contains(tail) && b.tail_bone < 0 && !before.flags.contains(tail) && before.tail_offset == [0.0; 3] {
            b.flags.set(tail, false);
            b.tail_offset = [0.0; 3];
        }
        for (axis, was) in [(&mut b.local_x, before.local_x), (&mut b.local_z, before.local_z)] {
            if axis.iter().zip(was).all(|(a, w)| (*a - w).abs() < 1e-5) {
                *axis = was;
            }
        }
    }
}

/// Фигура отдельным файлом: плагин вставит её в свою копию модели.
fn figure_file(kind: &str, v: &[f32]) -> Result<Vec<String>, String> {
    let count = |x: f32| (x.max(1.0) as usize).min(256);
    let figure = match (kind, v) {
        ("box", &[x, y, z]) => Figure::Cube { size: [x, y, z] },
        ("sphere", &[radius, slices, stacks]) => Figure::Sphere { radius, slices: count(slices), stacks: count(stacks) },
        ("cylinder", &[bottom, top, height, slices, stacks]) => {
            Figure::Cylinder { bottom, top, height, slices: count(slices), stacks: count(stacks) }
        }
        ("torus", &[inner, outer, sides, rings]) => Figure::Torus { inner, outer, sides: count(sides), rings: count(rings) },
        _ => return Err(t!("плагин попросил то, чего здесь нет: {}", kind)),
    };
    let mut pmx = Pmx::default();
    pmx_doc::primitive::create(
        &mut pmx,
        &figure,
        &FigureOptions { name: kind.to_owned(), position: [0.0; 3], material: None, bone: false, body: false, soft_body: false },
    );
    let path = temp_folder()?.join(format!("figure-{}.pmx", std::process::id()));
    std::fs::write(&path, pmx.to_bytes().map_err(|e| e.to_string())?).map_err(|e| t!("не удалось записать {}: {}", path.display(), e))?;
    Ok(vec![path.display().to_string()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugins_stand_in_the_folders_of_the_old_editor() {
        let roots = [PathBuf::from("ed/_plugin"), PathBuf::from("mine")];
        assert_eq!(shelf(Path::new("ed/_plugin/A/B/x.dll"), &roots), ["A", "B"]);
        assert!(shelf(Path::new("mine/x.dll"), &roots).is_empty());
        assert_eq!(lettered("Линейка (&M)"), ("Линейка".to_owned(), Some(egui::Key::M)));
        assert_eq!(lettered("&Open"), ("Open".to_owned(), Some(egui::Key::O)));
        assert_eq!(lettered("Каркасы (группы)"), ("Каркасы (группы)".to_owned(), None));
    }

    #[test]
    fn words_survive_the_pipe() {
        for text in ["C:\\новая\\test", "две\nстроки\tи табуляция", "", "\\\\n"] {
            assert_eq!(unpack(&pack(text)), text);
            assert!(!pack(text).contains(['\n', '\t']));
        }
    }
}
