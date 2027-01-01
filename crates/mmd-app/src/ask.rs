//! Вопросы и сообщения прежнего вида: те же окна и слова, что у MMD.

use std::path::{Path, PathBuf};

use eframe::egui;
use mmd_scene::{Panel, Target};

use crate::app::App;
use crate::dialogs::{After, Dialog};
use crate::i18n::own;
use crate::settings::Look;

/// Что сделать после ответа «ОК».
#[derive(Clone, Debug)]
pub enum Ask {
    /// Закрыть проект, ничего больше не спрашивая.
    Go(After),
    /// Удалить модель (или аксессуар).
    Delete(bool),
    /// Удалить ключи морфов одной части лица.
    Face(Panel),
    /// Вставить ключи на выбранную сейчас кость или аксессуар.
    Elsewhere,
    /// Условия автора прочитанной модели: в сцену она попадёт только по «ОК».
    Terms,
    /// Взять движение другой модели.
    Motion(PathBuf),
}

impl App {
    pub(crate) fn is_legacy(&self) -> bool {
        self.settings.look == Look::Legacy
    }

    /// Окно MMD с одной кнопкой.
    pub(crate) fn inform(&mut self, title: impl Into<String>, text: impl Into<String>) {
        self.dialogs.push(Dialog::Box { title: title.into(), text: text.into(), ask: None });
    }

    /// Проект не нашёл файл. Об аксессуаре и о модели проекта «0001» MMD сначала говорит, что с ними не так, а если
    /// не подошёл и указанный взамен, больше не спрашивает: проект не открывается.
    pub(crate) fn ask_for_missing(&mut self, question: crate::files::Question) {
        let missing = &question.missing;
        if question.is_blunt() && self.is_legacy() {
            let (path, again, accessory) = (missing.path.clone(), missing.again, missing.accessory);
            let kind = if accessory { crate::fault::Kind::Accessory } else { crate::fault::Kind::Model };
            // О модели, которой нет вовсе, отдельного сообщения нет.
            if accessory || path.is_file() {
                self.unread(kind, &path, missing.reason.clone().unwrap_or_default());
            }
            if again {
                if !accessory {
                    self.inform(t!("чтение файла"), t!("Не удалось прочитать файл модели."));
                }
                let _ = question.answer.send(mmd_scene::Resolution::Cancel);
                return;
            }
        }
        self.dialogs.push(Dialog::Missing(question));
    }

    /// Окно MMD с кнопками «ОК» и «отмена».
    pub(crate) fn question(&mut self, title: impl Into<String>, text: impl Into<String>, ask: Ask) {
        self.dialogs.push(Dialog::Box { title: title.into(), text: text.into(), ask: Some(ask) });
    }

    /// Спросить, как MMD, прежде чем закрыть проект.
    pub(crate) fn ask_to_leave(&mut self, after: After, ctx: &egui::Context) {
        let dirty = self.is_dirty();
        match after {
            After::New => self.question(own!("вопрос", "новый"), t!("Нынешняя сцена пропадёт.\n\nПродолжить?"), Ask::Go(after)),
            // Вопрос один: после него о несохранённом проекте MMD уже не спрашивает.
            After::Exit if self.enhanced => {
                let text = t!("Доработанная модель не сохранена через «сохранить модель как».\n\nВсё равно выйти?");
                self.question(own!("вопрос", "выход"), text, Ask::Go(after));
            }
            After::Exit if dirty => {
                self.question(own!("вопрос", "выход"), t!("В проекте есть несохранённые изменения.\n\nВсё равно выйти?"), Ask::Go(after));
            }
            After::Ask | After::Open(_) if dirty => {
                self.question(t!("открыть файл"), t!("В проекте есть несохранённые изменения.\n\nПродолжить?"), Ask::Go(after));
            }
            _ => self.after(after, ctx),
        }
    }

    pub(crate) fn ask_to_delete(&mut self, model: bool) {
        let name = if model {
            self.studio.model().map(|m| crate::i18n::shown(&m.name, &m.name_en).to_owned())
        } else {
            self.studio.accessory.and_then(|id| self.studio.project.accessory(id)).map(|a| a.name.clone())
        };
        let Some(name) = name else { return };
        let (title, text) = if model {
            let text =
                t!("Модель «{}» будет удалена.\nВместе с ней пропадут все её ключи.\n(Вернуть их будет нельзя!)\n\nПродолжить?", name);
            (own!("вопрос", "удалить модель"), text)
        } else {
            let text =
                t!("Аксессуар «{}» будет удалён.\nВместе с ним пропадут все его ключи.\n(Вернуть их будет нельзя!)\n\nПродолжить?", name);
            (t!("удалить аксессуар"), text)
        };
        self.question(title, text, Ask::Delete(model));
    }

