//! Окно «Назначение эффектов»: кому какой эффект достаётся в самом кадре и в сторонних кадрах эффектов.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, CornerRadius, CursorIcon, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use mmd_scene::Id;
use pmx_effect::{Entry, Table};

use crate::app::App;
use crate::effects::{Answer, Tab, file_name, objects};
use crate::files;
use crate::settings::Look;

/// Строка списка: «для всех», объект или его материал.
type Key = Option<(Id, Option<usize>)>;

/// Назначения сцены и отметка, что в файл они ещё не записаны.
#[derive(Clone)]
struct Kept {
    main: Table<Id>,
    asides: BTreeMap<(Id, String), Table<Id>>,
    changed: bool,
}

impl Kept {
    fn of(app: &App) -> Self {
        Self { main: app.effects.main.clone(), asides: app.effects.asides.clone(), changed: app.effects.changed }
    }

    fn swap(&mut self, app: &mut App) {
        std::mem::swap(&mut self.main, &mut app.effects.main);
        std::mem::swap(&mut self.asides, &mut app.effects.asides);
        std::mem::swap(&mut self.changed, &mut app.effects.changed);
    }
}

/// Окно назначений. Правит оно всегда назначения самой сцены.
///
/// В прежнем виде, как в MME, правка видна сразу, а `kept` — то, что вернёт «отмена». В новом сцена до «ОК» или
/// «применить» о правках не знает: они лежат в `kept` и меняются местами со сценой, пока окно работает.
pub struct Mapping {
    kept: Kept,
    /// Правки видны сразу.
    live: bool,
    /// Чья это сцена: см. [`crate::effects::Effects::scene`].
    scene: u32,
    /// Объекты, о которых `kept` уже знает.
    known: BTreeSet<Id>,
    tab: Tab,
    picked: BTreeSet<Key>,
    /// От какой строки тянется выбор с Shift.
    anchor: Key,
    /// Объекты, показанные по материалам.
    open: BTreeSet<Id>,
    changed: bool,
    /// Доля ширины списка под названия.
    split: f32,
    /// Насколько прокручены вкладки.
    scroll: f32,
    /// Окно развёрнуто на всю программу.
    pub wide: bool,
    /// Место окна в прошлом кадре: на него бросают файлы.
    place: Rect,
}

struct Row {
    key: Key,
    name: String,
    answer: Answer,
    /// Правила самого эффекта — у строки «для всех» в стороннем кадре.
    rules: Option<String>,
}

enum Act {
    Open,
    Save,
    OpenModel,
    SaveModel,
    Set,
    Remove,
    Toggle,
    /// Щелчок по галочке строки.
    Tick(Key),
    Reset,
    Parts,
    /// Показать код эффекта.
    Code,
    /// Спрашивать ли видеокарту, возьмётся ли она за технику.
    Trust,
}

impl Mapping {
    pub fn new(app: &App) -> Self {
        Self {
            kept: Kept::of(app),
            live: app.is_legacy(),
            scene: app.effects.scene,
            known: objects(&app.studio.project).into_iter().map(|o| o.0).collect(),
            tab: Tab::Main,
            picked: BTreeSet::new(),
            anchor: None,
            open: parted(app),
            changed: false,
            split: 0.3,
            scroll: 0.0,
            wide: false,
            place: Rect::NOTHING,
        }
    }

    /// Правки приняты: «отмена» вернёт уже их.
    fn apply(&mut self, app: &App) {
        if self.changed {
            self.kept = Kept::of(app);
            self.changed = false;
        }
    }

    /// Вернуть сцене то, что было до правок.
    pub fn cancel(&mut self, app: &mut App) {
        if self.live && self.changed && self.scene == app.effects.scene {
            self.follow(app);
            (app.effects.main, app.effects.asides) = (self.kept.main.clone(), self.kept.asides.clone());
            app.effects.changed = self.kept.changed;
        }
    }

    /// Учесть то, что случилось со сценой мимо окна, пока правки видны в ней самой.
    fn follow(&mut self, app: &App) {
        let effects = &app.effects;
        for (id, _) in objects(&app.studio.project) {
            // Назначения нового объекта — не правка окна: «отмена» их не трогает.
            if self.known.insert(id) {
                self.kept.main.rows.extend(own_rows(&effects.main, id));
            }
        }
        // Проект за это время сохранили: в файле лежит то, что сейчас в сцене.
        if !effects.changed {
            self.kept.changed = self.kept.main != effects.main || self.kept.asides != effects.asides;
        }
    }

