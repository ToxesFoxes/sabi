//! Пакетные правки из меню и окно правки имён.

use std::path::Path;

use eframe::egui;
use pmx_doc::Sections;
use pmx_doc::names::{self, Dictionary, Language};
use pmx_doc::ops::{List, batch};

use crate::app::{OpenModel, WARNING_COLOR, file_name};
use crate::props::section;

/// Команда, которая разом правит всю модель.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Batch {
    NormalizeWeights,
    FixVertexBones,
    FixNormals,
    MergeMaterials,
    MergeBones,
    SortBones,
    MasterBone,
    TipsToOffsets,
    MergeMorphs,
    FrameMorphs,
}

impl Batch {
    /// Команды в порядке меню: название и пояснение.
    pub const ALL: [(Batch, &'static str, &'static str); 10] = [
        (
            Batch::NormalizeWeights,
            "Вершины: нормализовать веса",
            "Веса каждой вершины приводятся к сумме 1, повторы костей складываются, пустые ячейки убираются (BDEF4 с двумя костями становится BDEF2)",
        ),
        (
            Batch::FixVertexBones,
            "Вершины: исправить ссылки на кости",
            "Привязка к несуществующей кости заменяется другой костью той же вершины; SDEF с такой костью становится BDEF2",
        ),
        (
            Batch::FixNormals,
            "Вершины: исправить нормали",
            "Нулевые и нечисловые нормали пересчитываются по граням, заметно не единичные приводятся к единичной длине",
        ),
        (
            Batch::MergeMaterials,
            "Материалы: объединить схожие",
            "Материалы с теми же текстурами и флагами и почти одинаковыми цветами становятся одним; имена не сравниваются",
        ),
        (
            Batch::MergeBones,
            "Кости: объединить одноимённые",
            "Остаётся первая кость с таким именем; вершины, потомки, тела и морфы остальных переходят на неё",
        ),
        (
            Batch::SortBones,
            "Кости: упорядочить по зависимостям",
            "Каждая кость встаёт после родителя и после кости своего слоя, от которой наследует: внутри слоя MMD считает кости по порядку",
        ),
        (
            Batch::MasterBone,
            "Кости: добавить «全ての親»",
            "Главная кость становится первой и родителем всех костей без родителя; в рамке «Root» остаётся только она",
        ),
        (
            Batch::TipsToOffsets,
            "Кости: концевые «…先» в смещения",
            "Скрытая концевая кость, от которой ничего не зависит, заменяется смещением хвоста и удаляется",
        ),
        (
            Batch::MergeMorphs,
            "Морфы: объединить одноимённые",
            "Морфы с одним именем и одного вида становятся одним; смещения одной вершины складываются",
        ),
        (Batch::FrameMorphs, "Морфы: добавить в «表情» морфы без рамки", "Морф, которого нет ни в одной рамке, в MMD не виден на панели"),
    ];
}

/// Насколько могут расходиться цвета материалов, чтобы считаться одинаковыми: один шаг из 256.
const COLOR_TOLERANCE: f32 = 1.0 / 256.0;

/// Выполнить команду. Возвращает сообщение о том, что сделано.
pub fn run(model: &mut OpenModel, what: Batch) -> String {
    let doc = &mut model.doc;
    match what {
        Batch::NormalizeWeights => {
            t!("Нормализовано вершин: {}", doc.edit("Нормализовать веса", Sections::VERTICES, batch::normalize_weights))
        }
        Batch::FixVertexBones => {
            let (sdef, fixed) = doc.edit("Исправить ссылки вершин на кости", Sections::VERTICES, |p| {
                (batch::bad_sdef_to_bdef2(p), batch::fix_vertex_bones(p))
            });
            t!("Исправлено вершин: {}, из SDEF в BDEF2 переведено: {}", fixed, sdef)
        }
        Batch::FixNormals => t!("Исправлено нормалей: {}", doc.edit("Исправить нормали", Sections::VERTICES, batch::fix_normals)),
        Batch::MergeMaterials => {
            let merged = doc.edit("Объединить схожие материалы", Sections::ALL, |p| {
                batch::merge_similar_materials(p, COLOR_TOLERANCE)
            });
            t!("Объединено материалов: {}", merged)
        }
        Batch::MergeBones => {
            t!("Объединено костей: {}", doc.edit("Объединить одноимённые кости", Sections::ALL, batch::merge_same_name_bones))
        }
        Batch::SortBones => t!("Костей сменило место: {}", doc.edit("Упорядочить кости", Sections::ALL, batch::sort_bones)),
        Batch::MasterBone => {
            if doc.edit("Добавить главную кость", Sections::ALL, batch::add_master_bone) {
                t!("Кость «{}» добавлена первой", batch::MASTER_BONE)
            } else {
                t!("Кость «{}» в модели уже есть", batch::MASTER_BONE)
            }
        }
        Batch::TipsToOffsets => {
            t!("Концевых костей заменено смещением: {}", doc.edit("Концевые кости в смещения", Sections::ALL, batch::tips_to_offsets))
        }
        Batch::MergeMorphs => {
            t!("Объединено морфов: {}", doc.edit("Объединить одноимённые морфы", Sections::ALL, batch::merge_same_name_morphs))
        }
        Batch::FrameMorphs => {
            t!("Морфов добавлено в рамку: {}", doc.edit("Морфы без рамки в «表情»", Sections::FRAMES, batch::frame_missing_morphs))
        }
    }
}

