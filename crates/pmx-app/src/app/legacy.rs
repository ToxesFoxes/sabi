//! Вид «как в старом PMX Editor»: те же меню с теми же названиями, вкладки
//! сверху, кнопки 3D-окна и прежние клавиши. Действия — общие с новым видом.

use super::commands::{COMMANDS, Menu};
use super::customize::Scope;
use super::select::KINDS;
use super::*;
use crate::icons::Icon;
use crate::settings::Habits;

pub(super) enum Entry {
    Line,
    /// Название из старого редактора и команда, которую оно вызывает.
    Do(&'static str, &'static str),
    Sub(&'static str, &'static [Entry]),
    Batch(&'static str, Batch),
    /// Переключатель привычки старого редактора.
    Habit(&'static str, fn(&mut Habits) -> &mut bool),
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
            Line,
            Do("Сохранить как…", "Сохранить как…"),
            Do("Сохранить", "Сохранить"),
            Line,
            Sub(
                "Формат сохранения",
                &[
                    Sub(
                        "Версия PMX",
                        &[
                            Entry::Habit("Автовыбор", |h| &mut h.auto_version),
                            Line,
                            Do("2.0", "Версия файла 2.0"),
                            Do("2.1", "Версия файла 2.1"),
                        ],
                    ),
                    Entry::Habit("Автовыбор доп. UV", |h| &mut h.auto_uv),
                ],
            ),
            Line,
            Do("Импорт…", "Добавить модель…"),
            Sub("Экспорт", &[Do("OBJ…", "Экспорт в OBJ…"), Do("X…", "Экспорт в X…"), Do("PMD…", "Экспорт в PMD…")]),
            Line,
            Do("Открыть копию программы…", "Ещё одно окно программы"),
            Line,
            Sub(
                "Формат CSV",
                &[
                    Do("Сохранить…", "Экспорт в CSV…"),
                    Do("Открыть…", "Импорт из CSV…"),
                    Line,
                    Do("Копировать", "Копировать строки"),
                    Do("Вставить", "Вставить строки"),
                ],
            ),
            Line,
            Do("Проверка PMX…", "Проверка модели"),
            Line,
            Do("Выход", "Выход"),
        ],
    ),
    (
        "Правка",
        &[
            Sub(
                "Списки",
                &[
                    Do("Обновить", "Обновить списки"),
                    Line,
                    Do("Отобразить выделение", "Показать в списке"),
                    Do("Выбрать всё", "Выбрать всё"),
                    Line,
                    Entry::Habit("Подавлять переход по именам", |h| &mut h.no_jumps),
                    Do("Отмена перехода", "Вернуться после перехода"),
                ],
            ),
            Line,
            Do("Отменить", "Отменить"),
            Do("Вернуть", "Повторить"),
            Do("История изменений…", "История изменений…"),
            Line,
            Do("Очистить буфер действий…", "Стереть историю изменений…"),
            Line,
            Sub(
                "Архив",
                &[
                    Do("Открыть…", "Архив…"),
                    Do("Добавить", "Отложить в архив"),
                    Line,
                    Entry::Habit("Очищать при открытии", |h| &mut h.archive_fresh),
                    Entry::Habit("Автодобавление", |h| &mut h.archive_auto),
                    Line,
                    Entry::Habit("Восстанавливать путь к файлу", |h| &mut h.archive_path),
                ],
            ),
            Line,
            Do("Редактор тегов…", "Теги модели…"),
            Do("Коррекция имён…", "Имена…"),
            Line,
            Sub(
                "Вершины",
                &[
                    Entry::Batch("Исправить кости", Batch::FixVertexBones),
                    Entry::Batch("Исправить нормали", Batch::FixNormals),
                    Do("Выбрать одиночные вершины", "Вершины без граней"),
                    Line,
                    Entry::Batch("Нормализовать вес", Batch::NormalizeWeights),
                    Line,
                    Do("Нормализовать значения SDEF-C", "Исправить точки SDEF"),
                    Do("Неверные значения SDEF в BDEF2", "Неверные SDEF в BDEF2"),
                ],
            ),
            Sub("Полигоны", &[Do("Удалить дефектные", "Удалить вырожденные грани"), Do("Удалить похожие", "Удалить повторные грани")]),
            Sub(
                "Материалы",
                &[
                    Do("Объединить", "Объединить все материалы"),
                    Line,
                    Entry::Batch("Объединить схожие", Batch::MergeMaterials),
                    Line,
                    Do("Значения цвета от 0 до 1", "Ограничить цвета материалов"),
                    Line,
                    Do("Выбрать по маске", "Выбрать видимые материалы"),
                    Line,
                    Do("Просмотр текстуры…", "Просмотр текстуры…"),
                    Do("Просмотр сферы…", "Просмотр сферы…"),
                    Do("Просмотр тун-шейдера…", "Просмотр toon…"),
                    Line,
                    Do("Следить за файлом текстуры", "Следить за текстурами"),
                ],
            ),
            Sub(
                "Кости",
                &[
                    Entry::Batch("Объединить с похожим именем", Batch::MergeBones),
                    Do("Скрыть концевые", "Скрыть концевые кости"),
                    Line,
                    Entry::Batch("Концевые кости в смещения", Batch::TipsToOffsets),
                    Do("Смещения в концевые кости", "Смещения в концевые кости"),
                    Line,
                    Entry::Habit("Проверять последовательность (красный)", |h| &mut h.mark_order),
                    Line,
                    Entry::Batch("Сортировать", Batch::SortBones),
                    Line,
                    Entry::Batch("Добавить главную", Batch::MasterBone),
                ],
            ),
            Sub("Морфы", &[Entry::Batch("Объединить со схожим именем", Batch::MergeMorphs)]),
            Line,
            Entry::Plugins,
        ],
    ),
    (
        "Вид",
        &[
            Do("3D-вид отдельным окном", "3D-вид отдельным окном"),
            Line,
            Do("Новый вид программы", "Вид как в PMX Editor"),
            Do("Настройка интерфейса…", "Настройка интерфейса…"),
            Do("Настройки…", "Настройки…"),
            Line,
            Entry::Languages,
            Line,
            Do("Поверх окон", "Поверх всех окон"),
            Line,
            Do("Подробные свойства", "Подробные свойства"),
        ],
    ),
    (
        "Справка",
        &[
            Do("Найти команду…", "Найти команду…"),
            Do("Сочетания клавиш", "Сочетания клавиш"),
            Do("Проверить обновления…", "Проверить обновления…"),
            Do("Собрать архив для отладки…", "Собрать архив для отладки…"),
            Do("О программе", "О программе"),
        ],
    ),
];