    fn rows(&self, app: &App) -> Vec<Row> {
        let (effects, tab) = (&app.effects, &self.tab);
        let default = effects.table(tab).and_then(|t| t.default.clone());
        #[cfg(windows)]
        let rules = if let Tab::Aside(owner, target) = tab { effects.live.rules(*owner, target) } else { None };
        #[cfg(not(windows))]
        let rules = None;
        let mut rows = vec![Row { key: None, name: "(default)".into(), answer: Answer { effect: default, ..Answer::default() }, rules }];
        let mut all = objects(&app.studio.project);
        if self.live {
            // Как в MME: в порядке рисования, а эффекты всего кадра — последними.
            all.sort_by_key(|(id, _)| effects.rank(*id));
        } else {
            all.sort_by_key(|(_, asset)| asset.is_accessory());
        }
        for (id, asset) in all {
            rows.push(Row { key: Some((id, None)), name: file_name(asset), answer: effects.answer(tab, id, asset, None), rules: None });
            if self.open.contains(&id) {
                let count = asset.pmx.materials.len();
                rows.extend(asset.pmx.materials.iter().enumerate().map(|(i, m)| Row {
                    key: Some((id, Some(i))),
                    name: if self.live { branch(i, count, &m.name, &m.name_en) } else { format!("    [{i}] {}", m.name) },
                    answer: effects.answer(tab, id, asset, Some(i)),
                    rules: None,
                }));
            }
        }
        rows
    }

