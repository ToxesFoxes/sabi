//! Добавление второй модели в открытую: окно с настройками слияния.

use std::path::{Path, PathBuf};

use eframe::egui;
use mmd_format::pmx::Pmx;
use pmx_doc::Sections;
use pmx_doc::merge::{self, MergeOptions};

use crate::app::{OpenModel, WARNING_COLOR, file_name};
use crate::props::{number_row, vector_row};

/// Модель, выбранная для добавления и ждущая подтверждения.
struct Staged {
    path: PathBuf,
    pmx: Pmx,
    /// Странности файла, замеченные при чтении.
    notes: Vec<String>,
}

/// Состояние окна добавления. Настройки сохраняются между добавлениями.
pub struct AppendTools {
    staged: Option<Staged>,
    merge_bones: bool,
    merge_morphs: bool,
    scale: f32,
    offset: [f32; 3],
}

impl Default for AppendTools {
    fn default() -> Self {
        Self { staged: None, merge_bones: true, merge_morphs: true, scale: 1.0, offset: [0.0; 3] }
    }
}

impl AppendTools {
    /// Прочитать модель и показать окно с настройками. Читаются PMX и PMD.
    pub fn stage(&mut self, path: &Path) -> Result<(), String> {
        let opened = mmd_format::open_model(path).map_err(|e| format!("Не удалось прочитать {}: {e}", file_name(path)))?;
        self.staged = Some(Staged { path: path.to_owned(), pmx: opened.pmx, notes: opened.notes });
        Ok(())
    }
}

/// Окно добавления модели. Возвращает сообщение для строки состояния, когда модель добавлена.
pub fn window(ctx: &egui::Context, model: &mut OpenModel, tools: &mut AppendTools) -> Option<String> {
    let staged = tools.staged.as_ref()?;
    let mut notice = None;
    let (mut open, mut done) = (true, false);
    egui::Window::new("Добавление модели")
        .open(&mut open)
        .collapsible(false)
        .default_pos(egui::pos2(380.0, 70.0))
        .default_width(420.0)
        .show(ctx, |ui| {
            let p = &staged.pmx;
            ui.strong(file_name(&staged.path));
            if !p.info.name.is_empty() {
                ui.label(p.info.name.as_str());
            }
            ui.weak(format!(
                "вершин {}, граней {}, материалов {}, костей {}, морфов {}, тел {}, соединений {}",
                p.vertices.len(),
                p.triangle_count(),
                p.materials.len(),
                p.bones.len(),
                p.morphs.len(),
                p.rigid_bodies.len(),
                p.joints.len()
            ));
            for note in &staged.notes {
                ui.colored_label(WARNING_COLOR, note);
            }
            ui.separator();

            ui.checkbox(&mut tools.merge_bones, "Сращивать одноимённые кости").on_hover_text(
            "Кость добавляемой модели с тем же именем, что у имеющейся, не добавляется: её вершины, потомки и тела переходят на имеющуюся. \
             Так одежда, привязанная к стандартному скелету, садится на скелет модели.",
        );
            ui.checkbox(&mut tools.merge_morphs, "Дописывать одноимённые морфы")
                .on_hover_text("Строки морфа с тем же именем и того же вида дописываются в имеющийся морф, а не образуют второй");
            // Сколько костей срастётся при текущих настройках — чтобы не добавлять вслепую.
            let have: std::collections::HashSet<&str> =
                model.doc.pmx().bones.iter().map(|b| b.name.as_str()).filter(|n| !n.is_empty()).collect();
            let shared = p.bones.iter().filter(|b| have.contains(b.name.as_str())).count();
            if tools.merge_bones {
                ui.weak(format!("Костей срастётся с имеющимися: {shared}, добавится: {}", p.bones.len() - shared));
            } else if shared > 0 {
                ui.colored_label(
                    WARNING_COLOR,
                    format!("В модели окажется {shared} пар костей с одинаковыми именами: MMD двигает только первую из одноимённых"),
                );
            }
            egui::Grid::new("размещение добавляемой модели").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                if let Some(scale) = number_row(ui, "Увеличить в, раз", tools.scale, 0.01, 0.001..=1000.0) {
                    tools.scale = scale;
                }
                if let Some(offset) = vector_row(ui, "Сдвинуть на", tools.offset, 0.01, 1.0) {
                    tools.offset = offset;
                }
            });
            ui.weak("Пути текстур переписываются так, чтобы от открытой модели вели к тем же файлам; сами файлы не копируются.");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Добавить").clicked() {
                    let options = MergeOptions {
                        merge_bones: tools.merge_bones,
                        merge_morphs: tools.merge_morphs,
                        scale: tools.scale,
                        offset: tools.offset,
                        source_dir: staged.path.parent().map(Path::to_owned),
                        target_dir: Some(model.base_dir()),
                    };
                    let report = model
                        .doc
                        .edit("Добавить модель", Sections::ALL, |target| merge::append(target, &staged.pmx, &options));
                    let mut message = format!("Добавлено: {report}");
                    for note in &report.notes {
                        message.push_str(". ");
                        message.push_str(note);
                    }
                    notice = Some(message);
                    done = true;
                }
                if ui.button("Отмена").clicked() {
                    done = true;
                }
            });
        });
    if done || !open {
        tools.staged = None;
    }
    notice
}