const VIEW: &[(&str, &[Entry])] = &[
    (
        "Правка",
        &[
            Do("Обновить", "Обновить списки"),
            Line,
            Do("Отменить", "Отменить"),
            Do("Вернуть", "Повторить"),
            Do("История изменений…", "История изменений…"),
            Line,
            Do("Выбрать всё", "Выбрать всё"),
            Do("Вернуть выбор", "Вернуть прежний выбор"),
            Line,
            Do("Инвертировать выделение", "Обратить выбор вершин"),
            Line,
            Do("Показать все вершины", "Показать всё скрытое"),
            Line,
            Sub(
                "Объект",
                &[
                    Do("Удалить", "Удалить выбранное"),
                    Line,
                    Do("Создать зеркальный", "Зеркальная пара"),
                    Line,
                    Sub(
                        "Выровнять по первому элементу",
                        &[
                            Do("XYZ", "Поставить как главный"),
                            Line,
                            Do("X", "Поставить как главный: X"),
                            Do("Y", "Поставить как главный: Y"),
                            Do("Z", "Поставить как главный: Z"),
                        ],
                    ),
                    Sub(
                        "Выровнять по скопированной позиции",
                        &[
                            Do("XYZ", "Поставить в скопированное место"),
                            Line,
                            Do("X", "Поставить в скопированное место: X"),
                            Do("Y", "Поставить в скопированное место: Y"),
                            Do("Z", "Поставить в скопированное место: Z"),
                        ],
                    ),
                    Line,
                    Do("Копировать позицию", "Скопировать место"),
                    Do("Применить позицию", "Поставить в скопированное место"),
                    Do("Позиция из буфера", "Поставить в место из буфера"),
                    Line,
                    Do("Выбрать ближайший", "Оставить самое близкое"),
                    Do("Выбрать ближайшие", "Оставить ближние к камере"),
                ],
            ),
            Sub(
                "Вершина",
                &[
                    Do("Выбрать", "Показать только выбранное"),
                    Do("Скрыть", "Скрыть выбранное"),
                    Do("Показать полигон", "Работать с гранями"),
                    Line,
                    Sub(
                        "Добавить объект",
                        &[
                            Do("Кость", "Кость посередине вершин"),
                            Do("Кость с весом", "Кость для вершин"),
                            Line,
                            Do("Каркас — сфера", "Шар вокруг вершин"),
                            Do("Каркас — куб", "Коробка вокруг вершин"),
                            Do("Каркас — капсула", "Капсула вокруг вершин"),
                        ],
                    ),
                    Line,
                    Sub(
                        "Размер контура",
                        &[Do("0", "Вершины без контура"), Do("1", "Обычный контур вершин"), Line, Do("Другой…", "Толщина контура вершин…")],
                    ),
                    Line,
                    Do("Создать UV-декаль", "UV-декаль"),
                    Do("Диапазон декали…", "Область декали…"),
                    Do("Анимация кадрами…", "Морфы кадров…"),
                    Line,
                    Do("Объединить вершины", "Собрать в одну вершину"),
                    Do("Объединить ближние…", "Слить близкие вершины…"),
                    Entry::Habit("Усреднять нормали", |h| &mut h.average_normals),
                    Line,
                    Do("Копировать UV…", "Скопировать UV между наборами…"),
                    Do("Скопировать с другой модели…", "Взять из другой модели…"),
                    Line,
                    Do("Удалить", "Удалить вершины"),
                ],
            ),
            Sub(
                "Полигон",
                &[
                    Do("Обратить", "Вывернуть грани"),
                    Do("Обратить по диагонали", "Повернуть диагональ"),
                    Do("Удалить", "Удалить грани"),
                    Line,
                    Do("Удалить дефектные", "Удалить вырожденные грани"),
                    Do("Удалить похожие", "Удалить повторы среди выбранных"),
                    Do("Удалить похожие в одном материале", "Удалить повторы в одном материале"),
                    Line,
                    Do("Усечение", "Усечь в новый материал"),
                    Do("Раздельное усечение", "Усечь, оторвав вершины"),
                    Line,
                    Do("Исключить", "Оторвать грани"),
                    Line,
                    Do("Выбрать смежные вершины", "Связанный кусок"),
                    Line,
                    Do("Разделить на отдельные вершины", "Оторвать каждую грань"),
                    Do("Нормаль полигона из вершин", "Нормали по граням"),
                    Line,
                    Do("Выделить соседние полигоны", "Расширить выбор"),
                ],
            ),
            Sub(
                "Кость",
                &[
                    Do("Выбрать", "Кости выбранных вершин"),
                    Line,
                    Do("Выбрать дочерние", "Кости с потомками"),
                    Do("Отразить выделение", "Парные кости"),
                    Line,
                    Do("Создать ИК…", "IK к выбранной кости…"),
                    Line,
                    Do("Дублировать", "Дублировать над костью"),
                    Do("Дублировать дочерние", "Дублировать под костью"),
                    Do("Создать промежуточную", "Промежуточные кости"),
                    Line,
                    Do("Связать", "Соединить цепочкой"),
                    Line,
                    Entry::Habit("Создавать из видимых", |h| &mut h.shown_bones_only),
                    Do("Создать каркас", "Тела на костях"),
                    Do("Создать динамический каркас", "Динамические тела на костях"),
                    Do("Создать привязку", "Соединения на костях"),
                    Do("Создать каркас и привязку", "Тела и соединения на костях"),
                    Line,
                    Do("Корректировать ось", "Закрепить ось вращения"),
                    Do("Копировать вектор направления", "Скопировать направление кости"),
                    Line,
                    Do("Установить локальную ось", "Локальные оси по направлению"),
                    Do("Сбросить локальную ось", "Убрать локальные оси"),
                ],
            ),
            Line,
            Sub(
                "Нормаль",
                &[
                    Do("Усреднить", "Общая нормаль"),
                    Do("Усреднить ближние", "Сгладить нормали"),
                    Line,
                    Do("Усреднить нормали полигонов", "Пересчитать нормали"),
                    Line,
                    Do("Развернуть", "Развернуть нормали"),
                ],
            ),
            Do("Показать вершины без контура", "Показать необычный контур"),
            Line,
            Sub("Наложение UV", &[Do("Создать с вида", "Развёртка с вида"), Do("Редактор UV…", "Развёртка UV…")]),
            Line,
            Sub(
                "Вес",
                &[
                    Do("Сбросить всё", "Сбросить все веса"),
                    Do("Сбросить выделенное", "Сбросить веса выбранных"),
                    Line,
                    Do("Усреднить", "Выровнять вес кости"),
                    Do("Сгладить", "Приблизить вес кости к среднему"),
                    Do("Параметр сглаживания…", "Сила сглаживания веса…"),
                    Line,
                    Sub(
                        "Применить всё",
                        &[
                            Do("По позиции", "Привязать к ближайшей кости"),
                            Do("По оси", "Привязать к ближайшей кости по оси"),
                            Line,
                            Entry::Habit("Только выбранная кость", |h| &mut h.chosen_bones_only),
                            Entry::Habit("Положение полигона", |h| &mut h.weights_by_face),
                        ],
                    ),
                    Do("С плавными переходами…", "Веса по близости костей…"),
                    Line,
                    Sub("Выбрать половину модели", &[Do("Правую", "Правая половина"), Do("Левую", "Левая половина")]),
                    Do("Отразить вершину", "Отразить веса"),
                    Do("Перенести с модели…", "Перенести веса с модели…"),
                    Line,
                    Do("SDEF", "Привязка SDEF"),
                    Do("QDEF", "Привязка QDEF"),
                    Do("BDEF", "Привязка BDEF"),
                ],
            ),
            Line,
            Do("Отразить модель", "Отзеркалить сетку"),
            Line,
            Do("Создать примитив…", "Создать фигуру…"),
        ],
    ),
    (
        "Вид",
        &[
            Do("Параметры отображения…", "Параметры отображения…"),
            Line,
            Sub(
                "Центр вращения камеры",
                &[
                    Do("Сброс", "Вращать вокруг модели"),
                    Line,
                    Do("Вершина", "Вращать вокруг вершин"),
                    Do("Кость", "Вращать вокруг кости"),
                    Do("Полигон", "Вращать вокруг граней"),
                ],
            ),
            Line,
            Do("4-х оконный режим", "Четыре вида"),
            Do("Сброс вида", "Показать модель целиком"),
            Line,
            Do("Параметры выделения…", "Параметры выбора…"),
            Line,
            Do("Маскировка…", "Маскировка…"),
            Do("Параметры объекта…", "Параметры объекта…"),
            Do("Расширенное редактирование…", "Построение щелчками…"),
            Line,
            Do("Рисование веса", "Кисть весов"),
            Line,
            Do("Помощник выделения…", "Наборы выбора…"),
            Line,
            Do("Рисование эффекта", "Рисовать эффекты"),
            Do("Параметры эффекта…", "Эффекты (.fx)…"),
            Line,
            Do("Просмотр трансформаций", "Режим позы"),
            Do("Регулятор поз…", "Регулятор поз…"),
            Do("Регулятор морфа…", "Регулятор морфа…"),
        ],
    ),
    (
        "Инфо",
        &[
            Do("Закрыть дополнительные окна", "Закрыть дополнительные окна"),
            Line,
            Do("Проигрыватель движений…", "Открыть движение VMD…"),
            Do("Добавить второе движение…", "Добавить движение поверх…"),
            Do("Обновить эффект", "Обновить эффекты"),
            Line,
            Do("Измерения", "Измерения"),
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
    ("Оставить ближние к камере", "Ctrl+N", Scope::View),
    ("Обновить списки", "Ctrl+U", Scope::Any),
    ("Вернуться после перехода", "Ctrl+Q", Scope::Lists),
    ("Эффекты (.fx)…", "F11", Scope::Any),
    ("Показать только выбранное", "Ctrl+K", Scope::Any),
    ("Скрыть выбранное", "Ctrl+H", Scope::Any),
    ("Работать с гранями", "F", Scope::Any),
    ("Кость для вершин", "Ctrl+W", Scope::View),
    ("Собрать в одну вершину", "Ctrl+J", Scope::Any),
    ("Удалить вершины", "Shift+Delete", Scope::Any),
    ("Повернуть диагональ", "Ctrl+L", Scope::View),
    ("Оторвать грани", "Ctrl+E", Scope::Any),
    ("Расширить выбор", "Ctrl+X", Scope::Any),
    ("Общая нормаль", "Ctrl+B", Scope::Any),
    ("Привязать к ближайшей кости по оси", "Ctrl+M", Scope::Any),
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
    ("Д", "D", "3D-вид отдельным окном"),
    ("Т", "T", "Режим позы"),
];

pub(super) const TOOLS: &[&str] =
    &["Выбор щелчком", "Выбор рамкой", "Выбор обводкой", "Выбор кистью", "Выбор по граням", "Выбор кругом", "Мышь не выбирает"];

/// Значки нижней полосы 3D-окна.
const SIGNS: &[&str] = &[
    "Показывать кости",
    "Показывать вершины",
    "Показывать скрытые кости",
    "Показывать нормали",
    "Показывать рёбра",
    "Показывать тела",
    "Показывать соединения",
    "Показывать веса цветом",
];

/// Её подписанные переключатели; пустая подпись — черта, «Режим» — меню.
const SHOWN: &[(&str, &str)] = &[
    ("Спереди", "Только лицевая сторона"),
    ("", ""),
    ("Ось", "Показывать пол"),
    ("Контур", "Показывать контур"),
    ("", ""),
    ("Режим", ""),
    ("", ""),
    ("Тень", "Показывать тень на полу"),
    ("Своя тень", "Показывать свою тень"),
    ("", ""),
    ("Без перспективы", "Без перспективы"),
];

const SHADES: &[&str] = &["Как в MMD", "Без света", "Нормали цветом", "Клетка по развёртке", "Однотонная поверхность"];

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
    SHOWN.iter().filter(|(_, title)| !title.is_empty()).for_each(|(label, title)| visit(label, title));
    SIGNS.iter().chain(SHADES).for_each(|title| visit(title, title));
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
                Entry::Habit(label, of) => {
                    let label = crate::i18n::tr(label);
                    let on = *of(&mut self.settings.habits);
                    let response = ui.add(egui::Button::new(label).selected(on));
                    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
                    if response.clicked() {
                        self.habit(*of);
                        ui.close();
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
        strip(ui, |ui| {
            word(ui, t!("Выделение:"));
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
            word(ui, t!("Инструмент:"));
            for (sign, title) in ["・", "□", "δ", "○", "△", "Φ", "×"].into_iter().zip(TOOLS) {
                self.strip_switch(ui, Face::Text(sign), title, Told::Button);
            }
            edge(ui);
            word(ui, t!("Операция:"));
            for (letter, latin, title) in OPERATIONS {
                self.strip_switch(ui, Face::Text(if crate::i18n::is_russian() { letter } else { latin }), title, Told::Button);
            }
            edge(ui);
            self.strip_switch(ui, Face::Icon(Icon::Gizmo), "Показывать манипулятор", Told::Button);
            self.strip_switch(ui, Face::Icon(Icon::Quad), "Четыре вида", Told::Button);
            self.strip_switch(ui, Face::Text("Fx"), "Эффекты (.fx)…", Told::Button);
        });
    }

    pub(super) fn legacy_view_bottom(&mut self, ui: &mut egui::Ui) {
        strip(ui, |ui| {
            for (at, title) in SIGNS.iter().enumerate() {
                self.strip_switch(ui, Face::Sign(at), title, Told::Shown(title));
            }
            edge(ui);
            for (label, title) in SHOWN {
                if label.is_empty() {
                    edge(ui);
                } else if *label == "Режим" {
                    let mode = ui.menu_button(crate::i18n::tr(label), |ui| {
                        let ctx = ui.ctx().clone();
                        for title in SHADES {
                            if let Some(command) = COMMANDS.iter().find(|c| c.title == *title && self.offers(c)) {
                                self.menu_item(ui, &ctx, command, title);
                            }
                        }
                    });
                    mode.response.on_hover_text(t!("Как рисовать поверхность"));
                } else {
                    self.strip_switch(ui, Face::Text(crate::i18n::tr(label)), title, Told::Shown(label));
                }
            }
        });
    }

    /// Кнопка полосы, нажатая, пока действует её команда.
    fn strip_switch(&mut self, ui: &mut egui::Ui, face: Face, title: &'static str, told: Told) {
        let on = COMMANDS.iter().find(|c| c.title == title).and_then(|c| c.on).is_some_and(|on| on(self));
        self.strip_button(ui, face, title, on, told);
    }

    fn strip_button(&mut self, ui: &mut egui::Ui, face: Face, title: &'static str, on: bool, told: Told) {
        let Some(command) = COMMANDS.iter().find(|c| c.title == title && self.offers(c)) else { return };
        let (name, keys) = (crate::i18n::tr(title), self.keys.of(title));
        let hint = format!("{name}   {keys}\n{}", crate::i18n::tr(command.hint));
        let enabled = (command.ready)(self);
        let ink = if enabled { egui::Color32::BLACK } else { egui::Color32::from_gray(150) };
        let font = egui::FontId::new(12.0, egui::FontFamily::Name("classic".into()));
        let text = if let Face::Text(text) = face { Some(ui.painter().layout_no_wrap(text.to_owned(), font, ink)) } else { None };
        let width = text.as_ref().map_or(23.0, |g| (g.size().x + 8.0).max(23.0));
        let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
        let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 22.0), sense);
        response.widget_info(|| {
            let label = match told {
                Told::Button => t!("Кнопка: {}", name),
                Told::Shown(label) => t!("3D: {}", crate::i18n::tr(label)),
            };
            egui::WidgetInfo::selected(egui::Role::Button, enabled, on, label)
        });
        // Кнопки полос Windows плоские: рамка видна только у нажатой и под указателем.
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
            Face::Text(_) => {}
        }
        if let Some(text) = text {
            ui.painter().galley(rect.center() - text.size() * 0.5, text, ink);
        }
        let response = response.on_hover_text(hint.as_str()).on_disabled_hover_text(hint.as_str());
        if response.clicked() {
            (command.run)(self, &ui.ctx().clone());
        }
    }
}