    fn table<'a>(&self, app: &'a mut App) -> &'a mut Table<Id> {
        match &self.tab {
            Tab::Main => &mut app.effects.main,
            Tab::Aside(owner, target) => app.effects.asides.entry((*owner, target.clone())).or_default(),
        }
    }

    fn edited(&mut self, app: &mut App) {
        self.changed = true;
        app.effects.changed = true;
    }

    /// Назначить выбранным строкам эффект; внешний `None` — вернуть то, что было бы само собой.
    fn set(&mut self, app: &mut App, effect: Option<Option<PathBuf>>, rows: &[Row]) {
        for row in rows.iter().filter(|r| self.picked.contains(&r.key) && free(&self.tab, r)) {
            match row.key {
                None => self.table(app).default = effect.clone().flatten(),
                Some((id, part)) => self.table(app).row_mut(&id, part).effect = effect.clone(),
            }
        }
        self.edited(app);
    }

    /// Скрыть или показать выбранное.
    fn toggle(&mut self, app: &mut App, rows: &[Row]) {
        if self.live {
            let shown = !rows.iter().any(|r| r.key.is_some() && self.picked.contains(&r.key) && !r.answer.hidden);
            self.reveal(app, rows, &self.picked.clone(), shown);
            return;
        }
        for row in rows {
            if let Some((id, part)) = row.key.filter(|_| self.picked.contains(&row.key)) {
                self.table(app).row_mut(&id, part).shown = Some(row.answer.hidden);
                self.edited(app);
            }
        }
    }

    /// Галочка. В MME она меняет всё выбранное, если стоит у выбранной строки, а выбор не трогает.
    fn tick(&mut self, app: &mut App, rows: &[Row], key: Key) {
        if !self.live {
            self.picked = BTreeSet::from([key]);
            self.toggle(app, rows);
        } else if let Some(row) = rows.iter().find(|r| r.key == key) {
            let all = if self.picked.contains(&key) { self.picked.clone() } else { BTreeSet::from([key]) };
            self.reveal(app, rows, &all, row.answer.hidden);
        }
    }

    /// Всё перечисленное показать или скрыть. Материал, который стал таким же, как объект, снова следует за ним.
    fn reveal(&mut self, app: &mut App, rows: &[Row], keys: &BTreeSet<Key>, shown: bool) {
        let mut whole = true;
        for row in rows {
            let (Some((id, part)), told) = (row.key, keys.contains(&row.key)) else { continue };
            if part.is_none() {
                whole = if told { shown } else { !row.answer.hidden };
            }
            if told {
                let follows = part.is_some() && whole == shown;
                self.table(app).row_mut(&id, part).shown = (!follows).then_some(shown);
                self.edited(app);
            }
        }
    }

    /// Показаны ли по материалам все объекты, где что-нибудь выбрано.
    fn is_parted(&self) -> bool {
        self.picked.iter().any(Option::is_some) && self.picked.iter().flatten().all(|k| self.open.contains(&k.0))
    }

    /// Показать выбранные объекты по материалам или убрать материалы из списка.
    fn part(&mut self, app: &mut App) {
        let ids: BTreeSet<Id> = self.picked.iter().flatten().map(|k| k.0).collect();
        if !self.live {
            for (id, _) in self.picked.iter().flatten() {
                if !self.open.remove(id) {
                    self.open.insert(*id);
                }
            }
        } else if self.is_parted() {
            // В MME вместе со строками материалов уходит и назначенное им.
            let whole = |key: &(Id, Option<usize>)| key.1.is_none() || !ids.contains(&key.0);
            app.effects.main.rows.retain(|k, _| whole(k));
            app.effects.asides.values_mut().for_each(|t| t.rows.retain(|k, _| whole(k)));
            self.open.retain(|id| !ids.contains(id));
            self.edited(app);
        } else {
            self.open.extend(ids);
        }
        self.picked.retain(|k| k.is_none_or(|k| k.1.is_none()));
    }

    /// Какой объект выбран, если он один.
    fn object(&self) -> Option<Id> {
        let mut ids = self.picked.iter().map(|k| k.map(|k| k.0)).collect::<Vec<_>>();
        ids.dedup();
        if let [Some(id)] = ids[..] { Some(id) } else { None }
    }

    /// Выбранные объекты целиком, чей эффект можно сменить: им MME читает и пишет назначения модели.
    fn whole(&self, rows: &[Row]) -> Vec<Id> {
        let picked = rows.iter().filter(|r| self.picked.contains(&r.key) && free(&self.tab, r));
        picked.filter_map(|r| r.key.filter(|k| k.1.is_none())).map(|k| k.0).collect()
    }

    /// Эффект, который стоит у всех выбранных строк.
    fn common(&self, rows: &[Row]) -> Option<PathBuf> {
        let mut all = rows.iter().filter(|r| self.picked.contains(&r.key) && free(&self.tab, r)).map(|r| &r.answer.effect);
        let first = all.next()?;
        all.all(|e| e == first).then(|| first.clone()).flatten()
    }

    /// Чей код показывает «код эффекта»: первой из выбранных строк.
    #[cfg(windows)]
    fn loaded<'a>(&self, app: &App, rows: &'a [Row]) -> Option<(&'a Path, Id)> {
        let row = rows.iter().find(|r| self.picked.contains(&r.key))?;
        let (path, id) = (row.answer.effect.as_deref()?, row.key?.0);
        app.effects.live.is_loaded(path, id).then_some((path, id))
    }

    fn open(&mut self, app: &mut App, path: &Path) {
        if app.read_effects(path) {
            self.edited(app);
            if self.live {
                self.open.extend(parted(app));
            }
        }
    }

    fn give(&mut self, app: &mut App, rows: &[Row], path: PathBuf) {
        if app.suits_object(&path) {
            self.set(app, Some(Some(path)), rows);
        }
    }

    /// Файлы, брошенные на окно: назначения сцены или эффект для выбранных строк.
    fn catch(&mut self, app: &mut App, ui: &Ui, rows: &[Row]) {
        self.place = ui.max_rect().expand(12.0);
        if !sabi_ui::pane::is_apart(ui.ctx()) && !catches_at(self, ui.ctx()) {
            return;
        }
        let files: Vec<PathBuf> = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
        let path = match &files[..] {
            [] => return,
            [path] => path.clone(),
            _ => return app.inform(crate::app::MME, t!("Можно бросить только один файл.")),
        };
        let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        match extension.as_str() {
            "emm" => self.open(app, &path),
            "fx" | "fxm" | "fxsub" if !rows.iter().any(|r| self.picked.contains(&r.key) && free(&self.tab, r)) => {}
            "fx" | "fxm" | "fxsub" => self.give(app, rows, path),
            _ => app.inform(crate::app::MME, t!("Бросьте файл .fx или .emm.")),
        }
    }

    fn act(&mut self, app: &mut App, rows: &[Row], act: Act) {
        let one = if self.live { self.whole(rows).first().copied() } else { self.object() };
        let asset = one.and_then(|id| objects(&app.studio.project).into_iter().find(|o| o.0 == id).map(|o| o.1.clone()));
        match act {
            Act::Open => {
                if let Some(path) = app.pick("emm", t!("открыть назначения сцены"), &["emm"]) {
                    self.open(app, &path);
                }
            }
            Act::Save => {
                let name = app.path.as_deref().map_or_else(|| "scene.emm".into(), |p| files::name(&p.with_extension("emm")));
                if let Some(path) = app.pick_new("emm", t!("сохранить назначения сцены"), &name, &["emm"])
                    && let Err(e) = app.effects.write(&path, &app.studio.project)
                {
                    app.fail(e);
                }
            }
            Act::OpenModel => {
                let ids = if self.live { self.whole(rows) } else { self.object().into_iter().collect() };
                if !ids.is_empty()
                    && let Some(path) = app.pick("emd", t!("открыть назначения модели"), &["emd"])
                    && let Some(bytes) = app.mapping_file(&path)
                {
                    let mut missing = BTreeSet::new();
                    for id in ids {
                        let table = self.table(app);
                        table.rows.retain(|k, _| k.0 != id);
                        crate::effects::take(table, id, &pmx_effect::read_emd(&bytes), &path);
                        let files = own_rows(table, id).into_iter().filter_map(|(_, e)| e.effect.flatten());
                        missing.extend(files.filter(|p| !p.is_file()));
                        self.open.insert(id);
                    }
                    self.edited(app);
                    if app.is_legacy() {
                        app.tell_missing(&missing);
                    }
                }
            }
            Act::SaveModel => {
                let (Some(id), Some(asset)) = (one, asset) else { return };
                let name = files::name(&asset.path.with_extension("emd"));
                if let Some(path) = app.pick_new("emd", t!("сохранить назначения модели"), &name, &["emd"]) {
                    let emd = crate::effects::give(self.table(app), id, &path);
                    if let Err(e) = mmd_format::write_file(&path, &pmx_effect::write_emd(&emd)) {
                        app.fail(t!("не удалось сохранить: {}", e));
                    }
                }
            }
            Act::Set => {
                if let Some(path) = app.pick_effect(self.common(rows).as_deref()) {
                    self.give(app, rows, path);
                }
            }
            Act::Remove => self.set(app, Some(None), rows),
            Act::Reset => self.set(app, None, rows),
            Act::Toggle => self.toggle(app, rows),
            Act::Tick(key) => self.tick(app, rows, key),
            Act::Parts => self.part(app),
            Act::Code =>
            {
                #[cfg(windows)]
                if let Some(text) = self.loaded(app, rows).and_then(|(path, id)| app.effects.live.code(path, id)) {
                    app.dialogs.push(crate::dialogs::Dialog::EffectCode(text));
                }
            }
            Act::Trust => app.settings.effects_unchecked ^= true,
        }
    }

    /// Правая кнопка в прежнем виде, как в любом списке Windows: чужую строку выбирает, а мимо строк снимает выбор.
    fn point(&mut self, key: Option<Key>) {
        match key {
            Some(key) if self.picked.contains(&key) => {}
            Some(key) => (self.picked, self.anchor) = (BTreeSet::from([key]), key),
            None => self.picked.clear(),
        }
    }

    /// Щелчок по строке: с Ctrl добавляет её к выбору, с Shift берёт все до неё.
    fn click(&mut self, rows: &[Row], i: usize, modifiers: egui::Modifiers) {
        let key = rows[i].key;
        if modifiers.shift
            && let Some(from) = rows.iter().position(|r| r.key == self.anchor)
        {
            self.picked = rows[from.min(i)..=from.max(i)].iter().map(|r| r.key).collect();
            return;
        }
        if !modifiers.command {
            self.picked.clear();
        }
        if !self.picked.remove(&key) {
            self.picked.insert(key);
        }
        self.anchor = key;
    }
}

