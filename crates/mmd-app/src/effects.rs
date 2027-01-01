//! Эффекты MikuMikuEffect: что кому назначено и файлы назначений. Рисует кадр `pmx-effect`.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mmd_scene::{Asset, Id, Project};
use pmx_effect::{Emd, Emm, EmmAside, Table};

/// Кадр, для которого назначаются эффекты: основной или сторонний кадр чьего-то эффекта.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tab {
    Main,
    Aside(Id, String),
}

/// Чем рисуется объект или его материал.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub effect: Option<PathBuf>,
    pub hidden: bool,
    /// Эффект всего кадра: он пришёл вместе с файлом. Сменить его нельзя, а выключить можно.
    pub scene: bool,
}

pub struct Effects {
    pub on: bool,
    pub main: Table<Id>,
    /// То, что человек назначил в сторонних кадрах; остальное решает сам эффект.
    pub asides: BTreeMap<(Id, String), Table<Id>>,
    /// Назначения поменяли после сохранения.
    pub changed: bool,
    /// Растёт, когда сцену меняют на другую: номера объектов там начинаются заново.
    pub scene: u32,
    /// Ход работы с самого запуска, как его пишет MME.
    pub log: String,
    /// Видеокарта в журнале уже названа.
    met: bool,
    #[cfg(windows)]
    pub(crate) live: crate::effect_frame::Live,
}

/// Чего не хватило файлу назначений.
#[derive(Default)]
pub struct Lost {
    /// Объекты сцены, о которых файл не говорит.
    pub objects: Vec<String>,
    /// Эффекты, которых нет на диске.
    pub files: BTreeSet<PathBuf>,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            on: true,
            main: Table::default(),
            asides: BTreeMap::new(),
            changed: false,
            scene: 0,
            log: "MikuMikuEffect  ver.0.37\n\n".to_owned(),
            met: false,
            #[cfg(windows)]
            live: crate::effect_frame::Live::default(),
        }
    }
}

/// Имя эффекта из имени вида «модель[эффект.fx]»: так его ищет MME.
fn named_inside(stem: &str) -> Option<String> {
    let ends = stem.match_indices(".fx]").map(|m| m.0);
    let mut names = ends.filter_map(|end| Some(&stem[stem[..end].rfind('[')? + 1..end]));
    names.find(|name| !name.is_empty()).map(|name| format!("{name}.fx"))
}

/// Все объекты в порядке рисования.
pub fn objects(project: &Project) -> Vec<(Id, &Arc<Asset>)> {
    let split = project.settings.accessories_after.min(project.accessories.len());
    let accessory = |a: &'_ mmd_scene::Accessory| a.id;
    let (before, after) = project.accessories.split_at(split);
    let mut all: Vec<_> = before.iter().map(|a| (accessory(a), &a.asset)).collect();
    all.extend(project.models.iter().map(|m| (m.id, &m.asset)));
    all.extend(after.iter().map(|a| (accessory(a), &a.asset)));
    all
}

