//! Вид «как в старом PMX Editor»: те же меню с теми же названиями, вкладки
//! сверху, кнопки 3D-окна и прежние клавиши. Действия — общие с новым видом.

use super::asks::Ask;
use super::commands::{COMMANDS, Command};
use super::customize::Scope;
use super::select::KINDS;
use super::*;
use crate::icons::Icon;
use crate::settings::Habits;
use crate::settings::OldMode;

pub(super) enum Entry {
    Line,
    /// Название из старого редактора и команда, которую оно вызывает. После `|` — клавиша доступа.
    Do(&'static str, &'static str),
    /// Правка, о которой сначала спрашивают.
    Ask(&'static str, Ask),
    Sub(&'static str, &'static [Entry]),
    /// Пункт, который в старом редакторе всегда серый.
    Off(&'static str),
    /// Переключатель привычки старого редактора.
    Habit(&'static str, fn(&mut Habits) -> &mut bool),
    /// То же, но включение сначала подтверждают: с ним программа может работать медленнее.
    Slow(&'static str, fn(&mut Habits) -> &mut bool),
    /// Показать на всех вкладках японские (`false`) или английские имена.
    Names(&'static str, bool),
    Plugins(&'static str),
}

use Entry::{Do, Line, Sub};

const FORM: &[(&str, &[Entry])] = &[
    (
        "Файл|F",
        &[
            Do("Создать|P", "Создать"),
            Do("Открыть…|O", "Открыть…"),
            Line,
            Do("Сохранить как…|S", "Сохранить как…"),
            Do("Сохранить|U", "Сохранить"),
            Line,
            Sub(
                "Формат сохранения|M",
                &[
                    Sub(
                        "Версия PMX|V",
                        &[
                            Do("Автовыбор|A", "Версия файла: автовыбор"),
                            Line,
                            Do("2.0|L", "Версия файла 2.0"),
                            Do("2.1|N", "Версия файла 2.1"),
                        ],
                    ),
                    Entry::Habit("Автовыбор добав. UV|U", |h| &mut h.fits_uv),
                ],
            ),
            Line,
            Do("Импорт…|I", "Импорт…"),
            Do("Экспорт…|X", "Экспорт…"),
            Line,
            Entry::Habit("Автозагрузка и сохранение анкера|A", |h| &mut h.keep_anchors),
            Line,
            Entry::Ask("Открыть копию программы…|D", Ask::Copy),
            Line,
            Sub(
                "Формат CSV|T",
                &[
                    Do("Сохранить…|S", "Экспорт в CSV…"),
                    Do("Открыть…|O", "Импорт из CSV…"),
                    Line,
                    Do("Копировать|C", "Копировать модель в CSV"),
                    Do("Вставить|V", "Вставить модель из CSV"),
                ],
            ),
            Line,
            Do("Проверка PMX…|F", "Проверка модели"),
        ],
    ),
    (
        "Правка|E",
        &[
            Sub(
                "Списки|L",
                &[
                    Do("Обновить|U", "Обновить списки"),
                    Line,
                    Sub(
                        "Отображать выделение|M",
                        &[
                            Entry::Slow("Вершин|V", |h| &mut h.lists_follow[0]),
                            Entry::Slow("Полигонов|F", |h| &mut h.lists_follow[1]),
                            Line,
                            Entry::Habit("Костей|B", |h| &mut h.lists_follow[2]),
                            Entry::Habit("Каркасов|P", |h| &mut h.lists_follow[3]),
                            Entry::Habit("Привязок|J", |h| &mut h.lists_follow[4]),
                        ],
                    ),
                    Do("Отобразить выделение|L", "Показать в списке"),
                    Line,
                    Entry::Habit("Подавлять переход по меткам|R", |h| &mut h.no_jumps),
                    Do("Отмена перехода|M", "Вернуться после перехода"),
                ],
            ),
            Line,
            Do("Отмена|U", "Отменить"),
            Do("Вернуть|R", "Повторить"),
            Line,
            Entry::Ask("Очистить буфер действий|C", Ask::ClearUndo),
            Line,
            Sub(
                "Архив|A",
                &[
                    Do("Открыть…|S", "Архив…"),
                    Do("Добавить|P", "Отложить в архив"),
                    Line,
                    Entry::Habit("Инициализация при открытии|I", |h| &mut h.archive_fresh),
                    Entry::Habit("Автодобавление|A", |h| &mut h.archive_auto),
                    Line,
                    Entry::Habit("Восстанавливать путь к файлу|R", |h| &mut h.archive_path),
                ],
            ),
            Line,
            Do("Редактор тегов…|T", "Теги модели…"),
            Do("Коррекция имён…|N", "Имена…"),
            Line,
            Sub(
                "Вершины|V",
                &[
                    Entry::Ask("Исправить кости|B", Ask::RepairBones),
                    Entry::Ask("Исправить нормали|R", Ask::RepairNormals),
                    Entry::Ask("Выбрать одиночные вершины|F", Ask::Lonely),
                    Line,
                    Entry::Ask("Нормализовать|N", Ask::Normalize),
                    Entry::Habit("Нормализировать вес|W", |h| &mut h.sum_weights),
                    Line,
                    Entry::Ask("Нормализовать значения SDEF-C|C", Ask::SdefCentres),
                    Entry::Ask("Неверные значения SDEF в BDEF2|D", Ask::BadSdef),
                ],
            ),
            Entry::Off("Полигоны|F"),
            Sub(
                "Материалы|M",
                &[
                    Entry::Ask("Объединить|M", Ask::JoinAll),
                    Line,
                    Entry::Ask("Объединить схожие|K", Ask::JoinSame),
                    Entry::Ask("Объединить с похожим цветом|L", Ask::JoinSameColor),
                    Line,
                    Entry::Habit("Значения цвета от 0 до 1|Z", |h| &mut h.limit_colors),
                    Line,
                    Do("Выбрать по маске|P", "Выбрать видимые материалы"),
                    Line,
                    Do("Просмотр текстуры…|X", "Просмотр текстуры…"),
                    Do("Просмотр сферы…|S", "Просмотр сферы…"),
                    Do("Просмотр тун-шейдера…|T", "Просмотр toon…"),
                    Line,
                    Do("Следить за файлом текстуры|W", "Следить за текстурами"),
                ],
            ),
            Sub(
                "Кости|B",
                &[
                    Entry::Ask("Объединить с похожим именем|M", Ask::MergeBones),
                    Entry::Ask("Скрыть|U", Ask::HideTips),
                    Line,
                    Entry::Ask("Убрать с привязок со смещением|O", Ask::ToOffsets),
                    Entry::Ask("Добавить к привязкам со смещением|R", Ask::FromOffsets),
                    Line,
                    Entry::Habit("Проверять последовательность (красный)|I", |h| &mut h.mark_order),
                    Line,
                    Entry::Ask("Сортировать|L", Ask::SortBones),
                    Line,
                    Entry::Ask("Добавить главную|J", Ask::AddMaster),
                ],
            ),
            Sub(
                "Морфы|M",
                &[Entry::Ask("Объединить со схожим именем|M", Ask::MergeMorphs), Line, Entry::Ask("Нормализовать|N", Ask::MorphFrame)],
            ),
            Line,
            Do("Открыть плагин…|G", "Загрузка внешних плагинов…"),
            Entry::Plugins("Плагины|P"),
        ],
    ),
    (
        "Вид|V",
        &[
            Do("3D Редактор PMX…|S", "3D-окно"),
            Line,
            Entry::Habit("Синхронизировать|V", |h| &mut h.sync_view),
            Line,
            Sub(
                "Параметры дочернего окна|U",
                &[Entry::Habit("Следовать|S", |h| &mut h.follow), Entry::Habit("Ограничить расположение|L", |h| &mut h.inside)],
            ),
            Line,
            Sub("Переключение языка|C", &[Entry::Names("Японский|J", false), Entry::Names("Английский|E", true)]),
            Line,
            Do("Поверх окон|M", "Поверх всех окон"),
        ],
    ),
    ("Справка|I", &[Do("О программе…|V", "О программе")]),
];

const VIEW: &[(&str, &[Entry])] = &[
    // Этот пункт старый редактор показывает, но открыть не даёт.
    ("Файл|F", &[]),
    (
        "Правка|E",
        &[
            Do("Обновить|P", "Обновить списки"),
            Line,
            Do("Отменить|U", "Отменить"),
            Do("Вернуть|R", "Повторить"),
            Line,
            Do("Выбрать всё|A", "Выбрать всё"),
            Do("Вернуть выбор|U", "Вернуть прежний выбор"),
            Line,
            Do("Инвертировать выделение|R", "Обратить выбор вершин"),
            Line,
            Do("Показать все вершины|J", "Показать всё скрытое"),
            Line,
            Sub(
                "Объект|O",
                &[
                    Do("Удалить|R", "Удалить объекты"),
                    Line,
                    Do("Создать зеркальный|M", "Зеркальная пара"),
                    Line,
                    Sub(
                        "Выровнять по первому элементу|P",
                        &[
                            Do("XYZ|A", "Поставить как главный"),
                            Line,
                            Do("X|X", "Поставить как главный: X"),
                            Do("Y|Y", "Поставить как главный: Y"),
                            Do("Z|Z", "Поставить как главный: Z"),
                        ],
                    ),
                    Sub(
                        "Выровнять, основываясь на позиции|L",
                        &[
                            Do("XYZ|A", "Поставить на позицию помощника"),
                            Line,
                            Do("X|X", "Поставить на позицию помощника: X"),
                            Do("Y|Y", "Поставить на позицию помощника: Y"),
                            Do("Z|Z", "Поставить на позицию помощника: Z"),
                        ],
                    ),
                    Line,
                    Do("Копировать позицию|C", "Скопировать место"),
                    Do("Применить позицию|O", "Поставить в скопированное место"),
                    Do("Позиция из буфера|W", "Поставить в место из буфера"),
                    Line,
                    Do("Выбрать ближайший|Q", "Оставить самое близкое"),
                    Do("Выбрать ближайшие|N", "Оставить ближние к камере"),
                ],
            ),
            Sub(
                "Вершина|V",
                &[
                    Do("Выбрать|K", "Показать только выбранное"),
                    Do("Скрыть|H", "Скрыть выбранное"),
                    Do("Показать полигон|F", "Выбрать грани вершин"),
                    Line,
                    Sub(
                        "Добавить объект|C",
                        &[
                            Do("Кость|B", "Кость посередине вершин"),
                            Do("Кость с весом|W", "Кость для вершин"),
                            Line,
                            Do("Каркас - Сфера|P", "Шар вокруг вершин"),
                            Do("Каркас - Куб|X", "Коробка вокруг вершин"),
                        ],
                    ),
                    Line,
                    Sub(
                        "Размер контура|E",
                        &[
                            Do("0|0", "Вершины без контура"),
                            Do("1 (1)", "Обычный контур вершин"),
                            Line,
                            Do("Другой…|V", "Толщина контура вершин…"),
                        ],
                    ),
                    Line,
                    Do("Создать UV-декаль|D", "UV-декаль"),
                    Do("Диапазон декали…|S", "Область декали…"),
                    Line,
                    Do("Объединить вершины|J", "Собрать в одну вершину"),
                    Do("Объединить ближние|N", "Слить близкие вершины…"),
                    Entry::Habit("Усреднять нормали|G", |h| &mut h.average_normals),
                    Line,
                    Do("Копировать UV…|U", "Скопировать UV между наборами…"),
                    Line,
                    Do("Удалить|R", "Удалить вершины"),
                ],
            ),
            Sub(
                "Полигон|F",
                &[
                    Do("Обратить|R", "Вывернуть грани"),
                    Do("Обратить по диагонали|L", "Повернуть диагональ"),
                    Do("Удалить|D", "Удалить грани"),
                    Line,
                    Do("Удалить дефектные|N", "Удалить вырожденные грани"),
                    Do("Удалить похожие|P", "Удалить повторы среди выбранных"),
                    Do("Удалить с похожим материалом|Q", "Удалить повторы в одном материале"),
                    Line,
                    Do("Усечение|T", "Усечь в новый материал"),
                    Do("Раздельное усечение|K", "Усечь, оторвав вершины"),
                    Line,
                    Do("Исключить|E", "Оторвать грани"),
                    Line,
                    Do("Выбрать смежные вершины|S", "Вершины выбранных граней"),
                    Line,
                    Do("Разделить на отдельные вершины|V", "Оторвать каждую грань"),
                    Do("Нормаль полигона из вершин|N", "Нормали по граням"),
                    Line,
                    Do("Выделить соседние полигоны|X", "Соседние грани"),
                ],
            ),
            Sub(
                "Кость|B",
                &[
                    Do("Выбрать|S", "Удерживать выбор костей"),
                    Line,
                    Do("Выбрать дочерние|C", "Кости с потомками"),
                    Do("Отразить выделение|M", "Отразить кости на другую сторону"),
                    Line,
                    Do("Создать ИК|I", "Создать IK из выбранных костей"),
                    Line,
                    Do("Дублировать|D", "Дублировать над костью"),
                    Do("Дублировать дочерние|C", "Дублировать под костью"),
                    Do("Создать промежуточную|W", "Промежуточные кости"),
                    Line,
                    Do("Связать|A", "Операционные кости"),
                    Line,
                    Entry::Habit("Создавать из видимых|V", |h| &mut h.shown_bones_only),
                    Do("Создать каркас|B", "Тела на костях"),
                    Do("Создать динамический каркас|P", "Динамические тела на костях"),
                    Do("Создать привязку|J", "Соединения на костях"),
                    Do("Создать каркас и привязку|X", "Тела и соединения на костях"),
                    Line,
                    Do("Корректировать ось|F", "Закрепить ось вращения"),
                    Do("Копировать вектор направления|U", "Скопировать направление кости"),
                    Line,
                    Do("Установить локальную ось|L", "Локальные оси по направлению"),
                    Do("Сбросить локальную ось|K", "Убрать локальные оси"),
                ],
            ),
            Line,
            Sub(
                "Нормаль|N",
                &[
                    Do("Усреднить|A", "Общая нормаль"),
                    Do("Усреднить ближние|N", "Сгладить нормали"),
                    Line,
                    Do("Усреднить нормали полигонов|F", "Пересчитать нормали"),
                    Line,
                    Do("Развернуть|R", "Развернуть нормали"),
                ],
            ),
            Do("Показать вершины без контура|V", "Показать необычный контур"),
            Line,
            Sub("Наложение UV|S", &[Do("Создать...|M", "Морфы кадров…"), Line, Do("Привязать текстуры|J", "Картинка из кадров…")]),
            Line,
            Sub(
                "Вес|W",
                &[
                    Do("Редактировать анкер…|K", "Редактировать анкер…"),
                    Line,
                    Do("Сбросить всё|I", "Сбросить все веса"),
                    Do("Сбросить выделенное|J", "Сбросить веса выбранных"),
                    Line,
                    Do("Усреднить|A", "Выровнять вес кости"),
                    Do("Сгладить|B", "Приблизить вес кости к среднему"),
                    Do("Параметр сглаживания…|C", "Сила сглаживания веса…"),
                    Line,
                    Sub(
                        "Применить всё|P",
                        &[
                            Do("По позиции|P", "Привязать к ближайшей кости"),
                            Do("По оси|X", "Привязать к ближайшей кости по оси"),
                            Line,
                            Entry::Habit("Только выбранная кость|B", |h| &mut h.chosen_bones_only),
                            Entry::Habit("Положение полигона|F", |h| &mut h.weights_by_face),
                        ],
                    ),
                    Line,
                    Sub("Выбрать половину модели|S", &[Do("Правую|R", "Правая половина"), Do("Левую|L", "Левая половина")]),
                    Do("Отразить вершину…|N", "Отразить веса"),
                    Line,
                    Do("SDEF|D", "Привязка SDEF"),
                    Do("QDEF|Q", "Привязка QDEF"),
                    Do("BDEF|B", "Привязка BDEF"),
                ],
            ),
            Line,
            Do("Отразить модель|M", "Отразить модель"),
            Line,
            Do("Создать примитив…|P", "Создать фигуру…"),
        ],
    ),
    (
        "Вид|V",
        &[
            Do("Параметры отображения…|S", "Параметры отображения…"),
            Line,
            Sub(
                "Центр вращения камеры|C",
                &[
                    Do("Сброс|I", "Вращать вокруг модели"),
                    Line,
                    Do("Вершина|V", "Вращать вокруг вершин"),
                    Do("Кость|B", "Вращать вокруг кости"),
                    Do("Полигон|F", "Вращать вокруг граней"),
                ],
            ),
            Line,
            Do("4-х оконный режим|M", "Четыре вида"),
            Sub(
                "Вид|P",
                &[
                    Do("Сброс|I", "Границы видов на место"),
                    Line,
                    Entry::Habit("Фиксировать границы|F", |h| &mut h.fixed_split),
                    Line,
                    Entry::Habit("Синхронизировать|C", |h| &mut h.linked_sides),
                ],
            ),
            Line,
            Do("Параметры выделения…|O", "Параметры выбора…"),
            Line,
            Do("Маскировка…|M", "Маскировка…"),
            Do("Параметры объекта…|E", "Параметры объекта…"),
            Do("Расширенное редактирование…|X", "Построение щелчками…"),
            Line,
            Do("Рисование веса... (W)", "Кисть весов"),
            Line,
            Do("Помощник выделения|G", "Наборы выбора…"),
            Do("Дополнительное окно|V", "Дополнительное окно"),
            Line,
            Do("Рисование эффекта|D", "Рисовать эффекты"),
            Do("Параметры эффекта…|F", "Эффекты (.fx)…"),
            Line,
            Sub(
                "Управление дочерним окном|U",
                &[
                    Entry::Habit("Следовать|S", |h| &mut h.view_follow),
                    Entry::Habit("Ограничить|L", |h| &mut h.view_inside),
                    Line,
                    Entry::Habit("Следовать за курсором|U", |h| &mut h.view_cursor),
                ],
            ),
            Line,
            Do("Просмотр трансформаций...|T", "Трансформации"),
        ],
    ),
    (
        "Инфо|I",
        &[
            Do("Показывать панели|O", "Показывать панели"),
            Line,
            Do("Закрыть дополнительные окна|R", "Закрыть добавочные виды"),
            Line,
            Entry::Sub(
                "Проигрыватель движений|M",
                &[
                    Do("Подчинённый режим...|S", "Проигрыватель движений: подчинённый"),
                    Do("Независимый режим...|N", "Проигрыватель движений: независимый"),
                ],
            ),
        ],
    ),
];

/// Клавиши старого редактора там, где они отличаются от обычных.
pub(super) const KEYS: &[(&str, &str, Scope)] = &[
    ("Создать", "Ctrl+N", Scope::Lists),
    ("Показать в списке", "Ctrl+L", Scope::Lists),
    ("Выбрать всё", "Ctrl+A", Scope::Any),
    ("Вернуть прежний выбор", "Ctrl+Q", Scope::View),
    ("Обратить выбор вершин", "Ctrl+R", Scope::Window),
    ("Показать всё скрытое", "Ctrl+I", Scope::Window),
    ("Оставить ближние к камере", "Ctrl+N", Scope::View),
    ("Обновить списки", "Ctrl+U", Scope::Any),
    ("Вернуться после перехода", "Ctrl+Q", Scope::Lists),
    ("Эффекты (.fx)…", "F11", Scope::Window),
    ("Показать только выбранное", "Ctrl+K", Scope::Window),
    ("Скрыть выбранное", "Ctrl+H", Scope::Window),
    ("Работать с гранями", "F", Scope::Window),
    ("Выбрать грани вершин", "Ctrl+F", Scope::View),
    ("Рисовать эффекты", "E", Scope::View),
    ("Кость для вершин", "Ctrl+W", Scope::View),
    ("Собрать в одну вершину", "Ctrl+J", Scope::Window),
    ("Удалить выбранное", "Delete", Scope::Lists),
    ("Удалить объекты", "Delete", Scope::View),
    ("Удалить вершины", "Shift+Delete", Scope::Window),
    ("Повернуть диагональ", "Ctrl+L", Scope::View),
    ("Оторвать грани", "Ctrl+E", Scope::Window),
    ("Соседние грани", "Ctrl+X", Scope::Window),
    ("Общая нормаль", "Ctrl+B", Scope::Window),
    ("Привязать к ближайшей кости по оси", "Ctrl+M", Scope::Window),
    ("Создать фигуру…", "Ctrl+P", Scope::View),
    ("Найти команду…", "", Scope::Any),
    ("3D-окно", "Ctrl+W", Scope::Lists),
    ("Параметры отображения…", "F1", Scope::Window),
    ("Параметры выбора…", "F2", Scope::Window),
    ("Маскировка…", "F3", Scope::Window),
    ("Параметры объекта…", "F4", Scope::Window),
    ("Построение щелчками…", "F5", Scope::Window),
    ("Кисть весов", "F6", Scope::Window),
    ("Наборы выбора…", "F7", Scope::Window),
    ("Дополнительное окно", "F8", Scope::Window),
    ("История изменений…", "", Scope::Any),
    ("Трансформации", "F9", Scope::Window),
    ("Редактировать анкер…", "F10", Scope::Window),
    ("Четыре вида", "F12", Scope::Window),
    ("Вращать вокруг модели", "Ctrl+1", Scope::Window),
    ("Вращать вокруг вершин", "Ctrl+2", Scope::Window),
    ("Вращать вокруг кости", "Ctrl+3", Scope::Window),
    ("Вращать вокруг граней", "Ctrl+4", Scope::Window),
    ("Показывать манипулятор", "H", Scope::Window),
    ("Выбор щелчком", "1", Scope::Window),
    ("Выбор рамкой", "2", Scope::Window),
    ("Выбор обводкой", "3", Scope::Window),
    ("Выбор кистью", "4", Scope::Window),
    ("Выбор по граням", "5", Scope::Window),
    ("Выбор кругом", "6", Scope::Window),
    ("Мышь не выбирает", "0", Scope::Window),
    ("Работать с вершинами", "V", Scope::Window),
    ("Работать с костями", "B", Scope::Window),
    ("Работать с телами", "D", Scope::Window),
    ("Работать с соединениями", "J", Scope::Window),
    ("Показывать вершины", "X", Scope::Window),
    ("Показывать нормали", "N", Scope::Window),
    ("Только лицевая сторона", "Z", Scope::Window),
    ("Показывать рёбра", "W", Scope::Window),
    ("Без перспективы", "O", Scope::Window),
    // Этих клавиш в старом редакторе не было: нажатие не должно ничего менять.
    ("Манипулятор: двигать", "", Scope::Any),
    ("Манипулятор: вращать", "", Scope::Any),
    ("Манипулятор: растягивать", "", Scope::Any),
    ("Нож", "", Scope::Any),
    ("Развёртка UV…", "", Scope::Any),
    ("Связанный кусок", "", Scope::Any),
    ("Расширить выбор", "", Scope::Any),
    ("Спереди", "", Scope::Any),
    ("Сзади", "", Scope::Any),
    ("Справа", "", Scope::Any),
    ("Слева", "", Scope::Any),
    ("Сверху", "", Scope::Any),
    ("Показать модель целиком", "", Scope::Any),
    ("Показать выбранное", "", Scope::Any),
];

/// То же, но только для самого прежнего вида: новому с клавишами старого редактора они нужны.
/// Файлы открывали и сохраняли с клавиатуры в одном главном окне.
pub(super) const OWN_KEYS: &[(&str, &str, Scope)] = &[
    ("Открыть…", "Ctrl+O", Scope::Lists),
    ("Сохранить", "Ctrl+S", Scope::Lists),
    ("Сохранить как…", "", Scope::Any),
    ("Снять выбор", "", Scope::Any),
    ("Сузить выбор", "", Scope::Any),
    ("Только 3D-вид", "", Scope::Any),
    ("Настройки…", "", Scope::Any),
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
    ("Д", "D", "Дополнительное окно"),
    ("Т", "T", "Трансформации"),
];

pub(super) const TOOLS: &[&str] =
    &["Выбор щелчком", "Выбор рамкой", "Выбор обводкой", "Выбор кистью", "Выбор по граням", "Выбор кругом", "Мышь не выбирает"];

/// Переключатель нижней полосы 3D-окна.
enum Shown {
    Edge,
    /// Подпись, подсказка, значок (без него видна подпись) и сам переключатель.
    Flag(&'static str, &'static str, Option<usize>, fn(&mut App) -> &mut bool),
    Mode,
    Flat,
}

use Shown::{Edge, Flag};

const SHOWN: &[Shown] = &[
    Flag("Кости", "Кости", Some(0), |a| &mut a.show_bones),
    Flag("Вершины", "Вершины", Some(1), |a| &mut a.settings.show_mut().points),
    Flag("Выделенные вершины", "Выделенные вершины", Some(2), |a| &mut a.settings.show_mut().marks),
    Flag("Скрытые кости", "Скрытые кости", Some(3), |a| &mut a.settings.show_mut().hidden_bones),
    Flag("Выделенные полигоны", "Выделенные полигоны", Some(4), |a| {
        &mut a.settings.show_mut().old.faces
    }),
    Flag("Нормали", "Нормали", Some(5), |a| &mut a.settings.show_mut().normals),
    Flag("Выделенные нормали", "Выделенные нормали", Some(6), |a| {
        &mut a.settings.show_mut().old.chosen_normals
    }),
    Flag("Каркас (линии)", "Каркас (линии)", Some(7), |a| &mut a.show_bodies),
    Flag("Каркас (форма)", "Каркас (форма)", Some(8), |a| &mut a.settings.show_mut().old.solids),
    Flag("Привязки", "Привязки", Some(9), |a| &mut a.show_joints),
    Edge,
    Flag("Спереди", "Показывать только передние вершины", None, |a| &mut a.vertex_tools.facing_only),
    Flag("Цвет вершин зависит от веса", "Цвет вершин зависит от веса", Some(10), |a| {
        &mut a.settings.show_mut().old.weight_colors
    }),
    Flag("Вес", "Показывать вершины только с весом кости", None, |a| {
        &mut a.settings.show_mut().old.weighted_only
    }),
    Edge,
    Flag("Ось", "Оси и сетка", None, |a| &mut a.show_grid),
    Flag("Тун-шейдер", "Тун-шейдер", Some(11), |a| &mut a.settings.show_mut().old.shaded),
    Flag("Контур", "Показать контур", None, |a| &mut a.show_edges),
    Edge,
    Shown::Mode,
    Edge,
    Flag("Тень", "Падающая тень", None, |a| &mut a.settings.show_mut().ground_shadow),
    Flag("Своя тень", "Показать тень на самой модели", None, |a| &mut a.settings.show_mut().self_shadow),
    Edge,
    Shown::Flat,
    Edge,
];

/// Меню «Режим»: подпись, подсказка и режим; пустая подпись — черта.
const MODES: &[(&str, &str, OldMode)] = &[
    ("Обычный|N", "Обычная заливка", OldMode::Solid),
    ("Плоский|F", "Плоская заливка", OldMode::Flat),
    ("", "", OldMode::Solid),
    ("Сетка цветная|W", "Показать сетку", OldMode::Wire),
    ("Сетка с заливкой|P", "Сетка с заливкой", OldMode::SolidWire),
    ("Сетка|E", "Mesh", OldMode::EdgeWire),
    ("", "", OldMode::Solid),
    ("Вес|D", "Воздействие кости на вершины", OldMode::Weight),
    ("Тип веса|T", "Метод деформации вершин под влиянием кости", OldMode::WeightType),
    ("UV|U", "Показать UV", OldMode::Uv),
];

/// Подменю «Добавленные UV»: подпись и подсказка.
const MORE_UV: [(&str, &str); 4] = [
    ("UV1|1", "Показать добавленные UV1"),
    ("UV2|2", "Показать добавленные UV2"),
    ("UV3|3", "Показать добавленные UV3"),
    ("UV4|4", "Показать добавленные UV4"),
];

/// Подсказки верхней полосы — слово в слово как в PMX Editor.
const TIPS: &[(&str, &str)] = &[
    ("Работать с вершинами", "Вершины (V)"),
    ("Работать с гранями", "Полигоны (F)"),
    ("Работать с костями", "Кости (B)"),
    ("Работать с телами", "Каркас (D)"),
    ("Работать с соединениями", "Привязки (J)"),
    ("Выбор щелчком", "Точка (1)"),
    ("Выбор рамкой", "Квадрат (2)"),
    ("Выбор обводкой", "Свободное выделение (3)"),
    ("Выбор кистью", "Круг (4)"),
    ("Выбор по граням", "Полигон (5)"),
    ("Выбор кругом", "Выделение в центре круга и перетаскивание (6)"),
    ("Мышь не выбирает", "Отключить выделение (0)"),
    ("Параметры отображения…", "Параметры отображения (F1)"),
    ("Параметры выбора…", "Параметры выделения (F2)"),
    ("Маскировка…", "Маскировка (F3)"),
    ("Параметры объекта…", "Параметры объекта (F4)"),
    ("Построение щелчками…", "Расширенное редактирование (F5)"),
    ("Кисть весов", "Рисование веса (F6)"),
    ("Наборы выбора…", "Помощник выделения (F7)"),
    ("Дополнительное окно", "Дополнительное окно (F8)"),
    ("Трансформации", "Просмотр трансформации (F9)"),
    ("Показывать манипулятор", "Манипулятор (H)"),
    ("Четыре вида", "4-х оконный режим (F12)"),
    ("Рисовать эффекты", "Рисование эффектов (E)"),
];

pub(super) const TABS: &[(Tab, &str)] = &[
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
];

/// Обойти все пункты меню, вызывающие команды.
pub(super) fn for_each_command(visit: &mut dyn FnMut(&'static str, &'static str)) {
    fn walk(entries: &'static [Entry], visit: &mut dyn FnMut(&'static str, &'static str)) {
        for entry in entries {
            match entry {
                Do(label, title) => visit(label.split('|').next().unwrap_or(label), title),
                Sub(_, inner) => walk(inner, visit),
                _ => {}
            }
        }
    }
    FORM.iter().chain(VIEW).for_each(|(_, entries)| walk(entries, visit));
    OPERATIONS.iter().for_each(|(.., title)| visit(title, title));
    TOOLS.iter().for_each(|title| visit(title, title));
}

/// Какие строки меню бывают серыми.
#[derive(Clone, Copy)]
enum Gray {
    /// Все, чья команда сейчас недоступна: главное окно.
    Unready,
    /// Только отмена и возврат: 3D-окно.
    Undo,
}

impl Entry {
    /// Клавиша доступа к пункту.
    fn letter(&self) -> Option<egui::Key> {
        match self {
            Line => None,
            Do(label, _)
            | Entry::Ask(label, _)
            | Sub(label, _)
            | Entry::Off(label)
            | Entry::Habit(label, _)
            | Entry::Slow(label, _)
            | Entry::Names(label, _)
            | Entry::Plugins(label) => split(label).1,
        }
    }
}

impl App {
    /// Меню главного окна старого редактора.
    pub(super) fn legacy_menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            for (title, entries) in FORM {
                self.top_menu(ui, title, entries, Gray::Unready, None);
            }
        });
    }

    /// Меню полосы: открывается щелчком или Alt с клавишей доступа. `told` — имя для средств чтения с экрана.
    fn top_menu(&mut self, ui: &mut egui::Ui, title: &'static str, entries: &'static [Entry], gray: Gray, told: Option<String>) {
        let (name, key) = split(title);
        let told = told.unwrap_or_else(|| name.to_owned());
        if entries.is_empty() {
            let text = titled(name, key, egui::Color32::BLACK);
            let shown = ui.add_enabled_ui(false, |ui| ui.menu_button(text, |_| {})).inner;
            shown.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, false, told.as_str()));
            return;
        }
        let shown = ui.menu_button(titled(name, key, egui::Color32::BLACK), |ui| self.entries(ui, entries, gray));
        shown.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, told.as_str()));
        if key.is_some_and(|k| ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, k))) {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&shown.response));
        }
    }

    /// Нажата буква, общая у нескольких пунктов: Windows её не исполняет, а отмечает их по очереди.
    /// Возвращает пункт, до которого дошла очередь.
    fn shared_letter(&self, ui: &egui::Ui, entries: &'static [Entry], gray: Gray) -> Option<usize> {
        if !egui::containers::menu::MenuState::from_ui(ui, |state, _| state.open_item.is_none()) {
            return None;
        }
        let ready = |entry: &Entry| match entry {
            Do(_, title) => COMMANDS.iter().any(|c| c.title == *title && self.is_lit(c, gray)),
            _ => true,
        };
        let same = |key| (0..entries.len()).filter(|n| entries[*n].letter() == Some(key) && ready(&entries[*n])).collect::<Vec<_>>();
        let mut keys = entries.iter().filter_map(Entry::letter);
        let key = keys.find(|k| same(*k).len() > 1 && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, *k)))?;
        let id = ui.scope_id().with("общая буква");
        let last = ui.data(|d| d.get_temp::<usize>(id)).filter(|_| ui.memory(|m| m.focused().is_some()));
        let same = same(key);
        let next = same.iter().copied().find(|n| last.is_some_and(|last| *n > last)).unwrap_or(same[0]);
        ui.data_mut(|d| d.insert_temp(id, next));
        Some(next)
    }

    /// Чёрная ли строка меню. В 3D-окне серыми бывают лишь отмена, возврат и то, чему мешает занятая мышь.
    fn is_lit(&self, command: &Command, gray: Gray) -> bool {
        match gray {
            Gray::Undo if !matches!(command.title, "Отменить" | "Повторить") => !self.is_busy_for(command),
            _ => self.can_run(command),
        }
    }

    fn entries(&mut self, ui: &mut egui::Ui, entries: &'static [Entry], gray: Gray) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let ctx = ui.ctx().clone();
        let ready = self.model.is_some();
        let marked = self.shared_letter(ui, entries, gray);
        for (at, entry) in entries.iter().enumerate() {
            let menu_row = |ui: &mut egui::Ui, label, keys: &str, on, enabled| {
                let response = menu_row(ui, label, keys, on, enabled);
                if marked == Some(at) {
                    response.request_focus();
                }
                response
            };
            match entry {
                Line => drop(ui.separator()),
                Do(label, title) => {
                    let Some(command) = COMMANDS.iter().find(|c| c.title == *title) else { continue };
                    let on = command.on.map(|on| on(self));
                    if menu_row(ui, label, self.keys.of(title), on, self.is_lit(command, gray)).clicked() {
                        ui.close();
                        // Без подходящего выбора чёрная строка просто ничего не делает.
                        if self.can_run(command) {
                            (command.run)(self, &ctx);
                        }
                    }
                }
                Entry::Ask(label, what) => {
                    if menu_row(ui, label, "", None, ready).clicked() {
                        ui.close();
                        self.ask_edit(*what, &ctx);
                    }
                }
                Entry::Off(label) => drop(menu_row(ui, label, SUBMENU, None, false)),
                Sub(label, inner) => {
                    let response = menu_row(ui, label, SUBMENU, None, true);
                    egui::containers::menu::SubMenu::new().show(ui, &response, |ui| self.entries(ui, inner, gray));
                }
                Entry::Habit(label, of) | Entry::Slow(label, of) => {
                    let on = *of(&mut self.settings.habits);
                    let row = told(menu_row(ui, label, "", Some(on), true), label);
                    if row.clicked() {
                        ui.close();
                        let of = *of;
                        if matches!(entry, Entry::Slow(..)) && !on && !self.slow_agreed {
                            let question = t!("Включение этой возможности может замедлить работу. Продолжить?");
                            self.confirm(question, &ctx, move |a, _| {
                                a.slow_agreed = true;
                                a.habit(of);
                            });
                        } else {
                            self.habit(of);
                        }
                    }
                }
                Entry::Names(label, english) => {
                    if menu_row(ui, label, "", None, true).clicked() {
                        ui.close();
                        self.form.name_all(*english);
                    }
                }
                Entry::Plugins(label) => {
                    let any = self.has_plugins();
                    let response = menu_row(ui, label, SUBMENU, None, any);
                    if any {
                        egui::containers::menu::SubMenu::new().show(ui, &response, |ui| self.plugin_menu(ui));
                    }
                }
            }
        }
    }

    /// Меню и кнопки над 3D-видом, как в отдельном 3D-окне старого редактора.
    pub(super) fn legacy_view_top(&mut self, ui: &mut egui::Ui) {
        // Строки этого меню относятся к 3D-окну, где бы ни щёлкали до того.
        let focus = std::mem::replace(&mut self.view_focus, true);
        egui::MenuBar::new().ui(ui, |ui| {
            for (title, entries) in VIEW {
                // Меню главного окна называются так же: в дереве доступности их различает приписка.
                self.top_menu(ui, title, entries, Gray::Undo, Some(t!("3D: {}", split(title).0)));
            }
        });
        self.view_focus &= focus;
        if !self.settings.show_view_tools {
            return;
        }
        strip(ui, |ui| {
            let free = !self.vertex_tools.brush;
            ui.add_enabled_ui(free, |ui| word(ui, t!("Выделение:")));
            for (kind, letter, title) in [
                (KINDS[0], t!("В"), "Работать с вершинами"),
                (KINDS[1], t!("П"), "Работать с гранями"),
                (KINDS[2], t!("К"), "Работать с костями"),
                (KINDS[3], t!("С"), "Работать с телами"),
                (KINDS[4], t!("З"), "Работать с соединениями"),
            ] {
                let on = self.kind_on(kind);
                self.strip_button(ui, Face::Text(letter), title, on, Told::Button);
            }
            edge(ui);
            ui.add_enabled_ui(free, |ui| word(ui, t!("Инструмент:")));
            for (sign, title) in ["・", "□", "δ", "○", "△", "Φ", "×"].into_iter().zip(TOOLS) {
                self.strip_switch(ui, Face::Text(sign), title, Told::Button);
            }
            edge(ui);
            word(ui, t!("Операция:"));
            for (letter, latin, title) in OPERATIONS {
                self.strip_switch(ui, Face::Text(if crate::i18n::is_russian() { letter } else { latin }), title, Told::Button);
            }
            edge(ui);
            self.strip_switch(ui, Face::Sign(12), "Показывать манипулятор", Told::Button);
            self.strip_switch(ui, Face::Sign(13), "Четыре вида", Told::Button);
            self.strip_switch(ui, Face::Text("Fx"), "Рисовать эффекты", Told::Button);
        });
    }

    pub(super) fn legacy_view_bottom(&mut self, ui: &mut egui::Ui) {
        if !self.settings.show_view_tools {
            return;
        }
        strip(ui, |ui| {
            for shown in SHOWN {
                match shown {
                    Edge => edge(ui),
                    Flag(label, tip, sign, of) => {
                        let (on, label, tip) = (*of(self), crate::i18n::tr(label), crate::i18n::tr(tip));
                        let face = sign.map_or(Face::Text(label), Face::Sign);
                        if flat_button(ui, face, &t!("3D: {}", label), tip, on, true).clicked() {
                            *of(self) ^= true;
                            self.store_settings();
                        }
                    }
                    Shown::Flat => {
                        let (label, flat) = (t!("Перспектива"), self.camera.is_flat());
                        if flat_button(ui, Face::Text(label), &t!("3D: {}", label), label, flat, true).clicked() {
                            self.toggle_flat();
                        }
                    }
                    Shown::Mode => {
                        let button = flat_button(ui, Face::Drop(t!("Режим")), t!("Режим"), t!("Режим отображения"), false, true);
                        egui::Popup::menu(&button).show(|ui| self.mode_menu(ui));
                    }
                }
            }
        });
    }

    fn mode_menu(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let now = self.settings.show().old;
        let mut next = now;
        for (label, tip, mode) in MODES {
            if label.is_empty() {
                ui.separator();
                continue;
            }
            let row = menu_row(ui, label, "", Some(now.mode == *mode), true);
            if row.on_hover_text(crate::i18n::tr(tip)).clicked() {
                ui.close();
                next.mode = *mode;
            }
        }
        let row = menu_row(ui, "Добавленные UV|A", SUBMENU, Some(now.mode == OldMode::Uva), true);
        hint_beside_submenu(&row, t!("Показать добавленные UV"));
        egui::containers::menu::SubMenu::new().show(ui, &row, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (n, (label, tip)) in MORE_UV.into_iter().enumerate() {
                let row = menu_row(ui, label, "", Some(now.mode == OldMode::Uva && now.uva == n), true);
                if row.on_hover_text(crate::i18n::tr(tip)).clicked() {
                    ui.close();
                    (next.mode, next.uva) = (OldMode::Uva, n);
                }
            }
            ui.separator();
            let row = menu_row(ui, "W=1.0 фикс|F", "", Some(now.fixed_w), true);
            if row.on_hover_text(t!("Считать W добавленных UV равным 1.0")).clicked() {
                ui.close();
                next.fixed_w ^= true;
            }
        });
        if next != now {
            self.settings.show_mut().old = next;
            self.store_settings();
        }
    }

    /// Кнопка полосы, нажатая, пока действует её команда.
    fn strip_switch(&mut self, ui: &mut egui::Ui, face: Face, title: &'static str, told: Told) {
        let on = COMMANDS.iter().find(|c| c.title == title).and_then(|c| c.on).is_some_and(|on| on(self));
        self.strip_button(ui, face, title, on, told);
    }

    /// Доступна ли команда.
    pub(super) fn can_run(&self, command: &Command) -> bool {
        !self.is_busy_for(command) && (command.ready)(self)
    }

    /// Пока в прежнем виде красят веса, режут или строят, выбирать нечем.
    fn is_busy_for(&self, command: &Command) -> bool {
        let title = command.title;
        let painting = self.vertex_tools.brush;
        self.legacy()
            && (painting || self.knife.on || self.builder.on)
            && (TOOLS.contains(&title)
                || title == "Показывать манипулятор"
                || (painting && (title.starts_with("Работать с") || title == "Удерживать выбор костей")))
    }

    fn strip_button(&mut self, ui: &mut egui::Ui, face: Face, title: &'static str, on: bool, told: Told) {
        let Some(command) = COMMANDS.iter().find(|c| c.title == title && self.offers(c)) else { return };
        let name = crate::i18n::tr(title);
        let tip = TIPS.iter().find(|(own, _)| *own == title).map_or(name, |(_, tip)| crate::i18n::tr(tip));
        let Told::Button = told;
        if flat_button(ui, face, &t!("Кнопка: {}", name), tip, on, self.can_run(command)).clicked() {
            (command.run)(self, &ui.ctx().clone());
        }
    }
}