/// Строка материала: ветка дерева, как в MME. Имя там то, что на языке программы, а вместо пустого — номер.
fn branch(i: usize, count: usize, name: &str, english: &str) -> String {
    let name = if crate::i18n::prefers_english() { english } else { name };
    let name = if name.is_empty() { t!("часть{}", i) } else { name.to_owned() };
    format!("  {} {i}: {name}", if i + 1 == count { "`--" } else { "|--" })
}

fn catches_at(m: &Mapping, ctx: &egui::Context) -> bool {
    ctx.input(|i| i.pointer.latest_pos()).is_some_and(|p| m.place.contains(p))
}

/// Бросают ли файлы на окно назначений, когда оно внутри главного: отдельное окно получает их само.
pub fn catches(app: &App, ctx: &egui::Context) -> bool {
    let over = |d: &crate::dialogs::Dialog| matches!(d, crate::dialogs::Dialog::Effects(m) if catches_at(m, ctx));
    !sabi_ui::pane::is_apart(ctx) && app.dialogs.iter().any(over)
}

/// Строки одного объекта.
fn own_rows(table: &Table<Id>, id: Id) -> Vec<((Id, Option<usize>), Entry)> {
    table.rows.range((id, None)..).take_while(|(k, _)| k.0 == id).map(|(k, e)| (*k, e.clone())).collect()
}

/// Объекты, где что-нибудь сказано о материалах.
fn parted(app: &App) -> BTreeSet<Id> {
    let asides = app.effects.asides.values().flat_map(|t| t.rows.keys());
    app.effects.main.rows.keys().chain(asides).filter(|k| k.1.is_some()).map(|k| k.0).collect()
}

/// Можно ли сменить эффект строки. Эффект всего кадра объект приносит сам, а «для всех» в стороннем кадре решает эффект.
fn free(tab: &Tab, row: &Row) -> bool {
    !row.answer.scene && (row.key.is_some() || *tab == Tab::Main)
}

/// Путь для показа: от папки MMD, если файл в ней.
pub fn short(path: &Path) -> String {
    let base = path.ancestors().skip(1).find(|p| p.join("UserFile").is_dir());
    base.and_then(|b| path.strip_prefix(b).ok()).unwrap_or(path).display().to_string()
}

/// Что можно сделать с выбранным.
#[derive(Clone, Copy)]
struct Can {
    /// Сменить эффект.
    set: bool,
    /// Скрыть или показать.
    hide: bool,
    /// Показать по материалам.
    part: bool,
    parted: bool,
}

/// Пункт меню. В прежнем виде у него, как у меню Windows, есть буква, которая его выбирает.
fn item(ui: &mut Ui, legacy: bool, on: bool, text: &str, letter: egui::Key) -> bool {
    let text = if legacy { format!("{text}({})", letter.name()) } else { text.to_owned() };
    let typed = legacy && on && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, letter));
    let chosen = ui.add_enabled(on, egui::Button::new(text)).clicked() || typed;
    if chosen {
        ui.close();
    }
    chosen
}

fn marked(on: bool, text: &str) -> String {
    if on { format!("✔ {text}") } else { text.to_owned() }
}

