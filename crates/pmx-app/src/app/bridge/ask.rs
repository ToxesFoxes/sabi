//! Ответы плагинам о главном окне прежнего вида: его файлы, вложенные списки, «поверх всех окон».

use pmx_doc::points::Kind;

use super::*;

/// Объёмная надпись для плагина: шрифт, его размер, жирный ли и наклонный ли, отклонение, толщина и сам текст.
fn lettering(words: &[&str]) -> Result<Vec<String>, String> {
    use pmx_doc::primitive::{
        old,
        text::{Glyph, Loop},
    };
    let [_, name, size, bold, italic, deviation, depth, text] = words else {
        return Err(t!("плагин попросил то, чего здесь нет: {}", "text"));
    };
    let number = |s: &str| s.parse::<f32>().ok().filter(|v| v.is_finite()).unwrap_or_default();
    let face = sabi_ui::fonts::Face { bold: *bold == "1", italic: *italic == "1", ..sabi_ui::fonts::Face::new(name, number(size)) };
    let found = sabi_ui::fonts::letters(&face, text).unwrap_or_default().into_iter();
    let glyphs: Vec<Glyph> = found
        .map(|l| Glyph { loops: l.loops.into_iter().map(|l| Loop { start: l.start, steps: l.steps }).collect(), advance: l.advance })
        .collect();
    let mut made = pmx_doc::merge::cleared();
    if let Some(blank) = old::letters(&glyphs, face.size, number(deviation), number(depth)) {
        old::create(&mut made, &blank, &old::Options::default());
    }
    let path = temp_folder()?.join(format!("figure-{}.pmx", std::process::id()));
    made.save(&path).map_err(|e| t!("не удалось записать {}: {}", path.display(), e))?;
    Ok(vec![path.display().to_string()])
}

/// Записать модель плагина из файла PMX как PMD.
fn write_pmd(from: &Path, to: &Path) -> Result<Vec<String>, String> {
    let bytes = std::fs::read(from).map_err(|e| t!("не удалось прочитать файл: {}", e))?;
    let pmx = Pmx::from_bytes(&bytes).map_err(|e| e.to_string())?;
    let (pmd, _) = mmd_format::pmd::from_pmx(&pmx)?;
    std::fs::write(to, pmd.to_bytes()).map_err(|e| t!("не удалось записать {}: {}", to.display(), e))?;
    Ok(Vec::new())
}

