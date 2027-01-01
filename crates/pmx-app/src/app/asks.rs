//! Команды прежних меню, которые, как в PMX Editor, сначала спрашивают, а потом
//! говорят, что сделано.

use std::collections::HashSet;

use pmx_doc::ops::{batch, classic, shape};

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ask {
    New,
    RepairBones,
    RepairNormals,
    Lonely,
    Normalize,
    SdefCentres,
    BadSdef,
    JoinAll,
    JoinSame,
    JoinSameColor,
    MergeBones,
    HideTips,
    ToOffsets,
    FromOffsets,
    SortBones,
    AddMaster,
    MergeMorphs,
    MorphFrame,
    ClearUndo,
    Copy,
}

/// Насколько могут расходиться цвета схожих материалов.
const COLOR_STEP: f32 = 1.0 / 256.0;

/// Имя новой кости: русский PMX Editor пишет его по-русски, остальные — по-японски.
fn by_language(russian: &'static str, japanese: &'static str) -> &'static str {
    if crate::i18n::is_russian() { russian } else { japanese }
}

/// Сколько лишних среди одноимённых.
fn repeats<'n>(names: impl Iterator<Item = &'n str>) -> usize {
    let mut seen = HashSet::new();
    names.filter(|name| !seen.insert(*name)).count()
}