/// Меню «правка»; в прежнем виде оно же открывается правой кнопкой.
fn edit_menu(ui: &mut Ui, legacy: bool, can: Can, act: &mut Option<Act>) {
    use egui::Key;
    let parts = marked(can.parted, t!("показать по материалам"));
    let items = [
        (can.set, if legacy { t!("назначить файл эффекта") } else { t!("назначить эффект") }, Key::F, Act::Set),
        (can.set, t!("убрать эффект"), Key::N, Act::Remove),
        (can.hide, t!("скрыть или показать"), Key::H, Act::Toggle),
        (can.set, t!("вернуть как было задумано"), Key::R, Act::Reset),
        (can.part, &parts, Key::E, Act::Parts),
    ];
    for (on, text, letter, what) in items {
        if let Act::Parts = what {
            ui.separator();
        }
        if item(ui, legacy, on, text, letter) {
            *act = Some(what);
        }
    }
}

/// Содержимое окна. `false` — пора закрыть.
pub fn show(app: &mut App, ui: &mut Ui, m: &mut Mapping) -> bool {
    if m.live && m.scene != app.effects.scene {
        // Открыли другой проект: прежние номера объектов ничего не значат.
        *m = Mapping { split: m.split, wide: m.wide, ..Mapping::new(app) };
    }
    if m.live {
        m.follow(app);
        return work(app, ui, m);
    }
    m.kept.swap(app);
    let keep = work(app, ui, m);
    m.kept.swap(app);
    keep
}

fn work(app: &mut App, ui: &mut Ui, m: &mut Mapping) -> bool {
    let classic = app.settings.look == Look::Legacy;
    if classic {
        *ui.visuals_mut() = egui::Visuals::light();
        ui.visuals_mut().override_text_color = Some(Color32::BLACK);
        ui.style_mut().override_font_id = Some(crate::theme::dialog(12.0));
    }
    let tabs = app.effects.tabs(&app.studio.project);
    if !tabs.iter().any(|t| t.0 == m.tab) {
        m.tab = Tab::Main;
    }
    let rows = m.rows(app);
    if m.live {
        m.catch(app, ui, &rows);
    }
    let present: BTreeSet<Key> = rows.iter().map(|r| r.key).collect();
    m.picked.retain(|k| present.contains(k));
    let free = rows.iter().any(|r| m.picked.contains(&r.key) && free(&m.tab, r));
    let seen = m.picked.iter().any(Option::is_some);
    let one = m.object().is_some();
    let whole = m.whole(&rows).len();
    let (read, write) = if m.live { (whole > 0, whole == 1) } else { (one, one) };
    let can = Can { set: free, hide: seen, part: if m.live { free } else { one }, parted: m.live && m.is_parted() };
    let mut act = None;
    let mut keep = true;
    // Список занимает всё, что остаётся между вкладками и кнопками.
    let place = ui.available_rect_before_wrap();
    let place = Rect::from_min_size(place.min, place.size().max(vec2(420.0, 260.0)));
    ui.allocate_rect(place, Sense::hover());
    let inside = place.shrink2(vec2(12.0, 0.0));
    let low = if classic { 74.0 } else { 40.0 };
    let foot = Rect::from_min_max(pos2(inside.left(), place.bottom() - low), inside.max - vec2(0.0, 8.0));
    let top = Rect::from_min_max(inside.min, pos2(inside.right(), foot.top()));
    let child = |ui: &mut Ui, rect: Rect, name: &str| ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt(name));
    {
        let ui = &mut child(ui, top, "верх окна назначения");
        egui::MenuBar::new().ui(ui, |ui| {
            use egui::Key;
            let mut entry = |ui: &mut Ui, on: bool, text: &str, letter: Key, what: Act| {
                if item(ui, classic, on, text, letter) {
                    act = Some(what);
                }
            };
            ui.menu_button(format!("{}(F)", t!("файл")), |ui| {
                entry(ui, true, t!("открыть назначения сцены"), Key::O, Act::Open);
                entry(ui, true, t!("сохранить назначения сцены"), Key::S, Act::Save);
                ui.separator();
                entry(ui, read, t!("открыть назначения модели"), Key::M, Act::OpenModel);
                entry(ui, write, t!("сохранить назначения модели"), Key::N, Act::SaveModel);
                ui.separator();
                if item(ui, classic, true, t!("закрыть"), Key::C) {
                    if m.live {
                        m.apply(app);
                    }
                    keep = false;
                }
            });
            ui.menu_button(format!("{}(E)", t!("правка")), |ui| {
                edit_menu(ui, classic, can, &mut act);
            });
            #[cfg(windows)]
            if classic {
                ui.menu_button(format!("{}(T)", t!("сервис")), |ui| {
                    if item(ui, true, m.loaded(app, &rows).is_some(), t!("код эффекта"), Key::D) {
                        act = Some(Act::Code);
                    }
                    ui.separator();
                    if item(ui, true, true, &marked(app.settings.effects_unchecked, t!("не проверять видеокартой")), Key::S)
                    {
                        act = Some(Act::Trust);
                    }
                });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Отдельное окно разворачивает сама Windows.
                if sabi_ui::pane::is_apart(ui.ctx()) {
                    return;
                }
                let text = if m.wide { t!("вернуть размер") } else { t!("развернуть") };
                m.wide ^= ui.button(text).clicked();
            });
        });
        ui.add_space(4.0);
        strip(ui, m, &tabs);
        let about = tabs.iter().find(|t| t.0 == m.tab).map_or("", |t| t.1.as_str());
        egui::Frame::NONE.fill(ui.visuals().faint_bg_color).inner_margin(6.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(if about.trim().is_empty() { " " } else { about.trim() }).wrap());
        });
        ui.add_space(3.0);
        list(ui, m, &rows, can, &mut act);
    }
    if classic {
        let ui = &mut child(ui, foot, "низ окна назначения");
        let (chosen, done) = buttons(ui, foot, can, m.changed);
        act = chosen.or(act);
        if let Some(Done::Ok | Done::Apply) = done {
            m.apply(app);
        }
        keep &= matches!(done, None | Some(Done::Apply));
    } else {
        let ui = &mut child(ui, foot, "низ окна назначения");
        ui.horizontal_centered(|ui| {
            for (on, text, what) in
                [(free, t!("назначить"), Act::Set), (free, t!("убрать"), Act::Remove), (seen, t!("скрыть или показать"), Act::Toggle)]
            {
                if ui.add_enabled(on, egui::Button::new(text)).clicked() {
                    act = Some(what);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = |text: &str| egui::Button::new(text.to_owned()).min_size(vec2(64.0, 0.0));
                let apply = ui.add_enabled(m.changed, button(t!("применить"))).clicked();
                keep &= !ui.add(button(t!("отмена"))).clicked();
                let done = ui.add(button(t!("ОК"))).clicked();
                if apply || done {
                    m.apply(app);
                }
                keep &= !done;
            });
        });
    }
    if let Some(act) = act {
        m.act(app, &rows, act);
        // Сцена может быть в другом окне.
        ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
    }
    keep
}