    pub(crate) fn ask_about_face(&mut self, panel: Panel) {
        let text = match panel {
            Panel::Eye => t!("Все ключи глаз будут удалены.\nВернуть их будет нельзя.\n\nПродолжить?"),
            Panel::Brow => t!("Все ключи бровей будут удалены.\nВернуть их будет нельзя.\n\nПродолжить?"),
            _ => t!("Все ключи рта будут удалены.\nВернуть их будет нельзя.\n\nПродолжить?"),
        };
        // Над вопросами о глазах и бровях японский MMD пишет «новый»: это огрех, и он не повторён.
        let title = if panel == Panel::Mouth {
            own!("рот", "удаление ключей лица")
        } else {
            t!("удаление ключей лица")
        };
        self.question(title, text, Ask::Face(panel));
    }

    pub(crate) fn ask_about_elsewhere(&mut self) {
        let text = if self.studio.target == Target::Stage {
            t!("Ключи будут вставлены другому аксессуару — тому,\nкоторый выбран сейчас.\n\nПродолжить?")
        } else {
            t!("Ключи будут вставлены другой кости — той,\nкоторая выбрана сейчас.\n\nПродолжить?")
        };
        self.question(t!("вставка другой кости"), text, Ask::Elsewhere);
    }

    pub(crate) fn answered(&mut self, ask: Ask, yes: bool, ctx: &egui::Context) {
        if !yes {
            if let Ask::Terms = ask {
                self.admit(false);
            } else if let Ask::Go(After::Open(_)) = ask {
                // Вместе с брошенным проектом MMD забывает и остальные брошенные файлы.
                self.dropped.clear();
            }
            return;
        }
        match ask {
            Ask::Go(after) => self.after(after, ctx),
            Ask::Delete(model) => {
                // MMD ставит тела на места, только если открыто окно тел; прочие волосы и одежда движутся дальше.
                self.jump |= !self.is_legacy() || model && crate::rig::Rig::opened(self).is_some();
                match (model, self.studio.target, self.studio.accessory) {
                    (true, Target::Model(id), _) => self.studio.remove_model(id),
                    (false, _, Some(id)) => self.studio.remove_accessory(id),
                    _ => {}
                }
            }
            Ask::Face(panel) => self.studio.change(|s| s.delete_panel_keys(panel)),
            Ask::Elsewhere => self.paste_elsewhere(),
            Ask::Terms => self.admit(true),
            Ask::Motion(path) => self.take_motion(&path),
        }
    }

    fn paste_elsewhere(&mut self) {
        let (chosen, text) = if self.studio.target == Target::Stage {
            (self.studio.accessory.is_some(), t!("Выберите аксессуар."))
        } else if self.is_legacy() {
            (self.studio.has_active_bone(), t!("Выберите кость."))
        } else {
            (self.studio.model().is_some_and(|m| m.selected.iter().any(|on| *on)), t!("Выберите кость."))
        };
        if chosen {
            self.studio.edit(|s| s.paste_keys_onto_chosen());
            self.jump |= self.is_legacy() && self.studio.target != Target::Stage;
        } else {
            self.inform(t!("вставка другой кости"), text);
        }
    }

    /// То, что MMD говорит о файле движения перед загрузкой. `false` — загружать пока нельзя.
    pub(crate) fn motion_suits(&mut self, vmd: &mmd_format::vmd::Vmd, path: &Path) -> bool {
        let title = t!("загрузить движение");
        let Some(model) = self.studio.model().filter(|_| self.studio.target != Target::Stage) else {
            // У нынешних файлов MMD смотрит на имя, у первых его не хватает: там видно только, чем файл кончился.
            let text = if vmd.is_second() && vmd.model_name() != "カメラ・照明" {
                t!("В этом движении нет камеры, света и теней!")
            } else if vmd.cameras.is_none() {
                t!("В этом движении нет ключей камеры и света!")
            } else {
                return true;
            };
            self.inform(title, text);
            return false;
        };
        if vmd.is_of(&model.asset.pmx.info.name) {
            return true;
        }
        let name = vmd.model_name();
        if name == "カメラ・照明" {
            self.inform(title, t!("Это движение камеры и света!"));
            return false;
        }
        let text = t!("Это движение сделано для «{}».\nИз него возьмутся только кости с теми же именами.\nПродолжить?", name);
        self.question(title, text, Ask::Motion(path.to_owned()));
        false
    }
}