/// Подсказка есть только у той строки, что выводит вперёд окно под курсором.
pub(super) fn told(row: egui::Response, label: &str) -> egui::Response {
    match label {
        "Перемещение мыши|U" => row.on_hover_text(t!("Дочернее окно отображается при перемещении мыши")),
        "Следовать за курсором|U" | "Активировать движением курсора|U" => {
            row.on_hover_text(t!("Окно под курсором выходит вперёд, пока нажата правая кнопка"))
        }
        _ => row,
    }
}

/// Подсказка строки, открывшей подменю: обычную egui при нём прячет.
fn hint_beside_submenu(row: &egui::Response, tip: &str) {
    let delay = row.ctx.global_style().interaction.tooltip_delay;
    let still = row.ctx.input(|i| i.pointer.time_since_last_movement());
    if !row.hovered() {
        return;
    }
    if still < delay {
        row.ctx.request_repaint_after(std::time::Duration::from_secs_f32(delay - still));
        return;
    }
    egui::Tooltip::always_open(row.ctx.clone(), row.layer_id, row.id.with("подсказка"), egui::PopupAnchor::Pointer)
        .gap(12.0)
        .show(|ui| ui.label(tip));
}

/// Плоская кнопка полосы Windows: рамка видна только у нажатой и под указателем.
pub(super) fn flat_button(ui: &mut egui::Ui, face: Face, told: &str, tip: &str, on: bool, enabled: bool) -> egui::Response {
    let ink = if enabled { egui::Color32::BLACK } else { egui::Color32::from_gray(150) };
    let font = egui::FontId::new(12.0, egui::FontFamily::Name("classic".into()));
    let arrow = if matches!(face, Face::Drop(_)) { 10.0 } else { 0.0 };
    let text = match face {
        Face::Text(text) | Face::Drop(text) => Some(ui.painter().layout_no_wrap(text.to_owned(), font, ink)),
        _ => None,
    };
    let width = text.as_ref().map_or(23.0, |g| (g.size().x + 8.0 + arrow).max(23.0));
    let sense = if enabled { egui::Sense::CLICK } else { egui::Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 22.0), sense);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, on, told));
    if let Some((fill, line)) = match (on, response.hovered() && enabled) {
        (true, _) => Some(([204, 232, 255], [153, 209, 255])),
        (_, true) => Some(([229, 243, 255], [204, 232, 255])),
        _ => None,
    } {
        let color = |[r, g, b]: [u8; 3]| egui::Color32::from_rgb(r, g, b);
        ui.painter().rect(rect, 0.0, color(fill), egui::Stroke::new(1.0, color(line)), egui::StrokeKind::Inside);
    }
    match face {
        Face::Icon(icon) => crate::icons::paint(ui.painter(), rect.shrink2(egui::vec2(3.5, 3.0)), icon, ink),
        Face::Sign(at) => sign(ui.painter(), rect.center(), at, if enabled { 1.0 } else { 0.4 }),
        Face::Drop(_) => {
            let at = egui::pos2(rect.right() - 8.0, rect.center().y + 0.5);
            let corners = [(-3.0, -1.5), (3.0, -1.5), (0.0, 1.5)].map(|(x, y)| at + egui::vec2(x, y));
            ui.painter().add(egui::Shape::convex_polygon(corners.to_vec(), ink, egui::Stroke::NONE));
        }
        Face::Text("○") => drop(ui.painter().circle_stroke(rect.center(), 4.2, egui::Stroke::new(1.0, ink))),
        Face::Text(_) => {}
    }
    // Кружок в шрифте мельче остальных знаков, поэтому он нарисован.
    if let Some(text) = text.filter(|_| face != Face::Text("○")) {
        ui.painter().galley(rect.center() - (text.size() + egui::vec2(arrow, 0.0)) * 0.5, text, ink);
    }
    response.on_hover_text(tip).on_disabled_hover_text(tip)
}