/// Чем закончили работу с окном.
enum Done {
    Ok,
    Cancel,
    Apply,
}

/// Низ окна, как его расставляет MME: слева в рамке дела с выбранным, справа — судьба правок.
fn buttons(ui: &mut Ui, foot: Rect, can: Can, changed: bool) -> (Option<Act>, Option<Done>) {
    let size = vec2(75.0, 23.0);
    let (mut act, mut done) = (None, None);
    let group = Rect::from_min_size(foot.min + vec2(2.0, 2.0), vec2(12.0, 55.0));
    let mut x = group.right();
    let mut places = Vec::new();
    for (on, text, what) in
        [(can.set, t!("назначить"), Act::Set), (can.set, t!("убрать"), Act::Remove), (can.hide, t!("скрыть/показать"), Act::Toggle)]
    {
        // Русские слова длиннее: кнопка растёт вместе со своим.
        let words = ui.painter().layout_no_wrap(text.to_owned(), crate::theme::dialog(12.0), Color32::BLACK).size().x;
        let place = Rect::from_min_size(pos2(x, group.top() + 20.0), vec2(size.x.max(words + 10.0), size.y));
        x = place.right() + 6.0;
        places.push((place, on, text, what));
    }
    crate::sheets::group(ui, group.with_max_x(x + 6.0), t!("выбранные строки"));
    for (place, on, text, what) in places {
        if ui.add_enabled_ui(on, |ui| ui.put(place, egui::Button::new(text).wrap_mode(egui::TextWrapMode::Extend))).inner.clicked() {
            act = Some(what);
        }
    }
    let row = [(true, t!("ОК"), Done::Ok), (true, t!("отмена"), Done::Cancel), (changed, t!("применить"), Done::Apply)];
    for (i, (on, text, what)) in row.into_iter().enumerate() {
        let right = foot.right() - 81.0 * (2 - i) as f32;
        let place = Rect::from_min_size(pos2(right - size.x, foot.bottom() - size.y), size);
        if ui.add_enabled_ui(on, |ui| ui.put(place, egui::Button::new(text).wrap_mode(egui::TextWrapMode::Extend))).inner.clicked() {
            done = Some(what);
        }
    }
    (act, done)
}