impl App {
    pub(super) fn ask_edit(&mut self, what: Ask, ctx: &egui::Context) {
        if what == Ask::New {
            return self.agree(t!("Очистить всё?"), |a, _| a.new_model());
        }
        let Some(model) = &self.model else { return };
        let p = model.doc.pmx();
        let done = || t!("Выполнено.");
        match what {
            Ask::New => {}
            Ask::RepairBones => self.confirm(t!("Вы хотите исправить кости без ссылок?"), ctx, |a, _| {
                let fixed = a.edit("Исправить ссылки вершин на кости", Sections::VERTICES, classic::repair_bones).unwrap_or(0);
                a.remark(t!("{} исправлено веса костей", fixed));
            }),
            Ask::RepairNormals => {
                let question = t!("Проверить нормали вершин? (Вы можете отрегулировать длину вектора во время осмотра)");
                self.confirm(question, ctx, |a, ctx| {
                    // Слишком длинные и короткие нормали старый редактор правит, пока ищет негодные, и о них не говорит.
                    let bad = a.edit("Исправить нормали", Sections::VERTICES, classic::settle_normals).map_or(0, |bad| bad.len());
                    if bad == 0 {
                        return a.result(t!("Ошибки нормалей не могут быть проверены."));
                    }
                    a.confirm(t!("Ошибок нормалей {} найдено. Исправить?", bad), ctx, |a, _| {
                        a.edit("Исправить нормали", Sections::VERTICES, classic::repair_normals);
                        a.result(t!("Исправлено."));
                    });
                });
            }
            Ask::Lonely => {
                let lonely = mesh::loose_vertices(p);
                if lonely.is_empty() {
                    self.result(t!("Вершины не могут быть проверены."));
                } else if let Some(model) = &mut self.model {
                    model.remember_selection();
                    model.select_vertices(lonely, crate::vertices::SelectMode::Replace);
                }
            }
            Ask::Normalize => {
                self.confirm(t!("Нормализовать все данные веса вершин?"), ctx, move |a, _| {
                    let sum = a.settings.habits.sum_weights;
                    a.edit("Нормализовать веса", Sections::VERTICES, |p| {
                        // Без «Нормализировать вес» сумма BDEF4 остаётся какой была.
                        let kept: Vec<_> = if sum { Vec::new() } else { four_bones(p) };
                        batch::normalize_weights(p);
                        kept.into_iter().for_each(|(v, weight)| p.vertices[v].skinning = weight);
                        shape::normalize_sdef(p);
                    });
                    a.result(done());
                })
            }
            Ask::SdefCentres => {
                self.confirm(t!("Нормализовать значения из костей SDEF-C?"), ctx, move |a, _| {
                    a.edit("Исправить точки SDEF", Sections::VERTICES, shape::normalize_sdef);
                    a.result(done());
                })
            }
            Ask::BadSdef => match batch::bad_sdef_to_bdef2(&mut p.clone()) {
                0 => self.result(t!("Ошибок SDEF вершин не найдено.")),
                bad => self.confirm(
                    t!("Ошибок вершин SDEF {} частей найдено.\nКонвертировать в BDEF2?", bad),
                    ctx,
                    move |a, _| {
                        a.edit("Неверные SDEF в BDEF2", Sections::VERTICES, batch::bad_sdef_to_bdef2);
                        a.result(done());
                    },
                ),
            },
            Ask::JoinAll | Ask::JoinSame | Ask::JoinSameColor if p.materials.len() <= 1 => {}
            Ask::JoinAll => self.confirm(t!("Объединить материалы?"), ctx, |a, _| a.merge_all_materials()),
            Ask::JoinSame => {
                self.confirm(t!("Объединить похожие материалы?"), ctx, |a, _| a.join_same(COLOR_STEP))
            }
            Ask::JoinSameColor => self.enter(
                t!("Объединить материалы с похожим цветом?"),
                COLOR_STEP.to_string(),
                |a, text| {
                    // Непонятное число старый редактор читал как ноль, а с ним не совпадает ничего.
                    a.join_same(text.trim().replace(',', ".").parse().unwrap_or(0.0));
                },
            ),
            Ask::MergeBones => match repeats(p.bones.iter().map(|b| b.name.as_str())) {
                0 => {}
                more => self.confirm(
                    t!("Кости с похожим именем {} найдено. Объединить?", more + 1),
                    ctx,
                    |a, _| {
                        a.edit("Объединить одноимённые кости", Sections::ALL, classic::merge_same_name_bones);
                        a.settle_selection();
                    },
                ),
            },
            Ask::HideTips => {
                let question = t!("Скрыть кости «…先»?\n※ Они же перестанут показывать на другие кости.");
                self.confirm(question, ctx, |a, _| {
                    a.edit("Скрыть концевые кости", Sections::BONES, |p| classic::hide_tips(p, true));
                });
            }
            Ask::ToOffsets => {
                let question = t!(
                    "Заменить смещением кости «…先» — скрытые и не нужные ни как родитель, ни как источник, ни для IK? (Сами кости будут удалены)"
                );
                self.confirm(question, ctx, |a, _| {
                    let gone = a.edit("Концевые кости в смещения", Sections::ALL, classic::tips_to_offsets).unwrap_or(0);
                    a.settle_selection();
                    a.result(if gone == 0 { t!("Не найдено.").to_owned() } else { t!("{} костей изменено.", gone) });
                });
            }
            Ask::FromOffsets => {
                let ending = by_language("Цель", "先");
                if classic::offsets_to_tips(&mut p.clone(), ending) == 0 {
                    return self.result(t!("Указанной кости не существует."));
                }
                self.confirm(t!("Вернуть вместо смещений скрытые кости «…先»?"), ctx, move |a, _| {
                    let restore = |p: &mut Pmx| classic::offsets_to_tips(p, ending);
                    let added = a.edit("Смещения в концевые кости", Sections::ALL, restore).unwrap_or(0);
                    a.settle_selection();
                    a.result(t!("{} добавлено костей.", added));
                });
            }
            Ask::SortBones if p.bones.len() <= 1 => {}
            Ask::SortBones => {
                let layers: HashSet<i32> = p.bones.iter().map(|b| b.layer).collect();
                if layers.len() <= 1 {
                    return self.caution(t!("Все кости уже на одном уровне деформации."));
                }
                let question = t!("Переставить кости так, чтобы все они были на одном уровне деформации?");
                self.confirm(question, ctx, move |a, _| {
                    a.edit("Упорядочить кости", Sections::ALL, classic::flatten_layers);
                    a.settle_selection();
                    a.result(done());
                });
            }
            Ask::AddMaster => {
                let name = by_language("Все родители", batch::MASTER_BONE);
                let has = p.bones.first().is_some_and(|b| b.name == name);
                let question = if has {
                    t!("Уже существует. Добавить?")
                } else {
                    t!("Добавить общую родительскую кость?")
                };
                self.confirm(question, ctx, move |a, _| {
                    a.edit("Добавить главную кость", Sections::ALL, |p| classic::insert_master(p, name));
                    a.settle_selection();
                    a.select(List::Bones, Some(0));
                    a.reveal = true;
                });
            }
            Ask::MergeMorphs => match repeats(p.morphs.iter().map(|m| m.name.as_str())) {
                0 => {}
                more => {
                    let question = t!("Морфы с одинаковым именем: {}. Объединить? (Сливаются только морфы одного вида)", more + 1);
                    self.confirm(question, ctx, |a, _| {
                        a.edit("Объединить одноимённые морфы", Sections::ALL, classic::merge_same_name_morphs);
                        a.settle_selection();
                    });
                }
            },
            Ask::MorphFrame => {
                self.confirm(t!("Нормализовать рамку «表情»? (Только морфы вершин)"), ctx, |a, _| {
                    let (extra, missing) =
                        a.edit("Морфы без рамки в «表情»", Sections::FRAMES, classic::tidy_morph_frame).unwrap_or((0, 0));
                    a.result(match (extra, missing) {
                        (0, 0) => t!("Исправлять нечего.").to_owned(),
                        _ => t!("Лишних записей: {}, недостающих: {} было исправлено.", extra, missing),
                    });
                })
            }
            Ask::ClearUndo => {
                let question = t!("Очистить буфер отмены?\n※ Сделанное до сих пор нельзя будет ни отменить, ни вернуть.");
                self.confirm(question, ctx, |a, _| {
                    if let Some(model) = &mut a.model {
                        model.doc.clear_history();
                    }
                    a.pose_history = Default::default();
                });
            }
            Ask::Copy => {
                match (model.doc.path().map(Path::to_owned), model.doc.is_dirty()) {
                    (Some(path), false) => self.open_copy(Some(path)),
                    (Some(path), true) => {
                        let question = t!("Откроется сохранённый файл.\nОн может отличаться от того, что сейчас в редакторе. Продолжить?");
                        self.confirm(question, ctx, |a, _| a.open_copy(Some(path)));
                    }
                    (None, _) => {
                        self.confirm(t!("Модель ещё не сохранена. Открыть пустое окно?"), ctx, |a, _| a.open_copy(None));
                    }
                }
            }
        }
    }

    fn join_same(&mut self, step: f32) {
        let merge = |p: &mut Pmx| classic::merge_similar_materials(p, step);
        if self.edit("Объединить схожие материалы", Sections::ALL, merge) == Some(0) {
            self.remark(t!("Похожий материал не найден."));
        }
        self.settle_selection();
    }

    fn settle_selection(&mut self) {
        if let Some(model) = &mut self.model {
            model.reconcile();
        }
    }
}

fn four_bones(p: &Pmx) -> Vec<(usize, pmx::Skinning)> {
    let four = |w: &pmx::Skinning| matches!(w, pmx::Skinning::Bdef4 { .. });
    p.vertices.iter().enumerate().filter(|(_, v)| four(&v.skinning)).map(|(i, v)| (i, v.skinning)).collect()
}