/// Имя файла объекта: по нему объект узнают эффекты.
pub fn file_name(asset: &Asset) -> String {
    asset.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

impl Effects {
    pub fn clear(&mut self) {
        (self.main, self.asides, self.changed) = (Table::default(), BTreeMap::new(), false);
        self.scene += 1;
        self.forget();
    }

    /// Собрать все эффекты заново и перечитать их картинки.
    pub fn forget(&mut self) {
        #[cfg(windows)]
        {
            self.live.unload(|_| false);
            self.keep_story();
            self.live = crate::effect_frame::Live::default();
        }
    }

    /// Назвать в журнале видеокарту: MME делает это при запуске, а мы — когда она впервые нужна.
    #[cfg(windows)]
    pub(crate) fn introduce(&mut self) {
        if !std::mem::replace(&mut self.met, true)
            && let Some(about) = pmx_effect::about_device()
        {
            self.log += &format!("{about}\n");
        }
    }

    /// Дописать в журнал то, что случилось с эффектами.
    #[cfg(windows)]
    pub(crate) fn keep_story(&mut self) {
        self.log += &std::mem::take(&mut self.live.story);
    }

    /// Назначен ли хоть один эффект: без них сцену рисует обычный вид.
    pub fn any(&self) -> bool {
        self.on && (self.main.default.is_some() || self.main.rows.values().any(|e| matches!(e.effect, Some(Some(_)))))
    }

    /// Рисуют ли сцену эффекты; без них её рисует обычный вид.
    pub fn draw_all(&self, wireframe: bool) -> bool {
        #[cfg(windows)]
        {
            self.any() && !wireframe && self.live.is_well()
        }
        #[cfg(not(windows))]
        {
            let _ = wireframe;
            false
        }
    }

    pub fn table(&self, tab: &Tab) -> Option<&Table<Id>> {
        match tab {
            Tab::Main => Some(&self.main),
            Tab::Aside(owner, target) => self.asides.get(&(*owner, target.clone())),
        }
    }

    /// Эффекты нового объекта, как в MME: из `.emd` рядом с ним, иначе из `.fx`, названного в скобках, иначе из
    /// одноимённого `.fx`. Того, что в скобках, может и не быть: тогда об этом скажет загрузка.
    pub fn adopt(&mut self, id: Id, asset: &Asset) {
        bring(&mut self.main, id, asset);
    }

    /// Что назначено человеком. `None` — для этого кадра ничего не сказано, и решает эффект.
    pub fn chosen(&self, tab: &Tab, id: Id, part: Option<usize>) -> Option<Answer> {
        told(self.table(tab)?, id, part)
    }

    /// Что человек сказал о видимости. Слово о материале, как в MME, важнее слова об объекте.
    pub fn said_shown(&self, tab: &Tab, id: Id, part: Option<usize>) -> Option<bool> {
        said_shown(self.table(tab)?, id, part)
    }

    /// Чем объект рисуется на самом деле.
    pub fn answer(&self, tab: &Tab, id: Id, asset: &Asset, part: Option<usize>) -> Answer {
        let mut answer = self.chosen(tab, id, part);
        #[cfg(windows)]
        if let Tab::Aside(owner, target) = tab
            && answer.as_ref().is_none_or(|a| a.hidden && a.effect.is_none())
            && let Some(mut rule) = self.live.rule(*owner, target, id, &file_name(asset), part)
        {
            rule.hidden &= self.said_shown(tab, id, part) != Some(true);
            answer.get_or_insert(rule);
        }
        let _ = asset;
        let mut answer = answer.unwrap_or_default();
        answer.scene = self.is_scene(id);
        answer
    }

    /// Сколько эффектов ещё собирается.
    pub fn building(&self) -> usize {
        #[cfg(windows)]
        return self.live.building + self.live.pending;
        #[cfg(not(windows))]
        0
    }

    /// Обрабатывает ли эффект объекта весь кадр.
    pub fn is_scene(&self, id: Id) -> bool {
        #[cfg(windows)]
        if let Some(path) = self.chosen(&Tab::Main, id, None).and_then(|a| a.effect) {
            return self.live.is_scene(&path);
        }
        let _ = id;
        false
    }

    /// Место объекта в списке MME: сначала обычные, потом с эффектами до модели и последними — с эффектами кадра.
    pub fn rank(&self, id: Id) -> u8 {
        #[cfg(windows)]
        if let Some(path) = self.chosen(&Tab::Main, id, None).and_then(|a| a.effect) {
            return self.live.order(&path).map_or(0, |order| match order {
                pmx_effect::Order::Object => 0,
                pmx_effect::Order::Before => 1,
                pmx_effect::Order::After => 2,
            });
        }
        let _ = id;
        0
    }

    /// Сторонние кадры всех эффектов сцены: чей, имя цели и описание автора.
    pub fn tabs(&self, project: &Project) -> Vec<(Tab, String)> {
        #[allow(unused_mut)]
        let mut tabs = vec![(Tab::Main, "Main Render Target".to_owned())];
        #[cfg(windows)]
        for (id, _) in objects(project) {
            // Выключенный эффект кадра не рисует и сторонних.
            if self.is_scene(id) && self.chosen(&Tab::Main, id, None).is_some_and(|a| a.hidden) {
                continue;
            }
            let parts = self.main.rows.range((id, None)..).take_while(|((i, _), _)| *i == id).map(|((_, part), _)| *part);
            for part in std::iter::once(None).chain(parts) {
                let Some(path) = self.chosen(&Tab::Main, id, part).and_then(|a| a.effect) else { continue };
                for (target, about) in self.live.asides(&path) {
                    let tab = Tab::Aside(id, target);
                    // Эффект, назначенный многим объектам, просит кадр один раз.
                    let seen = |(t, _): &(Tab, String)| match (t, &tab) {
                        (Tab::Aside(a, x), Tab::Aside(b, y)) => x == y && (a == b || !self.is_scene(*a) && !self.is_scene(*b)),
                        _ => false,
                    };
                    if !tabs.iter().any(seen) {
                        tabs.push((tab, about));
                    }
                }
            }
        }
        let _ = project;
        tabs
    }

    // ─────────────── файл .emm ───────────────

    /// Взять назначения сцены из файла `path` с таким содержимым.
    pub fn read(&mut self, path: &Path, bytes: &[u8], project: &Project) -> Lost {
        let emm = pmx_effect::read_emm(bytes);
        // Объекты узнаются по пути; одинаковые идут в том же порядке, что и в файле.
        let mut free = objects(project);
        let mut names: BTreeMap<String, Id> = BTreeMap::new();
        let mut roots: Vec<PathBuf> = Vec::new();
        for exact in [true, false] {
            for (name, file) in emm.objects.iter().filter(|(_, f)| f.file_name().is_some()) {
                if names.contains_key(name) {
                    continue;
                }
                let same = |(_, asset): &(Id, &Arc<Asset>)| {
                    asset.is_accessory() == name.starts_with("Acs")
                        && if exact { file_root(&asset.path, file).is_some() } else { asset.path.file_name() == file.file_name() }
                };
                if let Some(i) = free.iter().position(same) {
                    let (id, asset) = free.remove(i);
                    names.insert(name.clone(), id);
                    roots.extend(file_root(&asset.path, file).filter(|r| !roots.contains(r)));
                }
            }
        }
        roots.extend(path.ancestors().skip(1).map(Path::to_owned));
        let files = RefCell::default();
        let place = |file: &PathBuf| {
            roots.iter().map(|r| r.join(file)).find(|p| p.is_file()).unwrap_or_else(|| {
                let path = roots[0].join(file);
                BTreeSet::insert(&mut files.borrow_mut(), path.clone());
                path
            })
        };
        let convert = |table: &Table<String>| {
            let mut table = table.rename(|name| names.get(name).copied());
            table.default = table.default.as_ref().map(place);
            for entry in table.rows.values_mut() {
                entry.effect = entry.effect.as_ref().map(|e| e.as_ref().map(place));
            }
            table
        };
        // Об эффектах всего кадра файл молчит: их объекты приносят сами.
        let mut main = convert(&emm.main);
        for (key, entry) in std::mem::take(&mut self.main.rows) {
            let told = main.rows.entry(key).or_default();
            told.effect = told.effect.take().or(entry.effect);
        }
        self.main = main;
        self.asides = emm.asides.iter().filter_map(|a| Some(((*names.get(&a.owner)?, a.target.clone()), convert(&a.table)))).collect();
        let known = |id: &Id| names.values().any(|known| known == id);
        let objects = objects(project).into_iter().filter(|(id, _)| !known(id)).map(|(_, asset)| file_name(asset)).collect();
        Lost { objects, files: files.into_inner() }
    }

    /// Записать назначения сцены в файл рядом с проектом.
    pub fn write(&self, path: &Path, project: &Project) -> Result<(), String> {
        let all = objects(project);
        let base = path.ancestors().skip(1).find(|p| p.join("UserFile").is_dir());
        let base = base.or_else(|| all.iter().flat_map(|(_, a)| a.path.ancestors().skip(1)).find(|p| p.join("UserFile").is_dir()));
        let base = base.or(path.parent()).unwrap_or(Path::new(""));
        let emm = self.emm(project, &|p| p.strip_prefix(base).unwrap_or(p).to_owned());
        mmd_format::write_file(path, &pmx_effect::write_emm(&emm)).map_err(|e| t!("не удалось сохранить: {}", e))
    }

    /// Назначения сцены; `short` — под каким путём записать файл.
    pub fn emm(&self, project: &Project, short: &dyn Fn(&Path) -> PathBuf) -> Emm {
        let all = objects(project);
        let name = |id: &Id| {
            let i = all.iter().position(|(other, _)| other == id)?;
            Some(format!("{}{}", if all[i].1.is_accessory() { "Acs" } else { "Pmd" }, i + 1))
        };
        let table = |tab: &Tab| {
            let own = self.table(tab).cloned().unwrap_or_default();
            let mut table = Table { default: own.default.as_deref().map(short), rows: BTreeMap::new() };
            for (id, asset) in &all {
                if self.is_scene(*id) {
                    // Свой эффект объект приносит сам: в файле только то, что его выключили.
                    if self.answer(tab, *id, asset, None).hidden {
                        table.row_mut(&name(id).unwrap_or_default(), None).shown = Some(false);
                    }
                    continue;
                }
                let parts = own.rows.range((*id, None)..).take_while(|((i, _), _)| i == id).map(|((_, part), _)| *part);
                for part in std::iter::once(None).chain(parts.filter(Option::is_some)) {
                    let answer = self.answer(tab, *id, asset, part);
                    let row = table.row_mut(&name(id).unwrap_or_default(), part);
                    let said = own.row(id, part);
                    if part.is_none() || said.is_some_and(|e| e.effect.is_some()) {
                        row.effect = Some(answer.effect.as_deref().map(short));
                    }
                    let told = said.and_then(|e| e.shown);
                    row.shown = if part.is_none() && answer.hidden { Some(false) } else { told };
                }
            }
            table
        };
        let asides = self.tabs(project).into_iter().filter_map(|(tab, _)| {
            let Tab::Aside(owner, target) = &tab else { return None };
            Some(EmmAside { target: target.clone(), owner: name(owner)?, table: table(&tab) })
        });
        Emm {
            objects: all.iter().filter_map(|(id, asset)| Some((name(id)?, short(&asset.path)))).collect(),
            main: table(&Tab::Main),
            asides: asides.collect(),
        }
    }

    /// Файлы всех собранных эффектов, и тех, что принесли с собой другие.
    pub fn files(&self) -> Vec<PathBuf> {
        #[cfg(windows)]
        return self.live.files();
        #[cfg(not(windows))]
        Vec::new()
    }
}

/// Положить в таблицу то, что объект приносит сам: см. [`Effects::adopt`].
pub(crate) fn bring(table: &mut Table<Id>, id: Id, asset: &Asset) {
    let stem = asset.path.file_stem().unwrap_or_default().to_string_lossy();
    let near = |extension: &str| Some(asset.path.with_extension(extension)).filter(|p| p.is_file());
    if let Some(path) = near("emd")
        && let Ok(bytes) = std::fs::read(&path)
    {
        take(table, id, &pmx_effect::read_emd(&bytes), &path);
    } else if let Some(path) = named_inside(&stem).map(|name| asset.path.with_file_name(name)).or_else(|| near("fx")) {
        table.row_mut(&id, None).effect = Some(Some(path));
    }
}

/// Что таблица говорит об объекте или его материале.
pub(crate) fn told(table: &Table<Id>, id: Id, part: Option<usize>) -> Option<Answer> {
    let (whole, own) = (table.row(&id, None), part.and_then(|p| table.row(&id, Some(p))));
    let hidden = said_shown(table, id, part) == Some(false);
    let effect = own.and_then(|e| e.effect.clone()).or_else(|| whole.and_then(|e| e.effect.clone()));
    let effect = effect.or_else(|| table.default.clone().map(Some));
    (hidden || effect.is_some()).then(|| Answer { effect: effect.flatten(), hidden, scene: false })
}

fn said_shown(table: &Table<Id>, id: Id, part: Option<usize>) -> Option<bool> {
    let of = |part| table.row(&id, part).and_then(|e| e.shown);
    part.and_then(|p| of(Some(p))).or_else(|| of(None))
}

/// Назначить объекту то, что записано в файле модели.
pub fn take(table: &mut Table<Id>, id: Id, emd: &Emd, file: &Path) {
    let place = |p: &PathBuf| file.parent().unwrap_or(Path::new("")).join(p);
    table.row_mut(&id, None).effect = emd.whole.as_ref().map(|e| e.as_ref().map(place));
    for (part, effect) in &emd.parts {
        table.row_mut(&id, Some(*part)).effect = Some(effect.as_ref().map(place));
    }
    for (part, shown) in &emd.shown {
        table.row_mut(&id, *part).shown = Some(*shown);
    }
}

/// Назначения одного объекта для файла модели.
pub fn give(table: &Table<Id>, id: Id, file: &Path) -> Emd {
    let short = |p: &PathBuf| file.parent().and_then(|dir| p.strip_prefix(dir).ok()).unwrap_or(p).to_owned();
    let rows = table.rows.range((id, Some(0))..).take_while(|((i, _), _)| *i == id);
    let parts = rows.filter_map(|((_, part), e)| Some(((*part)?, e.effect.as_ref()?.as_ref().map(short))));
    let whole = table.row(&id, None).and_then(|e| e.effect.clone()).unwrap_or_else(|| table.default.clone());
    let all = table.rows.range((id, None)..).take_while(|((i, _), _)| *i == id);
    let shown = all.filter_map(|((_, part), e)| Some((*part, e.shown?)));
    Emd { whole: Some(whole.as_ref().map(short)), parts: parts.collect(), shown: shown.collect() }
}

/// Папка, от которой путь к файлу записан как `end`.
pub fn file_root(path: &Path, end: &Path) -> Option<PathBuf> {
    let count = end.components().count();
    let tail: PathBuf = path.components().skip(path.components().count().checked_sub(count)?).collect();
    let same = tail.to_string_lossy().to_lowercase() == end.to_string_lossy().to_lowercase().replace('/', "\\")
        || tail.to_string_lossy().to_lowercase() == end.to_string_lossy().to_lowercase();
    same.then(|| path.ancestors().nth(count).map(Path::to_owned)).flatten()
}

#[cfg(test)]
mod tests {
    use super::named_inside;

    #[test]
    fn an_effect_is_named_in_brackets() {
        let named = |stem| named_inside(stem);
        assert_eq!(named("пол[зеркало.fx]").as_deref(), Some("зеркало.fx"));
        assert_eq!(named("[a[b.fx] хвост").as_deref(), Some("b.fx"), "считается последняя скобка");
        assert_eq!(named("a[.fx][c.fx]").as_deref(), Some("c.fx"), "пустое имя не годится");
        for stem in ["пол", "пол[зеркало]", "пол.fx]", "пол[.fx]"] {
            assert_eq!(named(stem), None, "{stem}");
        }
    }
}