/// Вкладки кадров одной строкой. Если не поместились, по краям появляются стрелки, как в MME.
fn strip(ui: &mut Ui, m: &mut Mapping, tabs: &[(Tab, String)]) {
    let name = |tab: &Tab| if let Tab::Aside(_, target) = tab { target.clone() } else { "Main".to_owned() };
    let font = ui.style().override_font_id.clone().unwrap_or_else(|| egui::TextStyle::Body.resolve(ui.style()));
    let names: Vec<_> =
        tabs.iter().map(|(tab, _)| ui.painter().layout_no_wrap(name(tab), font.clone(), ui.visuals().text_color())).collect();
    let (height, pad, arrows) = (22.0, 9.0, 40.0);
    let whole: f32 = names.iter().map(|n| n.size().x + 2.0 * pad).sum();
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let tight = whole > outer.width();
    let place = if tight { outer.with_max_x(outer.right() - arrows) } else { outer };
    let most = (whole - place.width()).max(0.0);
    if ui.rect_contains_pointer(outer) {
        m.scroll -= ui.input(|i| i.smooth_scroll_delta().x + i.smooth_scroll_delta().y);
    }
    if tight {
        for (i, (text, by)) in [("<", -120.0), (">", 120.0)].into_iter().enumerate() {
            let at = Rect::from_min_size(pos2(place.right() + 2.0 + 19.0 * i as f32, outer.top()), vec2(18.0, height));
            if ui.put(at, egui::Button::new(text)).clicked() {
                m.scroll += by;
            }
        }
    }
    m.scroll = m.scroll.clamp(0.0, most);
    let painter = ui.painter().with_clip_rect(place.expand2(vec2(0.0, 1.0)));
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    painter.hline(place.x_range(), place.bottom(), line);
    let mut x = place.left() - m.scroll;
    for ((tab, _), text) in tabs.iter().zip(names) {
        let rect = Rect::from_min_size(pos2(x, place.top()), vec2(text.size().x + 2.0 * pad, height));
        x = rect.right();
        let seen = rect.intersect(place);
        if !seen.is_positive() {
            continue;
        }
        let response = ui.interact(seen, ui.scope_id().with(("вкладка кадра", tab)), Sense::click());
        let on = m.tab == *tab;
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, name(tab)));
        if on {
            painter.rect_filled(rect, CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }, ui.visuals().extreme_bg_color);
            painter.line_segment([rect.left_bottom(), rect.left_top()], line);
            painter.hline(rect.x_range(), rect.top(), line);
            painter.line_segment([rect.right_top(), rect.right_bottom()], line);
        } else if response.hovered() {
            painter.rect_filled(rect, CornerRadius::same(3), ui.visuals().widgets.hovered.weak_bg_fill.gamma_multiply(0.5));
        }
        painter.galley(rect.center() - 0.5 * text.size(), text, ui.visuals().text_color());
        if response.clicked() {
            m.tab = tab.clone();
            // Выбранная вкладка показывается целиком.
            m.scroll += (rect.right() - place.right()).max(0.0) - (place.left() - rect.left()).max(0.0);
        }
    }
}

fn list(ui: &mut Ui, m: &mut Mapping, rows: &[Row], can: Can, act: &mut Option<Act>) {
    let height = 17.0;
    let wide = ui.available_width();
    let split = (wide * m.split).min(wide - 80.0).max(80.0);
    let (outer, _) = ui.allocate_exact_size(vec2(wide, ui.available_height().max(60.0)), Sense::hover());
    let visuals = ui.visuals().clone();
    ui.painter().rect(outer, 0.0, visuals.extreme_bg_color, visuals.widgets.noninteractive.bg_stroke, StrokeKind::Inside);
    let line = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color.gamma_multiply(0.6));
    let head = Rect::from_min_size(outer.min + vec2(1.0, 1.0), vec2(wide - 2.0, height + 3.0));
    let font = egui::TextStyle::Body.resolve(ui.style());
    let font = ui.style().override_font_id.clone().unwrap_or(font);
    for (x, text) in [(7.0, t!("объект")), (split + 7.0, t!("файл эффекта"))] {
        ui.painter().text(head.left_center() + vec2(x, 0.0), egui::Align2::LEFT_CENTER, text, font.clone(), visuals.text_color());
    }
    ui.painter().hline(head.x_range(), head.bottom(), line);
    let place = Rect::from_min_max(pos2(outer.left() + 1.0, head.bottom() + 1.0), outer.max - vec2(1.0, 1.0));
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(place).id_salt("назначения"));
    inner.spacing_mut().item_spacing.y = 0.0;
    if m.live {
        let blank = inner.interact(place, inner.scope_id().with("пустое место"), Sense::click());
        if blank.secondary_clicked() {
            m.point(None);
        }
        blank.context_menu(|ui| edit_menu(ui, true, can, act));
    }
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(&mut inner, height, rows.len(), |ui, range| {
        for i in range {
            let row = &rows[i];
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
            let fixed = !free(&m.tab, row);
            let effect = match (&row.answer.effect, &row.rules) {
                (Some(path), _) => short(path),
                (None, Some(rules)) => rules.clone(),
                (None, None) => "(none)".to_owned(),
            };
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {effect}", row.name.trim())));
            if m.picked.contains(&row.key) {
                ui.painter().rect_filled(rect, 0.0, visuals.selection.bg_fill.gamma_multiply(0.45));
            } else if response.hovered() {
                ui.painter().rect_filled(rect, 0.0, visuals.widgets.hovered.weak_bg_fill.gamma_multiply(0.4));
            }
            let mut x = 7.0;
            if row.key.is_some() {
                let tick = Rect::from_center_size(rect.left_center() + vec2(12.0, 0.0), vec2(13.0, 13.0));
                let indent = if !m.live && row.key.is_some_and(|k| k.1.is_some()) { 14.0 } else { 0.0 };
                let tick = tick.translate(vec2(indent, 0.0));
                x = 23.0 + indent;
                let on = !row.answer.hidden;
                let fill = if on { Color32::from_rgb(0, 95, 184) } else { visuals.extreme_bg_color };
                ui.painter().rect(tick, CornerRadius::same(3), fill, Stroke::new(1.0, visuals.weak_text_color()), StrokeKind::Inside);
                if on {
                    let c = tick.center();
                    let points = [c + vec2(-3.0, 0.0), c + vec2(-1.0, 2.5), c + vec2(3.5, -2.5)];
                    points.windows(2).for_each(|p| {
                        ui.painter().line_segment([p[0], p[1]], Stroke::new(1.5, Color32::WHITE));
                    });
                }
                let mark = ui.interact(tick.expand(2.0), response.id.with("галочка"), Sense::click());
                mark.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, row.name.trim()));
                if mark.clicked() {
                    *act = Some(Act::Tick(row.key));
                }
            }
            let text = |x: f32, right: f32, text: &str, color: Color32| {
                let text = egui::WidgetText::from(RichText::new(text).font(font.clone()).color(color));
                let galley = text.into_galley(ui, Some(egui::TextWrapMode::Truncate), right - x, egui::TextStyle::Body);
                ui.painter().galley(rect.left_center() + vec2(x, -0.5 * galley.size().y), galley, color);
            };
            text(x, split, if m.live { &row.name } else { row.name.trim() }, visuals.text_color());
            if fixed && !m.picked.contains(&row.key) {
                ui.painter().rect_filled(rect.with_min_x(rect.left() + split), 0.0, visuals.faint_bg_color);
            }
            text(split + 7.0, rect.width() - 4.0, &effect, if fixed { visuals.weak_text_color() } else { visuals.text_color() });
            ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, line.color.gamma_multiply(0.5)));
            if response.double_clicked() && !fixed {
                m.picked = BTreeSet::from([row.key]);
                *act = Some(Act::Set);
            } else if response.clicked() {
                m.click(rows, i, ui.input(|i| i.modifiers));
            }
            if m.live {
                if response.secondary_clicked() {
                    m.point(Some(row.key));
                }
                response.context_menu(|ui| edit_menu(ui, true, can, act));
            }
            let response = response.on_hover_cursor(CursorIcon::Default);
            if row.answer.scene && !m.live {
                response.on_hover_text(t!("Эффект всего кадра приходит вместе с файлом: сменить его нельзя, а выключить можно галочкой."));
            }
        }
    });
    ui.painter().vline(outer.left() + split, outer.y_range(), line);
    let grip = Rect::from_center_size(pos2(outer.left() + split, head.center().y), vec2(8.0, head.height()));
    let grip = ui.interact(grip, ui.scope_id().with("граница колонок"), Sense::drag()).on_hover_cursor(CursorIcon::ResizeHorizontal);
    if let Some(p) = grip.interact_pointer_pos() {
        m.split = ((p.x - outer.left()) / wide).clamp(0.1, 0.9);
    }
}

