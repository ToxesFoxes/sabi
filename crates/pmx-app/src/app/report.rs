//! Архив для отладки: открытая модель вместе с правками, её файлы и то, что не открылось.

use std::panic::{AssertUnwindSafe, catch_unwind};

use sabi_report::{Draft, Gather, Kind, Source};

use super::*;

fn kind(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Файл, который открывали. Модель берётся с текстурами, а если не читается — одна: она-то и нужна.
fn opened(path: &Path, files: &mut Gather) {
    match kind(path).as_str() {
        "pmx" | "pmd" | "x" => {
            let read = catch_unwind(AssertUnwindSafe(|| {
                match kind(path).as_str() {
                    "x" => mmd_format::xfile::read_accessory(&std::fs::read(path).ok()?, ""),
                    _ => mmd_format::open_model(path).map(|m| m.pmx).map_err(|e| e.to_string()),
                }
                .ok()
            }));
            files.model(path, read.ok().flatten().as_ref());
        }
        "obj" | "fbx" | "glb" | "gltf" | "vrm" | "zip" => {
            files.file(path, Kind::Model, "");
        }
        "fx" | "fxsub" => files.effect(path, ""),
        _ => {
            files.file(path, Kind::Other, "");
        }
    }
}

impl App {
    fn report_now(&self) -> Draft {
        let mut draft = Draft { name: "sabi".into(), problems: self.effect_problems(), ..Draft::default() };
        let files = &mut draft.files;
        if let Some(model) = &self.model {
            let p = model.doc.pmx();
            if model.source.is_file() {
                opened(&model.source, files);
            }
            files.textures(&model.base_dir(), p, &model.display_name());
            draft.name = model.source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(draft.name);
            draft.problems.extend(mmd_format::pmx::check(p).iter().take(500).map(ToString::to_string));
        }
        for path in self.effect_files() {
            files.effect(&path, "");
        }
        for path in self.desk.opened_files() {
            opened(path, files);
        }
        if let Some(model) = &self.model {
            // Рядом с прочитанным файлом, но под своим именем: их можно сравнить, а текстуры у них общие.
            let own = model.base_dir().join(format!("{} (now).pmx", draft.name));
            match model.doc.pmx().to_bytes_with(&pmx::WriteOptions::ENOUGH) {
                Ok(bytes) => draft.scene.push((files.places().of(&own), bytes)),
                Err(e) => draft.problems.push(e.to_string()),
            }
        }
        draft
    }

    pub(super) fn report_ui(&mut self, ctx: &egui::Context) {
        if let Some(source) = self.desk.wants() {
            let draft = match source {
                Source::Now => self.report_now(),
                Source::File(path) => {
                    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    let mut draft = Draft { name, ..Draft::default() };
                    opened(&path, &mut draft.files);
                    draft
                }
            };
            self.desk.give(draft);
        }
        let settings = &self.settings;
        self.desk.show(ctx, &windows::version_line(), || serde_json::to_value(settings).unwrap_or_default());
    }

    /// Записать собранный архив для отладки, не спрашивая, куда.
    pub fn save_archive(&mut self, path: PathBuf, ctx: &egui::Context) {
        let settings = serde_json::to_value(&self.settings).unwrap_or_default();
        self.desk.save(path, &windows::version_line(), settings, ctx);
    }
}