/// Что нарисовано на кнопке полосы.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Face {
    Text(&'static str),
    /// Подпись со стрелкой: под кнопкой открывается меню.
    Drop(&'static str),
    Icon(Icon),
    /// Цветной значок нижней полосы.
    Sign(usize),
}

/// Как кнопка называется для программ чтения с экрана.
#[derive(Clone, Copy)]
enum Told {
    Button,
}

/// Полоса кнопок Windows: в одну строку, а если тесно — в несколько.
pub(super) fn strip(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(1.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 1.0);
        ui.spacing_mut().interact_size.y = 22.0;
        // Ряд точек слева, как у полос старого редактора.
        let (grip, _) = ui.allocate_exact_size(egui::vec2(9.0, 22.0), egui::Sense::hover());
        for y in 0..5 {
            let at = egui::pos2(grip.left() + 4.0, grip.top() + 3.0 + 4.0 * y as f32);
            ui.painter().rect_filled(egui::Rect::from_min_size(at, egui::vec2(2.0, 2.0)), 0.0, egui::Color32::from_gray(190));
        }
        add(ui);
    });
    ui.add_space(1.0);
}

pub(super) fn word(ui: &mut egui::Ui, text: &str) {
    ui.label(text);
    ui.add_space(3.0);
}

pub(super) fn edge(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(7.0, 22.0), egui::Sense::hover());
    ui.painter().vline(rect.center().x, rect.y_range(), egui::Stroke::new(1.0, egui::Color32::from_gray(160)));
}