/// Что нарисовано на кнопке полосы.
#[derive(Clone, Copy)]
enum Face {
    Text(&'static str),
    Icon(Icon),
    /// Цветной значок нижней полосы: номер в [`SIGNS`].
    Sign(usize),
}

/// Как кнопка называется для программ чтения с экрана.
#[derive(Clone, Copy)]
enum Told {
    Button,
    Shown(&'static str),
}

/// Полоса кнопок Windows: в одну строку, а если тесно — в несколько.
fn strip(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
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

fn word(ui: &mut egui::Ui, text: &str) {
    ui.label(text);
    ui.add_space(3.0);
}

fn edge(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(7.0, 22.0), egui::Sense::hover());
    ui.painter().vline(rect.center().x, rect.y_range(), egui::Stroke::new(1.0, egui::Color32::from_gray(160)));
}

/// Цветные значки нижней полосы: по ним узнают, что показано в 3D-виде.
fn sign(painter: &egui::Painter, at: egui::Pos2, which: usize, strength: f32) {
    use egui::{Color32, Stroke, vec2};
    let color = |r, g, b| Color32::from_rgb(r, g, b).gamma_multiply(strength);
    let ring = |color| {
        painter.circle(at, 4.8, Color32::TRANSPARENT, Stroke::new(1.0, color));
        painter.circle_filled(at, 2.1, color);
    };
    let dots = |color| {
        for (x, y) in [(-4.0, -3.0), (0.0, -4.5), (4.0, -2.0), (-2.0, 0.5), (2.5, 1.5), (-4.5, 3.5), (0.5, 4.5), (4.5, 4.5)] {
            painter.rect_filled(egui::Rect::from_center_size(at + vec2(x, y), vec2(2.0, 2.0)), 0.0, color);
        }
    };
    let hatch = |color| {
        (0..4).for_each(|i| {
            let from = at + vec2(-5.0 + 3.0 * i as f32, 3.0);
            painter.line_segment([from, from + vec2(1.5, -6.0)], Stroke::new(1.2, color));
        })
    };
    let capsule = |fill: Color32, line: Color32| {
        let rect = egui::Rect::from_center_size(at, vec2(7.0, 12.0));
        painter.rect(rect, 3.5, fill, Stroke::new(1.0, line), egui::StrokeKind::Inside);
    };
    match which {
        0 => ring(color(64, 72, 204)),
        1 => dots(color(96, 200, 40)),
        2 => ring(color(140, 140, 140)),
        3 => hatch(color(120, 120, 120)),
        4 => {
            let points = [vec2(-5.0, -4.0), vec2(5.0, -4.0), vec2(0.0, 5.0)].map(|v| at + v);
            painter.add(egui::Shape::closed_line(points.to_vec(), Stroke::new(1.3, color(230, 40, 40))));
        }
        5 => capsule(color(150, 230, 60), color(90, 170, 20)),
        6 => {
            let rect = egui::Rect::from_center_size(at, vec2(8.0, 8.0));
            painter.rect(rect, 1.0, color(240, 214, 40), Stroke::new(1.0, color(120, 100, 0)), egui::StrokeKind::Inside);
        }
        _ => {
            // Вес цветом: от синего к красному.
            let rect = egui::Rect::from_center_size(at, vec2(12.0, 12.0));
            sabi_ui::classic::shade_on(painter, rect, (color(230, 30, 30), color(40, 40, 220)));
        }
    }
}