// ───────────────────────────── окно имён ─────────────────────────────

const LISTS: [(List, &str); 7] = [
    (List::Bones, "кости"),
    (List::Materials, "материалы"),
    (List::Morphs, "морфы"),
    (List::Frames, "рамки"),
    (List::Bodies, "тела"),
    (List::Joints, "соединения"),
    (List::SoftBodies, "мягкие тела"),
];

/// Состояние окна имён. В историю правок не входит.
pub struct NameTools {
    pub open: bool,
    list: List,
    language: Language,
    /// Имена списком, по одному на строку.
    text: String,
    /// Для какого списка, языка и состояния документа загружен текст.
    loaded: Option<(List, Language, u64)>,
    /// Текст правили и ещё не применили.
    edited: bool,
    find: String,
    replace: String,
    dictionary: Dictionary,
    /// Файл, из которого дополнен словарь.
    dictionary_file: Option<String>,
    overwrite: bool,
}

impl Default for NameTools {
    fn default() -> Self {
        Self {
            open: false,
            list: List::Bones,
            language: Language::Japanese,
            text: String::new(),
            loaded: None,
            edited: false,
            find: String::new(),
            replace: String::new(),
            dictionary: Dictionary::standard(),
            dictionary_file: None,
            overwrite: false,
        }
    }
}

impl NameTools {
    pub fn dictionary(&self) -> &Dictionary {
        &self.dictionary
    }

    /// Дополнить словарь из файла «японское, английское» по строке на имя.
    pub fn load_dictionary(&mut self, path: &Path) -> Result<usize, String> {
        let bytes = std::fs::read(path).map_err(|e| t!("Не удалось прочитать {}: {}", file_name(path), e))?;
        let loaded = Dictionary::parse(&String::from_utf8_lossy(&bytes));
        if loaded.is_empty() {
            return Err(t!("В файле {} нет строк вида «японское, английское»", file_name(path)));
        }
        let count = loaded.len();
        self.dictionary.extend(loaded);
        self.dictionary_file = Some(file_name(path));
        Ok(count)
    }

    /// Строки текста как имена. Один лишний перевод строки в конце не считается именем.
    fn lines(&self, expected: usize) -> Vec<String> {
        if self.text.is_empty() && expected == 0 {
            return Vec::new();
        }
        let mut lines: Vec<String> = self.text.split('\n').map(|line| line.trim_end_matches('\r').to_owned()).collect();
        if lines.len() == expected + 1 && lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines
    }
}