/// Цветные значки нижней полосы: по ним узнают, что показано в 3D-виде.
fn sign(painter: &egui::Painter, at: egui::Pos2, which: usize, strength: f32) {
    use egui::{Color32, Stroke, vec2};
    let color = |r, g, b| Color32::from_rgb(r, g, b).gamma_multiply(strength);
    let ring = |color| {
        painter.circle(at, 4.2, Color32::TRANSPARENT, Stroke::new(1.0, color));
        painter.circle_filled(at, 2.0, color);
    };
    // Мелкая сетка точек: ромбом у всех вершин, квадратом у выбранных.
    let dots = |color, round: bool| {
        // Отдельные точки egui размывает до невидимости, а сетку треугольников — нет.
        let mut mesh = egui::Mesh::default();
        for (x, y) in (-6..6i32).flat_map(|y| (-6..6i32).map(move |x| (x, y))) {
            let inside = !round || (x as f32 + 0.5).abs() + (y as f32 + 0.5).abs() < 7.5;
            if inside && (x + 2 * y).rem_euclid(3) != 0 {
                mesh.add_colored_rect(egui::Rect::from_min_size(at.round() + vec2(x as f32, y as f32), vec2(1.0, 1.0)), color);
            }
        }
        painter.add(mesh);
    };
    let hatch = |color, tall: f32| {
        (0..4).for_each(|i| {
            let from = at + vec2(-6.0 + 3.0 * i as f32, tall);
            painter.line_segment([from, from + vec2(3.0, -2.0 * tall)], Stroke::new(1.0, color));
        })
    };
    let capsule = |fill: Color32, shine: Color32| {
        painter.rect_filled(egui::Rect::from_center_size(at, vec2(7.0, 13.0)), 3.5, fill);
        painter.rect_filled(egui::Rect::from_center_size(at + vec2(0.0, 1.5), vec2(2.0, 6.0)), 1.0, shine);
    };
    match which {
        0 => ring(color(64, 72, 204)),
        1 => dots(color(130, 230, 50), true),
        2 => dots(color(255, 160, 70), false),
        3 => ring(color(140, 140, 140)),
        4 => {
            let points = [vec2(-5.5, 4.0), vec2(0.0, -4.5), vec2(5.5, 4.0)].map(|v| at + v);
            painter.add(egui::Shape::convex_polygon(points.to_vec(), color(255, 0, 0), Stroke::NONE));
        }
        5 => hatch(color(130, 130, 130), 2.0),
        6 => hatch(color(255, 205, 110), 4.0),
        7 => capsule(color(120, 235, 20), color(225, 255, 170)),
        8 => capsule(color(150, 245, 225), color(190, 255, 240)),
        9 => {
            // Жёлтый кубик.
            let line = Stroke::new(1.0, color(120, 100, 0));
            let lid = [vec2(-4.0, -2.5), vec2(-1.0, -5.0), vec2(5.0, -4.0), vec2(2.5, -1.5)].map(|v| at + v);
            painter.add(egui::Shape::convex_polygon(lid.to_vec(), color(255, 240, 90), line));
            let face = [vec2(-4.0, -2.5), vec2(2.5, -1.5), vec2(2.0, 5.0), vec2(-4.0, 4.0)].map(|v| at + v);
            painter.add(egui::Shape::convex_polygon(face.to_vec(), color(235, 205, 0), line));
            let side = [vec2(2.5, -1.5), vec2(5.0, -4.0), vec2(4.5, 2.0), vec2(2.0, 5.0)].map(|v| at + v);
            painter.add(egui::Shape::convex_polygon(side.to_vec(), color(190, 160, 0), line));
        }
        11 => {
            // «MMD» лесенкой.
            let font = egui::FontId::new(8.0, egui::FontFamily::Name("classic".into()));
            for (letter, x, y) in [("M", -5.0, -2.5), ("M", 0.0, 0.0), ("D", 5.0, 2.5)] {
                painter.text(at + vec2(x, y), egui::Align2::CENTER_CENTER, letter, font.clone(), color(40, 40, 40));
            }
        }
        12 => {
            // Ручка: синий круг с крестом.
            painter.line_segment([at - vec2(6.5, 0.0), at + vec2(6.5, 0.0)], Stroke::new(2.0, color(0, 220, 0)));
            painter.line_segment([at - vec2(0.0, 6.5), at + vec2(0.0, 6.5)], Stroke::new(2.0, color(230, 0, 0)));
            painter.circle_stroke(at, 7.0, Stroke::new(1.8, color(0, 0, 230)));
        }
        13 => {
            // Четыре вида: голубой — главный, жёлтые — боковые.
            let corner = at.round() - vec2(8.0, 8.0);
            let cell = |x: f32, y: f32, w: f32, h: f32, color| {
                painter.rect_filled(egui::Rect::from_min_size(corner + vec2(x, y), vec2(w, h)), 0.0, color);
            };
            cell(0.0, 0.0, 16.0, 16.0, color(64, 64, 64));
            for (x, y, w, h) in [(9.0, 1.0, 6.0, 7.0), (1.0, 9.0, 7.0, 6.0), (9.0, 9.0, 6.0, 6.0)] {
                cell(x, y, w, h, color(255, 252, 107));
            }
            cell(1.0, 1.0, 7.0, 7.0, color(117, 255, 250));
        }
        _ => {
            // Вес цветом: от синего к красному.
            let rect = egui::Rect::from_center_size(at, vec2(12.0, 12.0));
            sabi_ui::classic::shade_on(painter, rect, (color(230, 30, 30), color(40, 40, 220)));
        }
    }
}

pub(super) use sabi_ui::menu::{SUBMENU, titled};

/// Название пункта и клавиша доступа к нему.
pub(super) fn split(label: &'static str) -> (&'static str, Option<egui::Key>) {
    let (name, key) = label.split_once('|').unwrap_or((label, ""));
    (crate::i18n::tr(name), egui::Key::from_name(key))
}

/// Строка меню Windows: место для галочки, название и клавиши у правого края.
pub(super) fn menu_row(ui: &mut egui::Ui, label: &'static str, keys: &str, on: Option<bool>, enabled: bool) -> egui::Response {
    let (name, key) = split(label);
    sabi_ui::menu::row(ui, sabi_ui::menu::Row { name, key, keys, on, enabled, gap: " " })
}