/// Журнал MME: всё, что было с эффектами с самого запуска. `false` — его закрыли.
pub fn journal(app: &mut App, ui: &mut Ui) -> bool {
    #[cfg(windows)]
    app.effects.introduce();
    listing(ui, &app.effects.log)
}

/// Окно MME с длинным текстом: он открывается с конца и только читается. `false` — пора закрыть.
pub fn listing(ui: &mut Ui, text: &str) -> bool {
    *ui.visuals_mut() = egui::Visuals::light();
    ui.visuals_mut().override_text_color = Some(Color32::BLACK);
    ui.style_mut().override_font_id = Some(crate::theme::dialog(12.0));
    let whole = ui.available_rect_before_wrap();
    let whole = Rect::from_min_size(whole.min, whole.size().max(vec2(200.0, 100.0)));
    ui.allocate_rect(whole, Sense::hover());
    let paper = Rect::from_min_size(whole.min + vec2(8.0, 8.0), whole.size() - vec2(16.0, 42.0));
    ui.painter().rect(paper, 0.0, Color32::WHITE, Stroke::new(1.0, Color32::from_gray(130)), StrokeKind::Inside);
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(paper.shrink(2.0)).id_salt("текст журнала"));
    egui::ScrollArea::vertical().auto_shrink(false).stick_to_bottom(true).show(&mut inner, |ui| {
        let mut text = text;
        let edit = egui::TextEdit::multiline(&mut text).frame(egui::Frame::NONE);
        ui.add(edit.desired_width(f32::INFINITY).margin(vec2(3.0, 1.0)));
    });
    let button = Rect::from_min_size(pos2(whole.center().x - 38.0, whole.bottom() - 29.0), vec2(76.0, 23.0));
    !ui.put(button, egui::Button::new(t!("закрыть"))).clicked()
}

/// Что не удалось эффектам.
pub fn log(app: &mut App, ui: &mut Ui) {
    #[cfg(windows)]
    let lines = app.effects.live.problems();
    #[cfg(not(windows))]
    let lines = {
        let _ = &app;
        vec![t!("Эффекты .fx работают только в Windows: им нужен Direct3D 9.").to_owned()]
    };
    let height = (ui.available_height() - 34.0).max(60.0);
    egui::ScrollArea::vertical().max_height(height).auto_shrink(false).show(ui, |ui| {
        if lines.is_empty() {
            ui.label(t!("Замечаний нет."));
        }
        for line in &lines {
            ui.add(egui::Label::new(line).wrap());
            ui.separator();
        }
    });
    if ui.button(t!("скопировать")).clicked() {
        ui.ctx().copy_text(lines.join("\n"));
    }
}
