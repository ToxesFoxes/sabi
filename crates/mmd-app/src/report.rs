//! Что положить в архив для отладки: сцена, какой она открыта сейчас, или файл проекта, который открыть нельзя.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use mmd_format::pmm::Pmm;
use mmd_format::text::FixedText;
use mmd_scene::find_file;
use pmx_effect::{Emm, Table, read_emm, write_emm};
use sabi_report::{Draft, Gather, Kind, Places, Source};

use crate::app::App;
use crate::effects::{file_root, objects};

pub fn gather(app: &App, source: &Source) -> Draft {
    match source {
        Source::Now => now(app),
        Source::File(path) => file(path),
    }
}

fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

fn kind(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Сцена вместе с несохранёнными правками.
fn now(app: &App) -> Draft {
    let project = &app.studio.project;
    let mut files = Gather::default();
    for (_, asset) in objects(project) {
        files.model(&asset.path, Some(&asset.pmx));
    }
    let settings = &project.settings;
    for path in [&settings.sound, &settings.picture.path, &settings.video.path].into_iter().flatten() {
        files.file(path, Kind::Media, "");
    }
    let mut emm = app.effects.emm(project, &Path::to_owned);
    effects(&mut emm, &mut |path| files.effect(path, ""));
    for path in app.effects.files() {
        files.effect(&path, "");
    }
    // Файлы проектов кладутся такими, какими их прочли с диска: сравнив их с открытой сценой, видно, что прочлось не так.
    let mut projects = Vec::new();
    let mut problems = Vec::new();
    for path in app.path.iter().chain(app.desk.opened_files().iter().filter(|p| Some(*p) != app.path.as_ref())) {
        if kind(path) == "pmm" {
            match Saved::read(path, &mut files) {
                Ok(saved) => projects.push(saved),
                Err(e) => {
                    problems.push(e);
                    files.file(path, Kind::Other, "");
                }
            }
        } else {
            opened(path, &mut files);
        }
    }

    let places = files.places();
    let name = app.path.as_deref().map_or_else(|| "scene".to_owned(), stem);
    let mut pmm = project.to_pmm_with(app.studio.at(), app.studio.target, &|p| places.relative(p));
    pmm.playback.bone_tool = app.view.tool.number();
    effects(&mut emm, &mut |path| *path = beside(&places, path));
    emm.objects.iter_mut().for_each(|(_, path)| *path = beside(&places, path));
    let mut scene = vec![(format!("{name}.pmm"), pmm.to_bytes()), (format!("{name}.emm"), write_emm(&emm))];
    for saved in projects {
        scene.extend(saved.placed(&places, "original/"));
    }
    #[cfg(windows)]
    problems.extend(app.effects.live.problems());
    Draft { name, files, scene, problems }
}

/// Проект, который программа не пережила: читается только он сам и списки текстур моделей.
fn file(path: &Path) -> Draft {
    let mut files = Gather::default();
    let mut draft = Draft { name: stem(path), ..Draft::default() };
    if kind(path) == "pmm" {
        match Saved::read(path, &mut files) {
            Ok(saved) => draft.scene = saved.placed(&files.places(), ""),
            Err(e) => {
                draft.problems.push(e);
                files.file(path, Kind::Other, "");
            }
        }
    } else {
        opened(path, &mut files);
    }
    draft.files = files;
    draft
}

/// Файл, который открывали: движение, модель, эффект.
fn opened(path: &Path, files: &mut Gather) {
    match kind(path).as_str() {
        "pmx" | "pmd" | "x" | "vac" => model(path, files),
        "fx" | "fxsub" => files.effect(path, ""),
        "wav" | "mp3" | "avi" | "mp4" | "mkv" | "webm" | "mov" | "wmv" | "png" | "jpg" | "jpeg" | "bmp" | "tga" => {
            files.file(path, Kind::Media, "");
        }
        _ => {
            files.file(path, Kind::Other, "");
        }
    }
}

/// Модель с текстурами. Если она не читается, кладётся один её файл: он-то и нужен.
fn model(path: &Path, files: &mut Gather) {
    let asset = catch_unwind(AssertUnwindSafe(|| mmd_scene::Asset::load(path))).ok().and_then(Result::ok);
    if let Some(asset) = &asset
        && asset.path != path
    {
        files.file(path, Kind::Model, "");
        return files.model(&asset.path, Some(&asset.pmx));
    }
    files.model(path, asset.as_ref().map(|a| &a.pmx));
}

/// Пройти по всем назначенным эффектам.
fn effects(emm: &mut Emm, each: &mut dyn FnMut(&mut PathBuf)) {
    for table in std::iter::once(&mut emm.main).chain(emm.asides.iter_mut().map(|a| &mut a.table)) {
        let Table { default, rows } = table;
        rows.values_mut().filter_map(|e| e.effect.as_mut()?.as_mut()).chain(default).for_each(&mut *each);
    }
}

/// Путь для `.emm`: он считается от папки самого файла.
fn beside(places: &Places, path: &Path) -> PathBuf {
    places.of(path).replace('/', "\\").into()
}

/// Прочитанный с диска проект и его файл назначений.
struct Saved {
    name: String,
    pmm: Pmm,
    emm: Option<Emm>,
    /// Где на самом деле лежит то, что названо в проекте.
    found: HashMap<String, PathBuf>,
}

impl Saved {
    fn read(path: &Path, files: &mut Gather) -> Result<Self, String> {
        let show = |e: String| format!("{}: {e}", path.display());
        let data = std::fs::read(path).map_err(|e| show(e.to_string()))?;
        let read = catch_unwind(|| Pmm::from_bytes(&data).map_err(|e| e.to_string()));
        let pmm = read.unwrap_or_else(|_| Err("файл проекта прервал чтение".into())).map_err(show)?;
        let mut found = HashMap::new();
        let mut look = |text: String, take: &mut dyn FnMut(&Path)| {
            if !text.is_empty() {
                let place = find_file(&text, Some(path)).unwrap_or_else(|| PathBuf::from(&text));
                take(&place);
                found.insert(text, place);
            }
        };
        let mut models = Vec::new();
        for text in pmm.models.iter().map(|m| m.path.text()).chain(pmm.accessories.iter().map(|a| a.path.text())) {
            look(text, &mut |place| {
                model(place, files);
                models.push(place.to_owned());
            });
        }
        for text in [&pmm.playback.sound, &pmm.playback.video.path, &pmm.playback.picture.path].map(|p| p.text()) {
            look(text, &mut |place| {
                files.file(place, Kind::Media, "");
            });
        }
        let emm = path.with_extension("emm");
        let emm = std::fs::read(&emm).ok().map(|data| {
            let mut read = read_emm(&data);
            let mut roots: Vec<PathBuf> = Vec::new();
            for (_, object) in &mut read.objects {
                if let Some(real) = models.iter().find(|m| m.file_name() == object.file_name()) {
                    roots.extend(file_root(real, object));
                    object.clone_from(real);
                }
            }
            roots.extend(emm.ancestors().skip(1).map(Path::to_owned));
            effects(&mut read, &mut |effect| {
                *effect = roots.iter().map(|r| r.join(&*effect)).find(|p| p.is_file()).unwrap_or_else(|| roots[0].join(&*effect));
                files.effect(effect, "");
            });
            read
        });
        Ok(Self { name: stem(path), pmm, emm, found })
    }

    /// Файлы проекта с путями, какими они стали в архиве. `folder` — подпапка сцены.
    fn placed(mut self, places: &Places, folder: &str) -> Vec<(String, Vec<u8>)> {
        let place = |path: &mut FixedText<256>| {
            if let Some(real) = self.found.get(&path.text()) {
                *path = FixedText::new(&places.relative(real).to_string_lossy());
            }
        };
        self.pmm.models.iter_mut().for_each(|m| place(&mut m.path));
        self.pmm.accessories.iter_mut().for_each(|a| place(&mut a.path));
        let p = &mut self.pmm.playback;
        [&mut p.sound, &mut p.video.path, &mut p.picture.path].into_iter().for_each(place);
        let mut out = vec![(format!("{folder}{}.pmm", self.name), self.pmm.to_bytes())];
        if let Some(mut emm) = self.emm {
            effects(&mut emm, &mut |path| *path = beside(places, path));
            emm.objects.iter_mut().for_each(|(_, path)| *path = beside(places, path));
            out.push((format!("{folder}{}.emm", self.name), write_emm(&emm)));
        }
        out
    }
}
