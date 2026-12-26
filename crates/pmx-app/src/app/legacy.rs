//! Вид «как в старом PMX Editor»: те же меню с теми же названиями, вкладки
//! сверху, кнопки 3D-окна и прежние клавиши. Действия — общие с новым видом.

use super::commands::{COMMANDS, Menu};
use super::customize::Scope;
use super::select::KINDS;
use super::*;

pub(super) enum Entry {
    Line,
    /// Название из старого редактора и команда, которую оно вызывает.
    Do(&'static str, &'static str),
    Sub(&'static str, &'static [Entry]),
    Batch(&'static str, Batch),
    Recent,
    Languages,
    Plugins,
}

use Entry::{Do, Line, Sub};

const FORM: &[(&str, &[Entry])] = &[
    (
        "Файл",
        &[
            Do("Создать", "Создать"),
            Do("Открыть…", "Открыть…"),
            Entry::Recent,
            Do("Сохранить", "Сохранить"),
            Do("Сохранить как…", "Сохранить как…"),
            Line,
            Do("Импорт (добавить)…", "Добавить модель…"),
            Sub("Экспорт", &[Do("OBJ…", "Экспорт в OBJ…"), Do("X…", "Экспорт в X…"), Do("PMD…", "Экспорт в PMD…")]),
            Line,
            Do("Открыть копию программы", "Ещё одно окно программы"),
            Sub(
                "Формат CSV",
                &[
                    Do("Сохранить в файл…", "Экспорт в CSV…"),
                    Do("Открыть файл…", "Импорт из CSV…"),
                    Do("Копировать", "Копировать строки"),
                    Do("Вставить", "Вставить строки"),
                ],
            ),
            Do("Проверка PMX", "Проверка модели"),
            Line,
            Do("Выход", "Выход"),
        ],
    ),
    (
        "Правка",
        &[
            Sub("Списки", &[Do("Отобразить выделение", "Показать в списке"), Do("Выбрать всё", "Выбрать всё")]),
            Line,
            Do("Отменить", "Отменить"),
            Do("Вернуть", "Повторить"),
            Do("История изменений…", "История изменений…"),
            Line,
            Do("Редактор тегов…", "Теги модели…"),
            Do("Коррекция имён…", "Имена…"),
            Line,
            Sub(
                "Вершины",
                &[
                    Entry::Batch("Исправить кости", Batch::FixVertexBones),
                    Entry::Batch("Исправить нормали", Batch::FixNormals),
                    Do("Выбрать одиночные", "Вершины без граней"),
                    Entry::Batch("Нормализовать вес", Batch::NormalizeWeights),
                    Do("Исправить SDEF-C", "Исправить точки SDEF"),
                    Do("SDEF → BDEF2", "Привязка BDEF"),
                ],
            ),
            Sub("Полигоны", &[Do("Удалить дефектные", "Удалить вырожденные грани"), Do("Удалить похожие", "Удалить повторные грани")]),
            Sub(
                "Материалы",
                &[
                    Entry::Batch("Объединить схожие", Batch::MergeMaterials),
                    Do("Ограничить цвета до 0…1", "Ограничить цвета материалов"),
                    Line,
                    Do("Просмотр текстуры…", "Просмотр текстуры…"),
                    Do("Просмотр сферы…", "Просмотр сферы…"),
                    Do("Просмотр тун…", "Просмотр toon…"),
                    Do("Следить за текстурой", "Следить за текстурами"),
                ],
            ),
            Sub(
                "Кости",
                &[
                    Entry::Batch("Объединить одноимённые", Batch::MergeBones),
                    Entry::Batch("Концевые кости в смещения", Batch::TipsToOffsets),
                    Entry::Batch("Сортировать", Batch::SortBones),
                    Entry::Batch("Добавить главную", Batch::MasterBone),
                ],
            ),
            Sub("Морфы", &[Entry::Batch("Объединить", Batch::MergeMorphs)]),
            Line,
            Entry::Plugins,
        ],
    ),
    (
        "Вид",
        &[
            Do("Новый вид программы", "Вид как в PMX Editor"),
            Do("Настройка интерфейса…", "Настройка интерфейса…"),
            Do("Настройки…", "Настройки…"),
            Entry::Languages,
            Do("Поверх окон", "Поверх всех окон"),
        ],
    ),
    (
        "Справка",
        &[
            Do("Найти команду…", "Найти команду…"),
            Do("Сочетания клавиш", "Сочетания клавиш"),
            Do("Проверить обновления…", "Проверить обновления…"),
            Do("О программе", "О программе"),
        ],
    ),
];

const VIEW: &[(&str, &[Entry])] = &[
    (
        "Правка",
        &[
            Do("Отменить", "Отменить"),
            Do("Вернуть", "Повторить"),
            Do("История изменений…", "История изменений…"),
            Line,
            Do("Выбрать всё", "Выбрать всё"),
            Do("Вернуть выбор", "Вернуть прежний выбор"),
            Do("Инвертировать выделение", "Обратить выбор вершин"),
            Do("Показать все вершины", "Показать всё скрытое"),
            Line,
            Sub(
                "Объект",
                &[
                    Do("Удалить", "Удалить выбранное"),
                    Do("Создать зеркальный", "Зеркальная пара"),
                    Sub(
                        "Выровнять по первому",
                        &[
                            Do("XYZ", "Поставить как главный"),
                            Do("X", "Поставить как главный: X"),
                            Do("Y", "Поставить как главный: Y"),
                            Do("Z", "Поставить как главный: Z"),
                        ],
                    ),
                    Do("Позиция…", "Параметры объекта…"),
                    Do("Выбрать ближайшие…", "Ближние вершины…"),
                ],
            ),
            Sub(
                "Вершина",
                &[
                    Do("Выбрать", "Показать только выбранное"),
                    Do("Скрыть", "Скрыть выбранное"),
                    Do("Показать полигон", "Работать с гранями"),
                    Sub(
                        "Добавить объект",
                        &[
                            Do("Кость", "Кость посередине вершин"),
                            Do("Кость с весом", "Кость для вершин"),
                            Do("Каркас — сфера", "Шар вокруг вершин"),
                            Do("Каркас — куб", "Коробка вокруг вершин"),
                            Do("Каркас — капсула", "Капсула вокруг вершин"),
                        ],
                    ),
                    Do("Размер контура…", "Толщина контура вершин…"),
                    Do("UV-декаль: кадры…", "Морфы кадров…"),
                    Line,
                    Do("Объединить вершины", "Собрать в одну вершину"),
                    Do("Объединить ближние…", "Слить близкие вершины…"),
                    Do("Скопировать с другой модели…", "Взять из другой модели…"),
                    Do("Удалить", "Удалить вершины"),
                ],
            ),
            Sub(
                "Полигон",
                &[
                    Do("Обратить", "Вывернуть грани"),
                    Do("Обратить по диагонали", "Повернуть диагональ"),
                    Line,
                    Do("Удалить", "Удалить грани"),
                    Do("Удалить дефектные", "Удалить вырожденные грани"),
                    Do("Удалить похожие", "Удалить повторные грани"),
                    Line,
                    Do("Усечение", "Отделить в новый материал"),
                    Do("Исключить", "Оторвать грани"),
                    Do("Разделить на отдельные вершины", "Оторвать каждую грань"),
                    Do("Выбрать смежные вершины", "Связанный кусок"),
                    Do("Выделить соседние полигоны", "Расширить выбор"),
                ],
            ),
            Sub(
                "Кость",
                &[
                    Do("Выбрать дочерние", "Кости с потомками"),
                    Do("Отразить выделение", "Парные кости"),
                    Do("Создать ИК…", "IK к выбранной кости…"),
                    Do("Дублировать", "Дублировать над костью"),
                    Do("Дублировать дочерние", "Дублировать под костью"),
                    Do("Создать промежуточную", "Промежуточные кости"),
                    Do("Связать", "Соединить цепочкой"),
                    Do("Создать каркас и привязку…", "Тела по выбранным костям…"),
                    Line,
                    Do("Корректировать ось", "Закрепить ось вращения"),
                    Do("Установить локальную ось", "Локальные оси по направлению"),
                    Do("Сбросить локальную ось", "Убрать локальные оси"),
                ],
            ),
            Sub(
                "Нормаль",
                &[Do("Усреднить", "Сгладить нормали"), Do("Из полигонов", "Пересчитать нормали"), Do("Развернуть", "Развернуть нормали")],
            ),
            Sub("Наложение UV", &[Do("Создать с вида", "Развёртка с вида"), Do("Редактор UV…", "Развёртка UV…")]),
            Sub(
                "Вес",
                &[
                    Do("По позиции костей…", "Веса по близости костей…"),
                    Do("Сгладить", "Сгладить веса"),
                    Do("Отразить вершину", "Отразить веса"),
                    Do("Перенести с модели…", "Перенести веса с модели…"),
                    Sub("Выбрать половину", &[Do("Правую", "Правая половина"), Do("Левую", "Левая половина")]),
                    Line,
                    Do("SDEF", "Привязка SDEF"),
                    Do("QDEF", "Привязка QDEF"),
                    Do("BDEF", "Привязка BDEF"),
                ],
            ),
            Line,
            Do("Отразить модель", "Отзеркалить сетку"),
            Do("Создать примитив…", "Создать фигуру…"),
        ],
    ),
    (
        "Вид",
        &[
            Do("Параметры отображения…", "Параметры отображения…"),
            Sub(
                "Центр вращения камеры",
                &[
                    Do("Сброс", "Вращать вокруг модели"),
                    Do("Вершина", "Вращать вокруг вершин"),
                    Do("Кость", "Вращать вокруг кости"),
                    Do("Полигон", "Вращать вокруг граней"),
                ],
            ),
            Do("4-х оконный режим", "Четыре вида"),
            Do("Сброс вида", "Показать модель целиком"),
            Line,
            Do("Параметры выделения…", "Параметры выбора…"),
            Do("Маскировка…", "Маскировка…"),
            Do("Параметры объекта…", "Параметры объекта…"),
            Do("Расширенное редактирование…", "Построение щелчками…"),
            Do("Рисование веса", "Кисть весов"),
            Do("Помощник выделения…", "Наборы выбора…"),
            Do("Просмотр трансформаций", "Режим позы"),
        ],
    ),
    (
        "Инфо",
        &[
            Do("Измерения", "Измерения"),
            Do("Проигрыватель движений…", "Открыть движение VMD…"),
            Do("Добавить второе движение…", "Добавить движение поверх…"),
            Do("Сила тяжести…", "Сила тяжести…"),
        ],
    ),
];

/// Клавиши старого редактора там, где они отличаются от обычных.
pub(super) const KEYS: &[(&str, &str, Scope)] = &[
    ("Создать", "Ctrl+N", Scope::Lists),
    ("Показать в списке", "Ctrl+L", Scope::Lists),
    ("Выбрать всё", "Ctrl+A", Scope::Any),
    ("Вернуть прежний выбор", "Ctrl+Q", Scope::View),
    ("Обратить выбор вершин", "Ctrl+R", Scope::Any),
    ("Показать всё скрытое", "Ctrl+I", Scope::Any),
    ("Ближние вершины…", "Ctrl+N", Scope::View),
    ("Показать только выбранное", "Ctrl+K", Scope::Any),
    ("Скрыть выбранное", "Ctrl+H", Scope::Any),
    ("Работать с гранями", "F", Scope::Any),
    ("Кость для вершин", "Ctrl+W", Scope::View),
    ("Собрать в одну вершину", "Ctrl+J", Scope::Any),
    ("Удалить вершины", "Shift+Delete", Scope::Any),
    ("Повернуть диагональ", "Ctrl+L", Scope::View),
    ("Оторвать грани", "Ctrl+E", Scope::Any),
    ("Расширить выбор", "Ctrl+X", Scope::Any),
    ("Сгладить нормали", "Ctrl+B", Scope::Any),
    ("Веса по близости костей…", "Ctrl+M", Scope::Any),
    ("Создать фигуру…", "Ctrl+P", Scope::View),
    ("Найти команду…", "Ctrl+P", Scope::Lists),
    ("Параметры отображения…", "F1", Scope::Any),
    ("Параметры выбора…", "F2", Scope::Any),
    ("Маскировка…", "F3", Scope::Any),
    ("Параметры объекта…", "F4", Scope::Any),
    ("Построение щелчками…", "F5", Scope::Any),
    ("Кисть весов", "F6", Scope::Any),
    ("Наборы выбора…", "F7", Scope::Any),
    ("Режим позы", "F9", Scope::Any),
    ("Четыре вида", "F12", Scope::Any),
    ("Вращать вокруг модели", "Ctrl+1", Scope::Any),
    ("Вращать вокруг вершин", "Ctrl+2", Scope::Any),
    ("Вращать вокруг кости", "Ctrl+3", Scope::Any),
    ("Вращать вокруг граней", "Ctrl+4", Scope::Any),
    ("Показывать манипулятор", "H", Scope::Any),
    ("Выбор щелчком", "1", Scope::Any),
    ("Выбор рамкой", "2", Scope::Any),
    ("Выбор обводкой", "3", Scope::Any),
    ("Выбор кистью", "4", Scope::Any),
    ("Выбор по граням", "5", Scope::Any),
    ("Выбор кругом", "6", Scope::Any),
    ("Мышь не выбирает", "0", Scope::Any),
    ("Работать с вершинами", "V", Scope::Any),
    ("Работать с костями", "B", Scope::Any),
    ("Работать с телами", "D", Scope::Any),
    ("Работать с соединениями", "J", Scope::Any),
    ("Показывать вершины", "X", Scope::Any),
    ("Показывать нормали", "N", Scope::Any),
    ("Только лицевая сторона", "Z", Scope::Any),
    ("Показывать рёбра", "W", Scope::Any),
    ("Без перспективы", "O", Scope::Any),
    // Этих клавиш в старом редакторе не было: нажатие не должно ничего менять.
    ("Манипулятор: двигать", "", Scope::Any),
    ("Манипулятор: вращать", "", Scope::Any),
    ("Манипулятор: растягивать", "", Scope::Any),
    ("Нож", "", Scope::Any),
    ("Развёртка UV…", "", Scope::Any),
    ("Связанный кусок", "", Scope::Any),
    ("Спереди", "", Scope::Any),
    ("Сзади", "", Scope::Any),
    ("Справа", "", Scope::Any),
    ("Слева", "", Scope::Any),
    ("Сверху", "", Scope::Any),
    ("Показать модель целиком", "", Scope::Any),
    ("Показать выбранное", "", Scope::Any),
];

pub(super) const TOOLBAR: &[&str] =
    &["Создать", "Открыть…", "Сохранить", "", "Отменить", "Повторить", "", "Проверка модели", "Авточистка", "Нож", "Настройка интерфейса…"];

/// Кнопки операций 3D-окна: буква, как на старой панели, и команда.
const OPERATIONS: &[(&str, &str, &str)] = &[
    ("О", "O", "Параметры отображения…"),
    ("Л", "L", "Параметры выбора…"),
    ("М", "M", "Маскировка…"),
    ("Б", "E", "Параметры объекта…"),
    ("Ш", "C", "Построение щелчками…"),
    ("В", "W", "Кисть весов"),
    ("П", "H", "Наборы выбора…"),
    ("Т", "T", "Режим позы"),
];

pub(super) const TOOLS: &[&str] =
    &["Выбор щелчком", "Выбор рамкой", "Выбор обводкой", "Выбор кистью", "Выбор по граням", "Выбор кругом", "Мышь не выбирает"];

/// Переключатели нижней полосы 3D-окна.
const SHOWN: &[(&str, &str)] = &[
    ("Кости", "Показывать кости"),
    ("Вершины", "Показывать вершины"),
    ("Нормали", "Показывать нормали"),
    ("Каркас", "Показывать рёбра"),
    ("Тела", "Показывать тела"),
    ("Привязки", "Показывать соединения"),
    ("Спереди", "Только лицевая сторона"),
    ("Вес", "Показывать веса цветом"),
    ("Ось", "Показывать пол"),
    ("Контур", "Показывать контур"),
    ("Тень", "Показывать тень на полу"),
    ("Своя тень", "Показывать свою тень"),
    ("Без перспективы", "Без перспективы"),
];

const TABS: &[(Tab, &str)] = &[
    (Tab::Info, "Инфо"),
    (Tab::Vertices, "Вершины"),
    (Tab::Faces, "Полигоны"),
    (Tab::Materials, "Материалы"),
    (Tab::Bones, "Кости"),
    (Tab::Morphs, "Морф"),
    (Tab::Frames, "Контроллеры"),
    (Tab::Bodies, "Каркасы"),
    (Tab::Joints, "Привязки"),
    (Tab::SoftBodies, "Мягкие тела"),
    (Tab::Textures, "Текстуры"),
    (Tab::Check, "Проверка"),
];

/// Обойти все пункты меню, вызывающие команды.
pub(super) fn for_each_command(visit: &mut dyn FnMut(&'static str, &'static str)) {
    fn walk(entries: &'static [Entry], visit: &mut dyn FnMut(&'static str, &'static str)) {
        for entry in entries {
            match entry {
                Do(label, title) => visit(label, title),
                Sub(_, inner) => walk(inner, visit),
                _ => {}
            }
        }
    }
    FORM.iter().chain(VIEW).for_each(|(_, entries)| walk(entries, visit));
    OPERATIONS.iter().for_each(|(.., title)| visit(title, title));
    SHOWN.iter().for_each(|(label, title)| visit(label, title));
    TOOLS.iter().for_each(|title| visit(title, title));
}

impl App {
    /// Меню главного окна старого редактора; всё новое собрано под «Ещё».
    pub(super) fn legacy_menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            for (title, entries) in FORM {
                ui.menu_button(crate::i18n::tr(title), |ui| self.entries(ui, entries));
            }
            ui.menu_button(t!("Ещё"), |ui| {
                for (menu, title) in Menu::ALL {
                    if menu != Menu::Help {
                        ui.menu_button(crate::i18n::tr(title), |ui| self.menu_body(ui, menu));
                    }
                }
            });
        });
    }

    fn entries(&mut self, ui: &mut egui::Ui, entries: &[Entry]) {
        ui.set_min_width(200.0);
        let ctx = ui.ctx().clone();
        for entry in entries {
            match entry {
                Line => drop(ui.separator()),
                Do(label, title) => {
                    if let Some(command) = COMMANDS.iter().find(|c| c.title == *title && self.offers(c)) {
                        self.menu_item(ui, &ctx, command, label);
                    }
                }
                Sub(label, inner) => drop(ui.menu_button(crate::i18n::tr(label), |ui| self.entries(ui, inner))),
                Entry::Batch(label, what) => {
                    if ui.add_enabled(self.model.is_some(), egui::Button::new(crate::i18n::tr(label))).clicked() {
                        ui.close();
                        self.run_batch(*what);
                    }
                }
                Entry::Recent => self.recent_menu(ui, &ctx),
                Entry::Plugins => {
                    ui.menu_button(t!("Плагины"), |ui| self.menu_body(ui, Menu::Plugins));
                }
                Entry::Languages => {
                    ui.menu_button(t!("Переключение языка"), |ui| {
                        for (code, name) in crate::i18n::languages() {
                            if ui.selectable_label(self.settings.language == code, name).clicked() {
                                ui.close();
                                self.change_settings(Settings { language: code, ..self.settings.clone() }, &ctx);
                            }
                        }
                    });
                }
            }
        }
    }

    /// Вкладки главного окна над списком.
    pub(super) fn legacy_tabs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (tab, title) in TABS {
                if *tab == Tab::SoftBodies && !self.settings.has(crate::settings::Module::Physics) {
                    continue;
                }
                if ui.selectable_label(self.tab == *tab, crate::i18n::tr(title)).clicked() && self.tab != *tab {
                    self.tab = *tab;
                    self.filter.clear();
                }
            }
        });
        ui.separator();
    }

    /// Меню и кнопки над 3D-видом, как в отдельном 3D-окне старого редактора.
    pub(super) fn legacy_view_top(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            for (title, entries) in VIEW {
                // Меню главного окна называются так же: в дереве доступности их различает приписка.
                let name = crate::i18n::tr(title);
                let shown = ui.menu_button(name, |ui| self.entries(ui, entries));
                shown.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("3D: {}", name)));
            }
        });
        if !self.settings.show_view_tools {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.weak(t!("Выделение:"));
            for (kind, letter, title) in [
                (KINDS[0], t!("В"), "Работать с вершинами"),
                (KINDS[1], t!("П"), "Работать с гранями"),
                (KINDS[2], t!("К"), "Работать с костями"),
                (KINDS[3], t!("С"), "Работать с телами"),
                (KINDS[4], t!("З"), "Работать с соединениями"),
            ] {
                let on = self.kind_on(kind);
                self.letter_button(ui, letter, title, on);
            }
            ui.separator();
            ui.weak(t!("Инструмент:"));
            self.command_buttons(ui, TOOLS.iter().copied());
            ui.separator();
            ui.weak(t!("Операция:"));
            for (letter, latin, title) in OPERATIONS {
                let on = COMMANDS.iter().find(|c| c.title == *title).and_then(|c| c.on).is_some_and(|on| on(self));
                self.letter_button(ui, if crate::i18n::is_russian() { letter } else { latin }, title, on);
            }
            ui.separator();
            self.command_buttons(ui, ["Показывать манипулятор", "Четыре вида"]);
        });
    }

    fn letter_button(&mut self, ui: &mut egui::Ui, letter: &str, title: &'static str, on: bool) {
        let Some(command) = COMMANDS.iter().find(|c| c.title == title) else { return };
        let (name, keys) = (crate::i18n::tr(title), self.keys.of(title));
        let hint = format!("{name}   {keys}\n{}", crate::i18n::tr(command.hint));
        let enabled = (command.ready)(self);
        let button = egui::Button::new(egui::RichText::new(letter).strong()).selected(on).min_size(egui::vec2(24.0, 24.0));
        let response = ui.add_enabled(enabled, button);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, on, t!("Кнопка: {}", name)));
        if response.on_hover_text(hint.as_str()).on_disabled_hover_text(hint.as_str()).clicked() {
            (command.run)(self, &ui.ctx().clone());
        }
    }

    pub(super) fn legacy_view_bottom(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for (label, title) in SHOWN {
                let Some(command) = COMMANDS.iter().find(|c| c.title == *title) else { continue };
                let on = command.on.is_some_and(|on| on(self));
                let name = crate::i18n::tr(label);
                let response = ui.add_enabled((command.ready)(self), egui::Button::selectable(on, name));
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, t!("3D: {}", name)));
                if response.on_hover_text(crate::i18n::tr(command.hint)).clicked() {
                    (command.run)(self, &ui.ctx().clone());
                }
            }
        });
    }
}