impl App {
    /// Ответ, для которого модель не нужна; `None` — здесь такого вопроса не знают.
    pub(super) fn form_words(&mut self, words: &[&str], ctx: &egui::Context) -> Option<Result<Vec<String>, String>> {
        let word = |i: usize| words.get(i).copied().unwrap_or_default();
        let on = numbers::<u8>(word(1)).first().map(|v| *v != 0);
        let flag = |v: bool| Ok(vec![u8::from(v).to_string()]);
        Some(match word(0) {
            "modal" => Ok(vec![self.hold_for_plugin(on == Some(true)).to_string()]),
            // В новом виде окно плагину не подчиняется.
            "topmost" => {
                if let Some(on) = on.filter(|on| self.legacy() && *on != self.on_top) {
                    self.on_top = on;
                    let level = if on { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::WindowLevel(level));
                }
                flag(self.legacy() && self.on_top)
            }
            "close" => {
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                Ok(Vec::new())
            }
            // Старый редактор о несохранённом здесь не спрашивал; прежняя модель остаётся среди точек возврата.
            "new" => {
                if self.is_dirty() {
                    self.keep_point(Kind::Discarded, None);
                }
                self.new_model();
                Ok(Vec::new())
            }
            "bring" => {
                let read = match word(3) {
                    "" => None,
                    file => {
                        match std::fs::read(file).map_err(|e| e.to_string()).and_then(|b| Pmx::from_bytes(&b).map_err(|e| e.to_string())) {
                            Ok(pmx) => Some(pmx),
                            Err(e) => return Some(Err(e)),
                        }
                    }
                };
                let path = PathBuf::from(word(2));
                // Размер файла .x старый редактор спрашивал, даже когда файл открывал плагин.
                if word(1) == "size"
                    && self.legacy()
                    && read.is_none()
                    && path.is_file()
                    && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("x"))
                {
                    self.ask_size_for_plugin(path);
                    self.owe_plugin();
                    return Some(Ok(Vec::new()));
                }
                self.bring(path, word(1) == "add", read).map(|done| vec![u8::from(done).to_string()])
            }
            "convert" if word(2) == "write" => write_pmd(Path::new(word(1)), Path::new(word(3))),
            "convert" => match self.convert_for_plugin(Path::new(word(1)), word(2)) {
                Ok(file) => Ok(vec![file.display().to_string()]),
                // Дальше человека спрашивает сама программа плагинов: плагин ждёт в ней.
                Err(why) if word(2) == "pmd" => {
                    let question = t!("Произошла ошибка при загрузке. Проигнорировать и продолжить?");
                    Ok([String::new(), why, question.to_owned(), t!("Подтверждение").to_owned()].into())
                }
                Err(why) => Err(why),
            },
            "text" => lettering(words),
            "watch" => {
                if let Some(on) = on.filter(|on| *on != self.settings.watch_textures) {
                    self.settings.watch_textures = on;
                    self.store_settings();
                }
                flag(self.settings.watch_textures)
            }
            "handle" => {
                if on.is_some_and(|on| on != self.view.gizmo) {
                    self.toggle_handle();
                }
                flag(self.view.gizmo)
            }
            // Этих окон в новом виде нет: ответ пустой.
            "mask" | "object" | "sets" | "paint" if !self.legacy() => Ok(Vec::new()),
            name @ ("mask" | "object" | "sets" | "paint") => {
                let (what, list) = (word(1), words.get(2).copied());
                let answer = match name {
                    "mask" => self.mask_words(what, list),
                    "object" => self.object_words(what, list, ctx),
                    "sets" => self.guide_words(what, list),
                    _ => self.weigher_words(what, list),
                };
                ctx.request_repaint();
                answer.map(|answer| vec![answer]).ok_or_else(|| t!("плагин попросил то, чего здесь нет: {}", format!("{name}.{what}")))
            }
            _ => return None,
        })
    }

    /// Плагин открыл окно, которое ждёт ответа: пока оно открыто, окна редактора не отзываются. Ответ — главное окно.
    fn hold_for_plugin(&mut self, on: bool) -> isize {
        let on = on && self.legacy();
        self.bridge.modal = on;
        self.bridge.frozen = if on { sabi_ui::native::Frozen::new() } else { None };
        sabi_ui::native::main().filter(|_| on).unwrap_or(0)
    }

    /// Плагин ждёт ответа человека: окна редактора, замершие из-за окна плагина, пока оживают.
    fn owe_plugin(&mut self) {
        let modal = self.bridge.modal;
        self.hold_for_plugin(false);
        self.bridge.owed = Some(modal);
    }

    /// Ответить плагину, который ждал человека.
    pub(in crate::app) fn pay_plugin(&mut self, answer: Result<bool, String>) {
        let Some(modal) = self.bridge.owed.take() else { return };
        if modal {
            self.hold_for_plugin(true);
        }
        match answer {
            Ok(done) => self.tell(&["ok", if done { "1" } else { "0" }]),
            Err(why) => self.tell(&["err", &why]),
        }
    }

    pub(in crate::app) fn plugin_asks(&self) -> bool {
        self.bridge.modal
    }

    /// Прочитать файл модели и записать его для плагина как PMX. С `format` — «pmd» или «ex» — имя файла ни при чём.
    fn convert_for_plugin(&self, path: &Path, format: &str) -> Result<PathBuf, String> {
        let mut pmx = match format {
            "" => crate::loader::read(path, self.legacy())?.pmx,
            _ => crate::loader::read_old(path, format == "ex", self.legacy())?,
        };
        pmx.header.index_sizes.vertex = pmx::IndexSize::Four;
        let file = temp_folder()?.join(format!("converted-{}.pmx", std::process::id()));
        pmx.save(&file).map_err(|e| t!("не удалось записать {}: {}", file.display(), e))?;
        Ok(file)
    }

    /// Поставить камеру; `up` говорит, где верх, но новый вид набок её не кладёт.
    pub(super) fn look_from(&mut self, eye: Vec3, target: Vec3, up: Option<Vec3>) {
        let back = eye - target;
        let up = up.filter(|up| up.length() > 1e-4).unwrap_or_else(|| self.camera.axes().1);
        if back.length() <= 1e-4 {
            self.camera.target = target;
        } else if self.legacy() {
            self.camera.place(eye, target, up.normalize());
        } else {
            let way = back.normalize();
            self.camera.target = target;
            self.camera.distance = back.length();
            self.camera.yaw = way.x.atan2(-way.z);
            self.camera.pitch = way.y.clamp(-1.0, 1.0).asin();
        }
    }

    /// Вложенный список: связи IK показанной кости, смещения морфа, содержимое рамки, строки рамки «表情».
    /// Ответ — сколько в нём строк и какая выбрана; число её выбирает.
    pub(super) fn inner_list(&mut self, name: &str, new: Option<&str>) -> Option<Vec<String>> {
        let (tab, list) = match name {
            "links" => (Tab::Bones, List::Bones),
            "offsets" => (Tab::Morphs, List::Morphs),
            "items" | "faces" => (Tab::Frames, List::Frames),
            _ => return None,
        };
        let shown = self.list_row(list);
        let p = self.model.as_ref()?.doc.pmx();
        let count = match (name, shown) {
            // Рамки выражений может и не быть.
            ("faces", _) => {
                p.display_frames.iter().find(|f| f.special && f.name == pmx_doc::frames::EXP_NAME).map_or(-1, |f| f.items.len() as i64)
            }
            (_, None) => 0,
            ("links", Some(i)) => p.bones.get(i).filter(|b| b.flags.contains(pmx::BoneFlags::IK)).map_or(0, |b| b.ik.links.len() as i64),
            ("offsets", Some(i)) => p.morphs.get(i).map_or(0, |m| m.offsets.len() as i64),
            (_, Some(i)) => p.display_frames.get(i).map_or(0, |f| f.items.len() as i64),
        };
        // Строка есть только у списка, который сейчас на виду.
        let own = self.tab == tab;
        if let Some(new) = new.filter(|_| own) {
            self.form.row.set(new.parse().ok().filter(|n| (*n as i64) < count));
        }
        let row = self.form.row.primary().filter(|n| own && (*n as i64) < count);
        Some(vec![count.to_string(), row.map_or_else(|| "-1".to_owned(), |n| n.to_string())])
    }
}