/// Окно правки имён. Возвращает сообщение для строки состояния, если было действие.
pub fn names_window(ctx: &egui::Context, model: &mut OpenModel, tools: &mut NameTools) -> Option<String> {
    if !tools.open {
        return None;
    }
    let mut notice = None;
    let mut open = true;
    crate::pane::Window::new(t!("Имена")).open(&mut open).default_pos(egui::pos2(380.0, 70.0)).default_width(440.0).show(ctx, |ui| {
        ui.horizontal(|ui| {
            let label = ui.label(t!("Чьи имена"));
            let current = LISTS.iter().find(|(list, _)| *list == tools.list).map_or("", |(_, title)| crate::i18n::tr(title));
            egui::ComboBox::from_id_salt("список имён")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for (list, title) in LISTS.map(|(list, title)| (list, crate::i18n::tr(title))) {
                        ui.selectable_value(&mut tools.list, list, title);
                    }
                })
                .response
                .labelled_by(label.id);
            ui.radio_value(&mut tools.language, Language::Japanese, t!("японские"));
            ui.radio_value(&mut tools.language, Language::English, t!("английские"));
        });
        let (list, language) = (tools.list, tools.language);
        let total = list.len(model.doc.pmx());

        // Текст перечитывается при смене списка или языка, а после правки модели —
        // только если в нём нет неприменённых изменений.
        let key = (list, language, model.doc.revision());
        let other_list = tools.loaded.is_none_or(|(l, lang, _)| (l, lang) != (list, language));
        if other_list || (!tools.edited && tools.loaded != Some(key)) {
            tools.text = names::names(model.doc.pmx(), list, language).join("\n");
            tools.loaded = Some(key);
            tools.edited = false;
        }

        section(ui, t!("Списком"));
        ui.weak(t!("По имени на строку, в порядке списка. Текст можно скопировать во внешний редактор и вставить обратно."));
        let label = ui.label(t!("Имена по строкам"));
        egui::ScrollArea::vertical().id_salt("имена списком").max_height(240.0).show(ui, |ui| {
            let edit = egui::TextEdit::multiline(&mut tools.text).desired_rows(10).desired_width(f32::INFINITY);
            if ui.add(edit).labelled_by(label.id).changed() {
                tools.edited = true;
            }
        });
        let lines = tools.lines(total);
        let fits = lines.len() == total;
        if fits {
            ui.weak(t!("Строк: {}", total));
        } else {
            ui.colored_label(WARNING_COLOR, t!("Строк {}, а объектов в списке {}: имена разъедутся, применить нельзя", lines.len(), total));
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(tools.edited && fits, egui::Button::new(t!("Применить список"))).clicked() {
                let changed =
                    model.doc.edit("Имена списком", list.sections(), |p| names::set_names(p, list, language, &lines)).unwrap_or(0);
                tools.edited = false;
                notice = Some(t!("Изменено имён: {}", changed));
            }
            if ui.add_enabled(tools.edited, egui::Button::new(t!("Вернуть как в модели"))).clicked() {
                tools.edited = false;
                tools.loaded = None;
            }
        });

        section(ui, t!("Замена"));
        egui::Grid::new("замена в именах").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            let label = ui.label(t!("Что искать"));
            ui.add(egui::TextEdit::singleline(&mut tools.find).desired_width(f32::INFINITY)).labelled_by(label.id);
            ui.end_row();
            let label = ui.label(t!("На что менять"));
            ui.add(egui::TextEdit::singleline(&mut tools.replace).desired_width(f32::INFINITY)).labelled_by(label.id);
            ui.end_row();
        });
        let matches = names::count_matches(model.doc.pmx(), list, language, &tools.find);
        ui.horizontal(|ui| {
            if ui.add_enabled(matches > 0, egui::Button::new(t!("Заменить в именах"))).clicked() {
                let (from, to) = (tools.find.clone(), tools.replace.clone());
                let changed =
                    model.doc.edit("Замена в именах", list.sections(), |p| names::replace(p, list, language, &from, &to));
                notice = Some(t!("Изменено имён: {}", changed));
            }
            if !tools.find.is_empty() {
                ui.weak(t!("Имён с таким текстом: {}", matches));
            }
        });

        section(ui, t!("Готовые действия"));
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(t!("Сделать уникальными"))
                .on_hover_text(t!("Повторам дописывается _2, _3 и так далее. MMD находит кости и морфы по имени."))
                .clicked()
            {
                let changed = model.doc.edit("Уникальные имена", list.sections(), |p| names::make_unique(p, list, language));
                notice = Some(t!("Переименовано: {}", changed));
            }
            if ui.button(t!("Убрать пробелы по краям")).clicked() {
                let changed = model.doc.edit("Пробелы в именах", list.sections(), |p| names::trim(p, list, language));
                notice = Some(t!("Изменено имён: {}", changed));
            }
            if list == List::Bodies && ui.button(t!("Назвать тела по костям")).clicked() {
                let changed =
                    model.doc.edit("Имена тел по костям", list.sections(), |p| names::bodies_from_bones(p, language));
                notice = Some(t!("Изменено имён: {}", changed));
            }
            if list == List::Joints {
                for (second, title) in [(false, t!("Назвать по первому телу")), (true, t!("Назвать по второму телу"))]
                {
                    if ui.button(title).clicked() {
                        let changed = model.doc.edit("Имена соединений по телам", list.sections(), |p| {
                            names::joints_from_bodies(p, language, second)
                        });
                        notice = Some(t!("Изменено имён: {}", changed));
                    }
                }
            }
        });

        section(ui, t!("Английские имена по словарю"));
        let source = tools.dictionary_file.as_ref().map_or_else(String::new, |file| t!(", дополнен из {}", file));
        ui.weak(t!(
            "В словаре имён: {}{}. Встроены стандартные кости MMD; «左…» и «右…» получают _L и _R.",
            tools.dictionary.len(),
            source
        ));
        ui.checkbox(&mut tools.overwrite, t!("Заменять уже заданные имена"));
        ui.horizontal(|ui| {
            if ui.button(t!("Перевести по словарю")).clicked() {
                let (dictionary, overwrite) = (&tools.dictionary, tools.overwrite);
                let changed = model.doc.edit("Английские имена по словарю", list.sections(), |p| {
                    names::translate(p, list, dictionary, overwrite)
                });
                notice = Some(t!("Задано английских имён: {}", changed));
            }
            if ui
                .button(t!("Дополнить словарь из файла…"))
                .on_hover_text(t!("Текстовый файл: по строке на имя, «японское, английское»"))
                .clicked()
                && let Some(path) = sabi_ui::files::FileDialog::new()
                    .add_filter(t!("Словарь имён"), &["txt", "csv"])
                    .add_filter(t!("Все файлы"), &["*"])
                    .pick_file()
            {
                notice = Some(match tools.load_dictionary(&path) {
                    Ok(count) => t!("Из словаря прочитано имён: {}", count),
                    Err(problem) => problem,
                });
            }
        });
    });
    tools.open = open;
    notice
}
