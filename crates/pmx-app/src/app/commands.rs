//! Реестр команд. Каждая команда описана один раз: отсюда строятся меню,
//! палитра (Ctrl+P), список сочетаний клавиш и сами сочетания.

use egui::{Key, Modifiers};
use pmx_doc::morphs::combine;
use pmx_doc::ops::{classic, shape, skeleton as bones, uv};
use pmx_doc::{assist, tags};
use pmx_render::Shading;

use super::classic::OnBones;
use super::form::entry::{ENTRY, Entry};
use super::form::texture::Role;
use super::select::{Build, SelectTool};
use super::*;
use crate::settings::Module;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Menu {
    File,
    Edit,
    Select,
    Mesh,
    Skeleton,
    Morphs,
    Physics,
    Pose,
    Batch,
    Plugins,
    View,
    Help,
    /// Действия, которые стоят только в меню старого вида; найти их можно и по названию.
    Classic,
}

impl Menu {
    pub fn title(self) -> &'static str {
        Self::ALL.iter().find(|(m, _)| *m == self).map_or("Старое меню", |m| m.1)
    }

    pub const ALL: [(Menu, &'static str); 12] = [
        (Menu::File, "Файл"),
        (Menu::Edit, "Правка"),
        (Menu::Select, "Выбор"),
        (Menu::Mesh, "Сетка"),
        (Menu::Skeleton, "Скелет"),
        (Menu::Morphs, "Морф"),
        (Menu::Physics, "Физика"),
        (Menu::Pose, "Поза"),
        (Menu::Batch, "Пакетно"),
        (Menu::Plugins, "Плагины"),
        (Menu::View, "Вид"),
        (Menu::Help, "Справка"),
    ];
}

pub(crate) struct Command {
    pub menu: Menu,
    pub module: Module,
    pub title: &'static str,
    pub hint: &'static str,
    /// Сочетание клавиш в виде «Ctrl+Shift+S»; пусто — нет.
    pub keys: &'static str,
    pub ready: fn(&App) -> bool,
    pub run: fn(&mut App, &egui::Context),
    /// Перед командой в меню стоит черта.
    pub line: bool,
    /// Состояние переключателя: у таких команд в меню стоит галочка.
    pub on: Option<fn(&App) -> bool>,
}

/// Когда команда доступна.
mod when {
    use super::*;
    pub fn always(_: &App) -> bool {
        true
    }
    pub fn model(a: &App) -> bool {
        a.model.is_some()
    }
    /// Прежнему виду выбранные вершины для этого не нужны.
    pub fn loose_vertices(a: &App) -> bool {
        if a.legacy() { model(a) } else { vertices(a) }
    }
    pub fn vertices(a: &App) -> bool {
        a.model.as_ref().is_some_and(|m| m.vertex_selection.contains(&true))
    }
    pub fn some(a: &App, list: List) -> bool {
        a.model.as_ref().is_some_and(|m| m.selection.get(list).len() > 0)
    }
    pub fn bones(a: &App) -> bool {
        some(a, List::Bones)
    }
    pub fn morphs(a: &App) -> bool {
        some(a, List::Morphs)
    }
    pub fn bodies(a: &App) -> bool {
        some(a, List::Bodies)
    }
    /// Дефектные грани новый вид ищет во всей модели, прежний — среди выбранных.
    pub fn spoiled(a: &App) -> bool {
        if a.legacy() { faces(a) } else { model(a) }
    }
    /// Выбраны грани. Прежний вид знает их и без выбранных вершин.
    pub fn faces(a: &App) -> bool {
        if a.legacy() { a.model.as_ref().is_some_and(|m| m.has_faces()) } else { vertices(a) }
    }
    pub fn posing(a: &App) -> bool {
        a.is_posing()
    }
}

const fn c(
    menu: Menu,
    module: Module,
    title: &'static str,
    hint: &'static str,
    keys: &'static str,
    ready: fn(&App) -> bool,
    run: fn(&mut App, &egui::Context),
) -> Command {
    Command { menu, module, title, hint, keys, ready, run, line: false, on: None }
}

impl Command {
    /// Та же команда с чертой перед ней.
    const fn below(mut self) -> Self {
        self.line = true;
        self
    }

    const fn switch(mut self, on: fn(&App) -> bool) -> Self {
        self.on = Some(on);
        self
    }

    #[cfg(test)]
    pub fn shortcut(&self) -> Option<(Modifiers, Key)> {
        parse_keys(self.keys)
    }
}

/// Разобрать запись «Ctrl+Shift+S». Пустая и непонятная — не сочетание.
pub(super) fn parse_keys(keys: &str) -> Option<(Modifiers, Key)> {
    let mut modifiers = Modifiers::NONE;
    let mut key = None;
    for part in keys.split('+').filter(|p| !p.is_empty()) {
        match part {
            "Ctrl" => modifiers |= Modifiers::COMMAND,
            "Shift" => modifiers |= Modifiers::SHIFT,
            "Alt" => modifiers |= Modifiers::ALT,
            name => key = Key::from_name(name),
        }
    }
    Some((modifiers, key?))
}

use Menu as M;
use Module as P;

#[rustfmt::skip]
pub(crate) const COMMANDS: &[Command] = &[
    // ── Файл ──
    c(M::File, P::Core, "Создать", "Пустая модель с костью «センター» и системными рамками", "Ctrl+N", when::always, |a, x| if a.legacy() { a.ask_edit(super::asks::Ask::New, x) } else { a.request(Pending::New, x) }),
    c(M::File, P::Core, "Открыть…", "Модель PMX, PMD, X или OBJ", "Ctrl+O", when::always, |a, x| a.request(Pending::OpenDialog, x)),
    c(M::File, P::Core, "Сохранить", "Записать модель в её файл; прежний файл остаётся рядом с добавкой .bak", "Ctrl+S", when::model, |a, _| { a.save(); }),
    c(M::File, P::Core, "Сохранить как…", "Записать модель в другой файл", "Ctrl+Shift+S", when::model, |a, _| { a.save_as_dialog(); }),
    c(M::File, P::Core, "Ещё одно окно программы", "Запустить программу ещё раз: удобно переносить строки между двумя моделями", "", when::always, |a, _| a.open_copy(None)).below(),
    c(M::File, P::Exchange, "Добавить модель…", "Добавить в открытую модель всё содержимое другой: одежду, причёску, аксессуар", "", when::model, |a, _| a.append_dialog()).below(),
    c(M::File, P::Exchange, "Импорт из CSV…", "Применить файл CSV к открытой модели: одноимённые объекты заменяются, новые добавляются", "", when::model, |a, _| if let Some(path) = a.csv_dialog().pick_file() { a.load_csv(vec![path]) }),
    c(M::File, P::Exchange, "Экспорт в CSV…", "Вся модель текстом CSV, как в оригинальном редакторе", "", when::model, |a, _| if let Some(path) = a.save_csv_dialog("model.csv") { a.export_csv(path); }).below(),
    c(M::File, P::Exchange, "Экспорт в OBJ…", "Сетка и материалы для Blender и других программ", "", when::model, |a, _| a.export_dialog("obj")),
    c(M::File, P::Exchange, "Экспорт в X…", "Аксессуар MMD: сетка в десять раз мельче модели, как принято у аксессуаров", "", when::model, |a, _| a.export_dialog("x")),
    c(M::File, P::Exchange, "Экспорт в PMD…", "Старый формат MMD; всё, что в него не помещается, будет перечислено", "", when::model, |a, _| a.export_dialog("pmd")),
    c(M::File, P::Poses, "Открыть движение VMD…", "Проиграть движение на открытой модели", "", when::model, |a, _| a.open_motion_dialog()).below(),
    c(M::File, P::Poses, "Добавить движение поверх…", "Второй файл VMD к уже открытому: так складывают тело и лицо", "", when::model, |a, _| a.add_motion_dialog()),
    c(M::File, P::Poses, "Сверить движение VMD…", "Какие кости и морфы движения есть в модели", "", when::model, |a, _| a.motion_dialog()),
    c(M::File, P::Core, "Выход", "Закрыть программу", "", when::always, |a, x| a.request(Pending::Close, x)).below(),

    // ── Правка ──
    c(M::Edit, P::Core, "Отменить", "Вернуть модель на шаг назад", "Ctrl+Z", |a| a.undo_name().is_some(), |a, _| a.undo()),
    c(M::Edit, P::Core, "Повторить", "Снова сделать отменённое", "Ctrl+Y", |a| a.redo_name().is_some(), |a, _| a.redo()),
    c(M::Edit, P::Core, "История изменений…", "Все шаги по порядку и точки возврата на диске: можно вернуться к любому", "F8", when::model, |a, _| a.show_timeline()).switch(|a| a.timeline.shown || a.has_panel("history")),
    c(M::Edit, P::Core, "Удалить выбранное", "Строки списка, а в 3D-виде — выбранные вершины или грани", "Delete", when::model, |a, _| a.remove_selected()),
    c(M::Edit, P::Exchange, "Копировать строки", "Строки списка — текстом CSV, тем же, что у оригинального редактора: его можно вставить туда, в таблицу или в другую модель", "", App::can_copy_rows, |a, x| a.copy_rows_to_clipboard(x)).below(),
    c(M::Edit, P::Exchange, "Вставить строки", "Строки CSV из буфера обмена — в список текущей вкладки: одноимённые объекты заменяются, новые встают в конец", "", |a| a.model.is_some() && (a.tab.list().is_some() || a.tab == Tab::Vertices), |_, x| x.send_viewport_cmd(egui::ViewportCommand::RequestPaste)),
    c(M::Edit, P::Core, "Теги модели…", "Данные вида <имя>…</имя> в комментарии и заметках материалов", "", when::model, |a, _| a.open_tags()).below().switch(|a| a.legacy() && a.tag_rows.is_some()),
    c(M::Edit, P::Core, "Настройки…", "Язык, тема, масштаб, запасные копии, части программы", "Ctrl+Comma", when::always, |a, _| a.windows.settings = true).below(),
    c(M::Edit, P::Core, "Настройка интерфейса…", "Вид как в старом PMX Editor или новый, кнопки, клавиши, поведение мыши", "", when::always, |a, _| a.customize.open = true),

    // ── Выбор ──
    c(M::Select, P::Core, "Выбрать всё", "Все вершины или все строки списка", "Ctrl+A", when::model, |a, _| a.choose_all()),
    c(M::Select, P::Core, "Снять выбор", "Ничего не выбрано", "Escape", when::model, |a, _| a.choose_none()),
    c(M::Select, P::Mesh, "Обратить выбор вершин", "Выбранные вершины становятся невыбранными и наоборот", "Ctrl+I", when::model, |a, _| if a.legacy() { a.invert_choice() } else { a.choose_vertices(|m| (0..m.vertex_selection.len()).filter(|v| !m.vertex_selection[*v]).collect()) }),
    c(M::Select, P::Mesh, "Вернуть прежний выбор", "Вершины, выбранные до последнего изменения выбора", "", when::model, |a, _| a.restore_selection()),
    c(M::Select, P::Core, "Показать в списке", "Прокрутить список к выбранной строке", "", when::model, |a, _| { a.filter.clear(); a.reveal = true; a.bring_choice(); }),
    c(M::Select, P::Mesh, "Расширить выбор", "Добавить соседние вершины по граням", "Ctrl+Plus", when::vertices, |a, _| a.choose_vertices(|m| shape::grow(m.doc.pmx(), &m.selected_vertices()))).below(),
    c(M::Select, P::Mesh, "Сузить выбор", "Убрать вершины по краю выбранного", "Ctrl+Minus", when::vertices, |a, _| a.choose_vertices(|m| shape::shrink(m.doc.pmx(), &m.selected_vertices()))),
    c(M::Select, P::Mesh, "Связанный кусок", "Все вершины куска сетки, которого касается выбор", "L", when::vertices, |a, _| a.choose_vertices(|m| shape::linked(m.doc.pmx(), &m.selected_vertices()))),
    c(M::Select, P::Mesh, "Ближние вершины…", "Добавить вершины не дальше заданного расстояния от выбранных", "", when::vertices, |a, _| a.ask("Ближние вершины", &[("Расстояние", 0.1, 0.005)], |a, v| a.select_near(v[0]))),
    c(M::Select, P::Mesh, "Правая половина", "Вершины со стороны правой руки модели", "", when::model, |a, _| a.choose_half(true)).below(),
    c(M::Select, P::Mesh, "Левая половина", "Вершины со стороны левой руки модели", "", when::model, |a, _| a.choose_half(false)),
    c(M::Select, P::Mesh, "Вершины без граней", "Вершины, которые не входят ни в одну грань", "", when::model, |a, _| a.choose_vertices(|m| mesh::loose_vertices(m.doc.pmx()))),
    c(M::Select, P::Mesh, "Вершины выбранных материалов", "Вершины граней тех материалов, что выбраны в списке", "", |a| when::some(a, List::Materials), |a, _| a.choose_vertices(|m| m.selection.material.all().into_iter().flat_map(|i| uv::material_vertices(m.doc.pmx(), i)).collect())),
    c(M::Select, P::Mesh, "Вершины выбранных костей", "Вершины, на которые выбранные кости влияют", "", when::bones, |a, _| a.choose_vertices(|m| { let own = m.selection.bone.all(); m.doc.pmx().vertices.iter().enumerate().filter(|(_, v)| pmx_doc::weights::influences(&v.skinning).iter().any(|(b, _)| own.contains(&(*b as usize)))).map(|(i, _)| i).collect() })),
    c(M::Select, P::Skeleton, "Кости выбранных вершин", "Кости, на которых держатся выбранные вершины", "", when::vertices, |a, _| a.choose_bones(|m| { let mut all: Vec<usize> = m.selected_vertices().iter().flat_map(|v| pmx_doc::weights::influences(&m.doc.pmx().vertices[*v].skinning)).filter_map(|(b, _)| usize::try_from(b).ok()).collect(); all.sort_unstable(); all.dedup(); all })).below(),
    c(M::Select, P::Skeleton, "Кости с потомками", "Добавить к выбранным костям всех их потомков", "", when::bones, |a, _| a.choose_bones(|m| bones::with_children(m.doc.pmx(), &m.selection.bone.all()))),
    c(M::Select, P::Skeleton, "Парные кости", "Выбрать кости с другой стороны тела", "", when::bones, |a, _| a.choose_bones(|m| m.selection.bone.all().into_iter().filter_map(|b| bones::mirrored_bone(m.doc.pmx(), b)).collect())),
    c(M::Select, P::Core, "Скрыть выбранное", "Выбранные вершины и их грани исчезают из 3D-вида; модель не меняется", "Shift+H", when::vertices, |a, _| a.mask_selection(false)).below(),
    c(M::Select, P::Core, "Показать только выбранное", "Всё, кроме выбранного, исчезает из 3D-вида; модель не меняется", "Ctrl+H", when::vertices, |a, _| a.mask_selection(true)),
    c(M::Select, P::Core, "Обратить скрытое", "Скрытое показывается, показанное скрывается", "", when::model, |a, _| a.invert_mask()),
    c(M::Select, P::Core, "Показать всё скрытое", "Вернуть на вид скрытые вершины и материалы", "Alt+H", when::model, |a, _| a.unmask()),
    c(M::Select, P::Core, "Маскировка…", "Что скрыто в 3D-виде: вершины и материалы", "", when::model, |a, _| a.dialogs.mask ^= true).switch(|a| a.dialogs.mask),
    c(M::Select, P::Core, "Наборы выбора…", "Запомнить выбранное под именем и выбрать снова", "", when::model, |a, _| a.dialogs.sets ^= true).switch(|a| a.dialogs.sets),
    c(M::Select, P::Core, "Параметры выбора…", "Радиус круга, точность щелчка, только лицевая сторона", "", when::always, |a, _| a.dialogs.select ^= true).switch(|a| a.dialogs.select),
    c(M::Select, P::Core, "Выбор щелчком", "Мышь выбирает только щелчком", "", when::always, |a, _| a.set_tool(SelectTool::Point)).switch(|a| a.view.tool == SelectTool::Point).below(),
    c(M::Select, P::Core, "Выбор рамкой", "Прямоугольник от угла до угла", "", when::always, |a, _| a.set_tool(SelectTool::Rect)).switch(|a| a.view.tool == SelectTool::Rect),
    c(M::Select, P::Core, "Выбор обводкой", "Обвести нужное от руки", "", when::always, |a, _| a.set_tool(SelectTool::Lasso)).switch(|a| a.view.tool == SelectTool::Lasso),
    c(M::Select, P::Core, "Выбор кистью", "Выбирается всё, по чему прошёл круг", "", when::always, |a, _| a.set_tool(SelectTool::Circle)).switch(|a| a.view.tool == SelectTool::Circle),
    c(M::Select, P::Core, "Выбор по граням", "Выбирается грань под указателем", "", when::always, |a, _| a.set_tool(SelectTool::Face)).switch(|a| a.view.tool == SelectTool::Face),
    c(M::Select, P::Core, "Выбор кругом", "Круг растягивают от середины", "", when::always, |a, _| a.set_tool(SelectTool::Ring)).switch(|a| a.view.tool == SelectTool::Ring),
    c(M::Select, P::Core, "Мышь не выбирает", "Левая кнопка только вращает камеру", "", when::always, |a, _| a.set_tool(SelectTool::Off)).switch(|a| a.view.tool == SelectTool::Off),
    c(M::Select, P::Core, "Работать с вершинами", "Вершины видны и выбираются в 3D-виде", "Alt+1", when::always, |a, _| a.toggle_kind(Tab::Vertices)).switch(|a| a.kind_on(Tab::Vertices)).below(),
    c(M::Select, P::Core, "Работать с гранями", "Щелчок в 3D-виде выбирает грань", "Alt+2", when::always, |a, _| a.toggle_kind(Tab::Faces)).switch(|a| a.kind_on(Tab::Faces)),
    c(M::Select, P::Core, "Работать с костями", "Кости видны и выбираются в 3D-виде", "Alt+3", when::always, |a, _| a.toggle_kind(Tab::Bones)).switch(|a| a.kind_on(Tab::Bones)),
    c(M::Select, P::Core, "Работать с телами", "Тела видны и выбираются в 3D-виде", "Alt+5", when::always, |a, _| a.toggle_kind(Tab::Bodies)).switch(|a| a.kind_on(Tab::Bodies)),
    c(M::Select, P::Core, "Работать с соединениями", "Соединения видны и выбираются в 3D-виде", "Alt+6", when::always, |a, _| a.toggle_kind(Tab::Joints)).switch(|a| a.kind_on(Tab::Joints)),

    // ── Сетка ──
    c(M::Mesh, P::Mesh, "Создать фигуру…", "Плоскость, куб, сфера, цилиндр, тор, верёвка", "", when::model, |a, _| a.windows.figure = !(a.legacy() && a.windows.figure)).switch(|a| a.legacy() && a.windows.figure),
    c(M::Mesh, P::Mesh, "Объёмный текст…", "Буквы любого шрифта объёмной сеткой", "", when::model, |a, _| a.dialogs.text = true),
    c(M::Mesh, P::Mesh, "Построение щелчками…", "Ставить грани и кости щелчками в 3D-виде", "", when::model, |a, _| { a.dialogs.build ^= true; a.view.build = (a.dialogs.build && !a.legacy()).then_some(Build::Faces); }).switch(|a| a.dialogs.build),
    c(M::Mesh, P::Mesh, "Параметры объекта…", "Сдвинуть, повернуть и растянуть выбранное на точные числа", "", when::model, |a, _| a.dialogs.object ^= true).switch(|a| a.dialogs.object),
    c(M::Mesh, P::Mesh, "Нож", "Провести в 3D-виде линию: грани под ней разрежутся. Если выбраны грани, режутся только они", "K", when::model, |a, _| a.toggle_knife()).switch(|a| a.knife.on).below(),
    c(M::Mesh, P::Mesh, "Разрезать посередине", "Разрез по плоскости X = 0: после него половину можно отзеркалить без щели", "", when::model, |a, _| a.cut_by(Vec3::ZERO, Vec3::X)),
    c(M::Mesh, P::Mesh, "Выдавить грани…", "Выбранные грани отходят вдоль нормалей, по краю вырастают стенки", "", when::faces, |a, _| a.ask("Выдавить грани", &[("На сколько", 0.1, 0.01)], |a, v| a.extrude(v[0]))),
    c(M::Mesh, P::Mesh, "Разделить грани", "Каждая выбранная грань делится на четыре", "", when::faces, |a, _| a.on_faces("Разделить грани", |p, f| { shape::subdivide(p, f); })),
    c(M::Mesh, P::Mesh, "Повернуть диагональ", "Две соседние выбранные грани меняют общее ребро", "", when::faces, |a, _| a.turn_diagonal()),
    c(M::Mesh, P::Mesh, "Оторвать грани", "Выбранные грани перестают делить вершины с остальными", "", when::faces, |a, _| a.tear_faces("Оторвать грани", false)).below(),
    c(M::Mesh, P::Mesh, "Оторвать каждую грань", "У каждой выбранной грани становятся свои вершины", "", when::faces, |a, x| a.confirm(t!("Отделить общие вершины выбранной грани?"), x, |a, _| a.tear_faces("Оторвать каждую грань", true))),
    c(M::Mesh, P::Mesh, "Сгладить форму", "Выбранные вершины сдвигаются к среднему соседей", "", when::vertices, |a, _| a.on_vertices("Сгладить форму", Sections::VERTICES, |p, v| shape::relax(p, v, 0.5))),
    c(M::Mesh, P::Mesh, "Собрать в одну вершину", "Все выбранные вершины сходятся в их середине и становятся одной", "", when::vertices, |a, _| a.join_vertices()).below(),
    c(M::Mesh, P::Mesh, "Слить близкие вершины…", "Выбранные вершины ближе заданного расстояния становятся одной", "", when::vertices, |a, _| if a.legacy() { a.ask_join_near() } else { a.ask("Слить близкие вершины", &[("Расстояние", 0.001, 0.0005)], |a, v| { a.vertex_tools.weld_distance = v[0]; a.count_edit("Слить близкие вершины", mesh::SECTIONS, |p, v, t| mesh::weld(p, v, t.weld_distance, mesh::WeldMatch { uv: t.keep_seams, normal: t.keep_edges }).1.vertices); }) }),
    c(M::Mesh, P::Mesh, "Удалить вершины", "Выбранные вершины вместе с их гранями", "", when::vertices, |a, x| a.delete_vertices(x)),
    c(M::Mesh, P::Mesh, "Удалить грани", "Грани, у которых выбраны все три вершины; вершины остаются", "", when::faces, |a, x| a.confirm(t!("Удалить выбранную поверхность? Вершины останутся."), x, |a, _| a.remove_faces())),
    c(M::Mesh, P::Mesh, "Вывернуть грани", "Лицевая сторона выбранных граней становится изнанкой", "", when::faces, |a, _| a.turn_faces()),
    c(M::Mesh, P::Mesh, "Отделить в новый материал", "Выбранные грани уходят в новый материал с теми же свойствами", "", when::faces, |a, _| a.count_faces("Отделить в новый материал", |p, f| mesh::split_material(p, f).len())),
    c(M::Mesh, P::Mesh, "Отзеркалить сетку", "Копия выбранных вершин и граней с другой стороны, с привязкой к парным костям", "", when::vertices, |a, _| a.count_edit("Отзеркалить сетку", Sections::ALL, |p, v, _| mesh::mirror(p, v).vertices)),
    c(M::Mesh, P::Mesh, "Удалить вырожденные грани", "Грани нулевой площади и с повторными вершинами — во всей модели", "", when::spoiled, |a, x| a.confirm(t!("Удалить дефектные грани?"), x, |a, _| if a.legacy() { a.remove_found("Удалить вырожденные грани", t!("Дефектные полигоны не найдены."), classic::bad_faces) } else { a.count_edit("Удалить вырожденные грани", mesh::SECTIONS, |p, _, _| { let bad = mesh::degenerate_triangles(p); mesh::remove_triangles(p, &bad) }); })),
    c(M::Mesh, P::Mesh, "Удалить повторные грани", "Грани того же материала на тех же вершинах — во всей модели", "", when::model, |a, _| a.count_edit("Удалить повторные грани", mesh::SECTIONS, |p, _, _| { let bad = mesh::duplicate_triangles(p); mesh::remove_triangles(p, &bad) })),
    c(M::Mesh, P::Mesh, "Пересчитать нормали", "Нормали выбранных вершин — по их граням", "", when::vertices, |a, x| a.confirm(t!("Усреднить нормали выбранных вершин по граням?"), x, |a, _| { let how = if a.legacy() { mesh::average_face_normals } else { mesh::recompute_normals }; a.count_edit("Пересчитать нормали", Sections::VERTICES, |p, v, _| how(p, v)); })).below(),
    c(M::Mesh, P::Mesh, "Сгладить нормали", "Общая нормаль у выбранных вершин, стоящих в одной точке", "", when::vertices, |a, _| a.soften_normals()),
    c(M::Mesh, P::Mesh, "Развернуть нормали", "Нормали выбранных вершин смотрят в обратную сторону", "", when::vertices, |a, _| a.count_edit("Развернуть нормали", Sections::VERTICES, |p, v, _| mesh::flip_normals(p, v))),
    c(M::Mesh, P::Mesh, "Толщина контура вершин…", "Во сколько раз контур у выбранных вершин толще обычного; 0 — без контура", "", when::vertices, |a, _| if a.legacy() { a.ask_edge() } else { a.ask("Толщина контура вершин", &[("Во сколько раз", 1.0, 0.01)], |a, v| { let size = v[0].max(0.0); a.count_edit("Толщина контура", Sections::VERTICES, |p, v, _| { v.iter().for_each(|i| p.vertices[*i].edge_scale = size); v.len() }); }) }),
    c(M::Mesh, P::Mesh, "Развёртка с вида", "Выбранные вершины получают развёртку такой, какой их сейчас видит камера", "", when::vertices, |a, _| a.project_uv()),
    c(M::Mesh, P::Mesh, "Выровнять по X", "Все выбранные вершины получают одно значение X — среднее", "", when::vertices, |a, _| a.align([true, false, false])).below(),
    c(M::Mesh, P::Mesh, "Выровнять по Y", "Все выбранные вершины получают одно значение Y — среднее", "", when::vertices, |a, _| a.align([false, true, false])),
    c(M::Mesh, P::Mesh, "Выровнять по Z", "Все выбранные вершины получают одно значение Z — среднее", "", when::vertices, |a, _| a.align([false, false, true])),
    c(M::Mesh, P::Mesh, "Привязка SDEF", "Суставы сгибаются без сплющивания; годится для вершин на двух костях", "", when::loose_vertices, |a, x| a.confirm(t!("Изменить метод деформации на SDEF?\n(только выбранные вершины)"), x, |a, _| { let to = if a.legacy() { shape::to_sdef_classic } else { shape::to_sdef }; a.set_binding("Привязка SDEF", t!("Готово."), |p, v| { to(p, v); }) })).below(),
    c(M::Mesh, P::Mesh, "Привязка BDEF", "Обычная привязка вершин", "", when::loose_vertices, |a, x| a.confirm(t!("Применить метод деформации BDEF?"), x, |a, _| { let old = a.legacy(); a.set_binding("Привязка BDEF", t!("Выполнено."), |p, v| if old { classic::set_deform(p, v, false) } else { shape::set_qdef(p, v, false); }) })),
    c(M::Mesh, P::Mesh, "Привязка QDEF", "Двойные кватернионы, только PMX 2.1; MMD их не поддерживает", "", when::loose_vertices, |a, x| a.confirm(t!("Применить метод деформации QDEF?\n(только выбранные вершины)"), x, |a, _| { let old = a.legacy(); a.set_binding("Привязка QDEF", t!("Готово."), |p, v| if old { classic::set_deform(p, v, true) } else { shape::set_qdef(p, v, true); }) })),
    c(M::Mesh, P::Mesh, "Исправить точки SDEF", "Точка C возвращается на ось между костями", "", when::model, |a, _| { let n = a.edit("Исправить точки SDEF", Sections::VERTICES, shape::normalize_sdef); a.say(format!("Исправлено вершин: {}", n.unwrap_or(0))); }),
    c(M::Mesh, P::Mesh, "Перенести веса с модели…", "Выбранные вершины получают веса ближайшей поверхности другой модели; кости сопоставляются по именам", "", when::vertices, |a, _| a.transfer_dialog()).below(),
    c(M::Mesh, P::Mesh, "Веса по близости костей…", "Привязать выбранные вершины к ближайшим костям: к выбранным, а без выбора — к любым", "", when::vertices, |a, _| a.ask("Веса по близости костей", &[("Мягкость, 0…1", 0.5, 0.01), ("Костей на вершину, 1…4", 2.0, 0.05)], |a, v| a.weights_by_distance(v[0], v[1]))),
    c(M::Mesh, P::Mesh, "Сгладить веса", "Веса выбранных вершин — среднее с соседями по граням", "", when::vertices, |a, _| a.count_edit("Сгладить веса", Sections::VERTICES, |p, v, _| pmx_doc::weights::smooth(p, &v.iter().map(|i| (*i, 1.0)).collect::<Vec<_>>()))),
    c(M::Mesh, P::Mesh, "Отразить веса", "Выбранные вершины получают веса вершин с другой стороны модели", "", when::vertices, |a, _| if a.legacy() { a.ask_mirror() } else { a.count_edit("Отразить веса", Sections::VERTICES, |p, v, t| pmx_doc::weights::mirror(p, v, t.mirror_tolerance).copied) }),
    c(M::Mesh, P::Mesh, "Кисть весов", "Левая кнопка в 3D-виде красит вес кости, выбранной на вкладке «Вершины»", "Alt+4", when::model, |a, _| a.toggle_brush()).switch(|a| a.vertex_tools.brush),
    c(M::Mesh, P::Mesh, "Взять из другой модели…", "Развёртка, нормали, веса или положения вершин копии той же модели", "", when::model, |a, _| a.take_dialog()),

    // ── Скелет ──
    c(M::Skeleton, P::Physics, "Тела по выбранным костям…", "По телу на каждую выбранную кость; цепочкой с соединениями — для волос, юбок и хвостов", "", when::model, |a, _| a.skeleton.bodies_open = true),
    c(M::Skeleton, P::Skeleton, "IK к выбранной кости…", "Новая кость IK, которая тянет к себе выбранную кость, сгибая кости выше неё", "", when::model, |a, _| a.skeleton.ik_open = true),
    c(M::Skeleton, P::Skeleton, "Кость посередине вершин", "Новая кость в середине выбранных вершин", "", when::vertices, |a, _| a.bone_from_vertices(false)).below(),
    c(M::Skeleton, P::Skeleton, "Кость для вершин", "Новая кость в середине выбранных вершин; вершины целиком переходят на неё", "", when::vertices, |a, _| a.bone_from_vertices(true)),
    c(M::Skeleton, P::Skeleton, "Дублировать над костью", "Копия становится родителем кости: ещё один рычаг", "", when::bones, |a, x| a.confirm(t!("Дублировать выбранные кости?"), x, |a, _| a.duplicate_bones(true))).below(),
    c(M::Skeleton, P::Skeleton, "Дублировать под костью", "Копия становится потомком кости и забирает её потомков", "", when::bones, |a, x| a.confirm(t!("Дублировать выбранные кости?"), x, |a, _| a.duplicate_bones(false))),
    c(M::Skeleton, P::Skeleton, "Промежуточные кости", "Между каждой выбранной костью и её выбранным родителем встаёт кость", "", when::bones, |a, x| if !a.legacy() || a.selected_all(List::Bones).len() > 1 { a.confirm(t!("Создать промежуточные кости?"), x, |a, _| { let copies = a.bone_copies(); a.on_bones("Промежуточные кости", |p, b| bones::intermediate(p, b, copies)) }) }),
    c(M::Skeleton, P::Skeleton, "Операционные кости", "Кость «…_op», движение которой наследует выбранная", "", when::bones, |a, x| a.confirm(t!("Добавить к выбранным костям операционные?\nКости, которые уже наследуют движение, останутся как есть."), x, |a, _| a.operation_bones())),
    c(M::Skeleton, P::Skeleton, "Соединить цепочкой", "Каждая следующая выбранная кость становится потомком предыдущей", "", when::bones, |a, _| a.on_bones("Соединить кости цепочкой", |p, b| { bones::chain(p, b); b.to_vec() })),
    c(M::Skeleton, P::Skeleton, "Локальные оси по направлению", "Ось X смотрит вдоль кости: пальцы и руки вращаются как надо", "", when::bones, |a, x| a.confirm(t!("Направить локальные оси выбранных костей вдоль них?"), x, |a, _| a.set_axes("Локальные оси костей", bones::set_local_axes))).below(),
    c(M::Skeleton, P::Skeleton, "Убрать локальные оси", "Кость вращается по осям модели", "", when::bones, |a, x| a.confirm(t!("Сбросить локальную ось выбранной кости?"), x, |a, _| a.clear_axes())),
    c(M::Skeleton, P::Skeleton, "Закрепить ось вращения", "Кость вращается только вокруг себя — для костей скручивания", "", when::bones, |a, x| a.confirm(t!("Ограничить вращение выбранных костей осью к их хвосту?"), x, |a, _| { let how = if a.legacy() { classic::fix_axis } else { bones::fix_axis }; a.set_axes("Закрепить ось вращения", how) })),
    c(M::Skeleton, P::Skeleton, "Зеркальная пара", "Создать или поправить кости, тела и соединения с другой стороны", "", App::can_mirror, |a, x| if a.legacy() { a.copy_to_other_side(x) } else { a.mirror_objects() }).below(),
    c(M::Skeleton, P::Skeleton, "Поставить как главный", "Выбранные кости, тела или соединения встают на место главного из них", "", when::model, |a, _| if a.legacy() { a.put_by_guide([true; 3], true) } else { a.align_objects([true; 3]) }).below(),
    c(M::Skeleton, P::Skeleton, "Поставить как главный: X", "То же, но только по оси X", "", when::model, |a, _| if a.legacy() { a.put_by_guide([true,false,false], true) } else { a.align_objects([true,false,false]) }),
    c(M::Skeleton, P::Skeleton, "Поставить как главный: Y", "То же, но только по оси Y", "", when::model, |a, _| if a.legacy() { a.put_by_guide([false,true,false], true) } else { a.align_objects([false,true,false]) }),
    c(M::Skeleton, P::Skeleton, "Поставить как главный: Z", "То же, но только по оси Z", "", when::model, |a, _| if a.legacy() { a.put_by_guide([false,false,true], true) } else { a.align_objects([false,false,true]) }),

    // ── Морф ──
    c(M::Morphs, P::Morphs, "Объединить, складывая", "Выбранные морфы одного вида становятся одним: смещения складываются", "", when::morphs, |a, _| a.join_morphs(true)),
    c(M::Morphs, P::Morphs, "Объединить, дополняя", "Выбранные морфы одного вида становятся одним: действует первое смещение", "", when::morphs, |a, _| a.join_morphs(false)),
    c(M::Morphs, P::Morphs, "Разделить по выбранным вершинам", "Строки выбранных вершин уходят в отдельный морф", "", |a| when::morphs(a) && when::vertices(a), |a, _| a.on_morph("Разделить морф", combine::split)),
    c(M::Morphs, P::Morphs, "Зеркальная копия", "Морф для другой стороны лица или тела", "", when::morphs, |a, _| a.on_morph("Зеркальная копия морфа", |p, m, _| combine::mirror(p, m, 0.01).map(|r| r.morph))),
    c(M::Morphs, P::Morphs, "Усилить или ослабить…", "Умножить все смещения морфа", "", when::morphs, |a, _| a.ask("Усилить морф", &[("Во сколько раз", 1.5, 0.05)], |a, v| a.scale_morphs(v[0]))),
    c(M::Morphs, P::Morphs, "Собрать в группу", "Групповой морф из выбранных", "", when::morphs, |a, _| a.group_morphs(false)).below(),
    c(M::Morphs, P::Morphs, "Собрать в переключатель", "Флип-морф из выбранных, только PMX 2.1", "", when::morphs, |a, _| a.group_morphs(true)),
    c(M::Morphs, P::Morphs, "Морф из позы", "Костный морф из нынешней ручной позы", "", when::posing, |a, _| a.morph_from_pose()).below(),
    c(M::Morphs, P::Morphs, "Морф из другой модели…", "Вершинный морф из разницы с моделью, у которой те же вершины сдвинуты", "", when::model, |a, _| a.difference_dialog()),
    c(M::Morphs, P::Morphs, "Морфы кадров…", "Анимация листом кадров: по UV-морфу на каждый кадр для выбранных вершин", "", when::loose_vertices, |a, _| if a.legacy() { a.dialogs.frames ^= true } else { a.ask("Морфы кадров", &[("Столбцов", 4.0, 0.05), ("Строк", 4.0, 0.05), ("Кадров", 16.0, 0.05)], |a, v| a.sprite_morphs(v[0], v[1], v[2])) }).switch(|a| a.dialogs.frames),

    // ── Физика ──
    c(M::Physics, P::Physics, "Шар вокруг вершин", "Тело-шар, охватывающее выбранные вершины", "", when::vertices, |a, _| a.body_from_vertices(pmx::BodyShape::Sphere)),
    c(M::Physics, P::Physics, "Коробка вокруг вершин", "Тело-коробка, охватывающее выбранные вершины", "", when::vertices, |a, _| a.body_from_vertices(pmx::BodyShape::Box)),
    c(M::Physics, P::Physics, "Капсула вокруг вершин", "Тело-капсула, охватывающее выбранные вершины", "", when::vertices, |a, _| a.body_from_vertices(pmx::BodyShape::Capsule)),
    c(M::Physics, P::Physics, "Поперечные соединения юбки…", "Соединяет соседние пряди выбранных тел: юбка не расходится лепестками", "", when::bodies, |a, _| a.ask("Поперечные соединения", &[("Размах, °", 10.0, 0.5)], |a, v| a.cross_joints(v[0]))).below(),
    c(M::Physics, P::Physics, "Имена тел по костям", "Каждое тело получает имя своей кости", "", when::model, |a, _| { let n = a.edit("Имена тел по костям", Sections::BODIES, |p| pmx_doc::names::bodies_from_bones(p, pmx_doc::names::Language::Japanese)); a.say(format!("Переименовано: {}", n.unwrap_or(0))); }).below(),
    c(M::Physics, P::Physics, "Имена соединений по телам", "Каждое соединение получает имя своего второго тела", "", when::model, |a, _| { let n = a.edit("Имена соединений по телам", Sections::JOINTS, |p| pmx_doc::names::joints_from_bodies(p, pmx_doc::names::Language::Japanese, true)); a.say(format!("Переименовано: {}", n.unwrap_or(0))); }),
    c(M::Physics, P::Physics, "Сила тяжести…", "Ускорение в мире физики по осям; у MMD — 98 вниз", "", when::always, |a, _| { let [x, y, z] = a.settings.gravity; a.ask("Сила тяжести", &[("X", x, 0.5), ("Y", y, 0.5), ("Z", z, 0.5)], |a, v| a.set_gravity([v[0], v[1], v[2]])); }).below(),

    // ── Поза ──
    c(M::Pose, P::Poses, "Режим позы", "Кости двигают и вращают манипулятором на вкладке «Кости», работают физика и ползунки морфов; сама модель при этом не меняется", "", when::model, |a, _| if a.is_posing() { a.clear_motion() } else { a.enter_pose() }).switch(App::is_posing),
    c(M::Pose, P::Poses, "Вернуть последнюю позу", "Поза, с которой вы в прошлый раз вышли из режима позы", "", App::has_last_pose, |a, _| a.restore_last_pose()),
    c(M::Pose, P::Poses, "Отправить в MMD…", "Модель, позу, движение или камеру — в запущенный MikuMikuDance", "", when::model, |a, _| a.send.shown = true),
    c(M::Pose, P::Poses, "Открыть позу VPD…", "Поза из файла MMD", "", when::model, |a, _| a.open_pose_dialog()),
    c(M::Pose, P::Poses, "Сохранить позу VPD…", "Поза в файл, который читает MMD", "", when::posing, |a, _| a.save_pose_dialog()),
    c(M::Pose, P::Poses, "Отразить позу", "Левая и правая стороны меняются местами", "", when::posing, |a, _| a.mirror_pose(false)).below(),
    c(M::Pose, P::Poses, "Скопировать позу на другую сторону", "Выбранные кости передают свою позу парным", "", |a| a.is_posing() && when::bones(a), |a, _| a.mirror_pose(true)),
    c(M::Pose, P::Poses, "Сбросить позу", "Вернуть на место все кости и морфы", "", when::posing, |a, _| a.reset_pose(true)),
    c(M::Pose, P::Poses, "Записать позу в модель", "Вершины, кости, тела и соединения остаются там, где они сейчас показаны; это становится исходным положением модели", "", when::posing, |a, _| a.bake_pose()).below(),

    // ── Пакетно ──
    c(M::Batch, P::Batch, "Имена…", "Имена целого списка: правка текстом, замена, перевод", "", when::model, |a, _| a.open_names()),
    c(M::Batch, P::Batch, "Авточистка", "Убрать мусор, удаление которого ничего не меняет: тела-дубли, бесполезные соединения, вырожденные грани, вершины без граней, неиспользуемые текстуры, повторы в рамках", "", when::model, |a, _| a.auto_clean()),
    c(M::Batch, P::Batch, "Исправить все замечания", "Помощник исправляет всё, что нашла проверка и что исправляется без человека", "", when::model, |a, _| a.fix_everything()),
    c(M::Batch, P::Batch, "Проверка модели", "Список замечаний к модели", "", when::model, |a, _| if a.legacy() { a.form.check.shown ^= true } else { a.go_to(Tab::Check) }),
    c(M::Batch, P::Batch, "Ограничить цвета материалов", "Цвета вне промежутка 0…1 возвращаются в него", "", when::model, |a, _| a.clamp_colors()),
    c(M::Batch, P::Batch, "Размер модели…", "Увеличить или уменьшить модель целиком: вершины, кости, физику, морфы", "", when::model, |a, _| a.ask("Размер модели", &[("Во сколько раз", 1.0, 0.01)], |a, v| a.resize_model(v[0]))),
    c(M::Batch, P::Batch, "Почистить рамки отображения", "Одна «Root», одна «表情», без повторов и неверных ссылок", "", when::model, |a, _| a.clean_up(CleanUp::Frames)).below(),
    c(M::Batch, P::Batch, "Удалить пустые рамки", "Рамки без костей и морфов", "", when::model, |a, _| a.clean_up(CleanUp::EmptyFrames)),
    c(M::Batch, P::Batch, "Удалить неиспользуемые текстуры", "Пути, на которые не ссылается ни один материал", "", when::model, |a, _| a.clean_up(CleanUp::UnusedTextures)),
    c(M::Batch, P::Batch, "Найти потерянные текстуры", "Если файла по записанному пути нет, найти его по имени в папке модели и исправить путь", "", when::model, |a, _| a.clean_up(CleanUp::LostTextures)),

    // ── Плагины ──
    c(M::Plugins, P::Plugins, "Загрузка внешних плагинов…", "Плагин .dll старого PMX Editor из любой папки", "", when::always, |a, _| a.launcher_shown()),
    c(M::Plugins, P::Plugins, "Плагины старого редактора…", "Папка старого PMX Editor и его плагины .dll", "", when::always, |a, ctx| a.show_bridge(ctx)),
    c(M::Plugins, P::Plugins, "Обновить список", "Перечитать папки с плагинами", "", when::always, |a, _| a.reload_plugins()),
    c(M::Plugins, P::Plugins, "Открыть папку плагинов", "Там лежат готовые плагины и описание, как писать свои", "", when::always, |a, _| a.open_plugin_folder()),
    c(M::Plugins, P::Plugins, "Консоль сценариев…", "Написать и выполнить сценарий, не создавая файла", "F2", when::model, |a, _| a.windows.console = true),

    // ── Вид ──
    c(M::View, P::Uv, "Развёртка UV…", "Окно с текстурными координатами материала поверх его текстуры: точки можно выбирать, двигать, вращать и растягивать", "U", when::model, |a, _| a.open_uv()),
    c(M::View, P::Uv, "Просмотр текстуры…", "Картинка выбранной текстуры или материала крупно", "", when::model, |a, _| if a.legacy() { a.toggle_viewer(Role::Texture) } else { a.view_texture(|m| m.texture) }).switch(|a| a.viewer_shown(Role::Texture)),
    c(M::View, P::Uv, "Просмотр сферы…", "Картинка сферы выбранного материала", "", when::model, |a, _| if a.legacy() { a.toggle_viewer(Role::Sphere) } else { a.view_texture(|m| m.sphere) }).switch(|a| a.viewer_shown(Role::Sphere)),
    c(M::View, P::Uv, "Просмотр toon…", "Картинка toon выбранного материала", "", when::model, |a, _| if a.legacy() { a.toggle_viewer(Role::Toon) } else { a.view_texture(|m| match m.toon { pmx::Toon::Texture(i) => i, _ => pmx::NONE }) }).switch(|a| a.viewer_shown(Role::Toon)),
    c(M::View, P::Core, "Следить за текстурами", "Перечитывать картинки, когда меняются их файлы", "", when::always, |a, _| { a.settings.watch_textures ^= true; a.store_settings(); }).switch(|a| a.settings.watch_textures),
    c(M::View, P::Core, "Измерения", "Размеры выбранного и расстояния между точками", "", when::model, |a, _| a.windows.measure ^= true).switch(|a| a.windows.measure),
    c(M::View, P::Core, "Четыре вида", "Спереди, сбоку, сверху и в перспективе сразу", "F4", when::always, |a, _| { a.quad ^= true; a.frame_sides = !a.legacy(); }).switch(|a| a.quad).below(),
    c(M::View, P::Core, "Без перспективы", "Размеры не зависят от расстояния: удобно выравнивать", "5", when::always, |a, _| { a.toggle_flat(); }).switch(|a| a.camera.is_flat()),
    c(M::View, P::Core, "Спереди", "Повернуть камеру", "1", when::always, |a, _| a.camera.look_from(0.0, 0.0)).below(),
    c(M::View, P::Core, "Сзади", "Повернуть камеру", "2", when::always, |a, _| a.camera.look_from(180.0, 0.0)),
    c(M::View, P::Core, "Справа", "Повернуть камеру", "3", when::always, |a, _| a.camera.look_from(-90.0, 0.0)),
    c(M::View, P::Core, "Слева", "Повернуть камеру", "4", when::always, |a, _| a.camera.look_from(90.0, 0.0)),
    c(M::View, P::Core, "Сверху", "Повернуть камеру", "7", when::always, |a, _| a.camera.look_from(0.0, 89.0)),
    c(M::View, P::Core, "Показать модель целиком", "Камера отходит так, чтобы модель поместилась", "F", when::model, |a, _| a.whole_view()),
    c(M::View, P::Core, "Показать выбранное", "Камера подходит к выбранным вершинам, костям или телам", "G", when::model, |a, _| a.frame_selection()),
    c(M::View, P::Core, "Запомнить вид", "Запомнить, откуда смотрит камера", "", when::always, |a, _| a.view.saved_camera = Some(a.camera)),
    c(M::View, P::Core, "Вернуть вид", "Поставить камеру туда, где её запомнили", "", |a| a.view.saved_camera.is_some(), |a, _| if let Some(camera) = a.view.saved_camera { a.camera = camera }),
    c(M::View, P::Core, "Вращать вокруг модели", "Середина вращения камеры — середина модели", "", when::model, |a, _| a.orbit_around(None)).below(),
    c(M::View, P::Core, "Вращать вокруг вершин", "Середина вращения камеры — выбранные вершины", "", when::vertices, |a, _| a.orbit_around(Some(Tab::Vertices))),
    c(M::View, P::Core, "Вращать вокруг кости", "Середина вращения камеры — выбранные кости", "", when::bones, |a, _| a.orbit_around(Some(Tab::Bones))),
    c(M::View, P::Core, "Вращать вокруг граней", "Середина вращения камеры — выбранные грани", "", when::faces, |a, _| a.orbit_around(Some(Tab::Faces))),
    c(M::View, P::Core, "Как в MMD", "Свет, toon, сферы и контур", "", when::always, |a, _| a.shading = Shading::Mmd).switch(|a| a.shading == Shading::Mmd).below(),
    c(M::View, P::Core, "Без света", "Чистые цвета текстур", "", when::always, |a, _| a.shading = Shading::Unlit).switch(|a| a.shading == Shading::Unlit),
    c(M::View, P::Core, "Нормали цветом", "Видно вывернутые и слипшиеся нормали", "", when::always, |a, _| a.shading = Shading::Normals).switch(|a| a.shading == Shading::Normals),
    c(M::View, P::Core, "Клетка по развёртке", "Видно растяжения и швы", "", when::always, |a, _| a.shading = Shading::Checker).switch(|a| a.shading == Shading::Checker),
    c(M::View, P::Core, "Однотонная поверхность", "Видно форму без текстур", "", when::always, |a, _| a.shading = Shading::Clay).switch(|a| a.shading == Shading::Clay),
    c(M::View, P::Core, "Показывать пол", "Сетка пола и оси", "", when::always, |a, _| a.show_grid ^= true).switch(|a| a.show_grid).below(),
    c(M::View, P::Core, "Показывать кости", "Кости видны на любой вкладке", "", when::always, |a, _| a.show_bones ^= true).switch(|a| a.show_bones),
    c(M::View, P::Core, "Показывать скрытые кости", "Служебные кости, которых не видно в MMD", "", when::always, |a, _| { a.settings.show_mut().hidden_bones ^= true; a.store_settings(); }).switch(|a| a.settings.show().hidden_bones),
    c(M::View, P::Core, "Показывать тела", "Тела видны на любой вкладке", "", when::always, |a, _| a.show_bodies ^= true).switch(|a| a.show_bodies),
    c(M::View, P::Core, "Показывать соединения", "Соединения видны на любой вкладке", "", when::always, |a, _| a.show_joints ^= true).switch(|a| a.show_joints),
    c(M::View, P::Core, "Показывать контур", "Контур материалов, как в MMD", "", when::always, |a, _| a.show_edges ^= true).switch(|a| a.show_edges),
    c(M::View, P::Core, "Показывать вершины", "Точки вершин там, где их выбирают", "", when::always, |a, _| { a.settings.show_mut().points ^= true; a.store_settings(); }).switch(|a| a.settings.show().points),
    c(M::View, P::Core, "Показывать нормали", "Отрезок вдоль нормали каждой вершины", "", when::always, |a, _| { a.toggle_normals(); a.store_settings(); }).switch(|a| a.settings.show().normals),
    c(M::View, P::Core, "Показывать рёбра", "Рёбра граней поверх поверхности", "", when::always, |a, _| { a.toggle_wire(); a.store_settings(); }).switch(|a| a.settings.show().wire || a.settings.show().old.mode == crate::settings::OldMode::SolidWire),
    c(M::View, P::Core, "Показывать тень на полу", "Плоская тень, как в MMD", "", when::always, |a, _| { a.settings.show_mut().ground_shadow ^= true; a.store_settings(); }).switch(|a| a.settings.show().ground_shadow),
    c(M::View, P::Core, "Показывать свою тень", "Модель отбрасывает тень на саму себя", "", when::always, |a, _| { a.settings.show_mut().self_shadow ^= true; a.store_settings(); }).switch(|a| a.settings.show().self_shadow),
    c(M::View, P::Mesh, "Показывать веса цветом", "Поверхность закрашена весом кости, выбранной на вкладке «Вершины»", "", when::model, |a, _| a.vertex_tools.heat ^= true).switch(|a| a.vertex_tools.heat),
    c(M::View, P::Core, "Только лицевая сторона", "Выбирать только вершины, обращённые к камере", "", when::always, |a, _| a.vertex_tools.facing_only ^= true).switch(|a| a.vertex_tools.facing_only),
    c(M::View, P::Core, "Параметры отображения…", "Фон, свет, размеры точек, тени, угол обзора", "", when::always, |a, _| a.dialogs.display ^= true).switch(|a| a.dialogs.display),
    c(M::View, P::Core, "Манипулятор: двигать", "Рукоятки двигают выбранное", "W", when::always, |a, _| a.gizmo.mode = Mode::Move).switch(|a| a.gizmo.mode == Mode::Move).below(),
    c(M::View, P::Core, "Манипулятор: вращать", "Рукоятки вращают выбранное", "E", when::always, |a, _| a.gizmo.mode = Mode::Rotate).switch(|a| a.gizmo.mode == Mode::Rotate),
    c(M::View, P::Core, "Манипулятор: растягивать", "Рукоятки растягивают выбранное", "R", when::always, |a, _| a.gizmo.mode = Mode::Scale).switch(|a| a.gizmo.mode == Mode::Scale),
    c(M::View, P::Core, "Показывать манипулятор", "Рукоятки у выбранного в 3D-виде", "H", when::always, |a, _| a.toggle_handle()).switch(|a| a.view.gizmo),
    c(M::View, P::Core, "Вид как в PMX Editor", "Меню, вкладки, кнопки и клавиши расположены как в старом редакторе", "", when::always, |a, x| a.switch_layout(x)).switch(App::legacy).below(),
    c(M::View, P::Core, "Эффекты (.fx)…", "Эффекты MikuMikuEffect: на материалы и на весь кадр", "", when::always, |a, _| a.show_effects()),
    c(M::View, P::Core, "3D-вид отдельным окном", "Вид модели уходит в своё окно — удобно для двух мониторов", "", when::always, |a, _| a.toggle_view_window()).switch(|a| a.is_view_apart()),
    c(M::View, P::Core, "Только 3D-вид", "Спрятать списки и свойства, чтобы модель была на всё окно", "Ctrl+Space", when::always, |a, _| a.bare ^= true).switch(|a| a.bare),
    c(M::View, P::Core, "Поверх всех окон", "Окно программы не уходит под другие", "", when::always, |a, x| a.toggle_on_top(x)).switch(|a| a.on_top),

    // ── Справка ──
    c(M::Help, P::Core, "Найти команду…", "Все команды с поиском по названию", "Ctrl+P", when::always, |a, _| a.palette.open()),
    c(M::Help, P::Core, "Сочетания клавиш", "Список всех сочетаний", "F1", when::always, |a, _| a.windows.keys = true),
    c(M::Help, P::Core, "Знакомство…", "Расположение, клавиши и где теперь привычные команды", "", when::always, |a, _| a.windows.welcome = true),
    c(M::Help, P::Core, "Проверить обновления…", "Спросить GitHub, не вышла ли новая версия, и поставить её", "", App::can_update, |a, x| a.check_updates(true, x)),
    c(M::Help, P::Core, "Собрать архив для отладки…", "Модель, её текстуры, эффекты и журнал программы — в один файл, чтобы разработчик мог повторить ошибку", "", when::always, |a, x| a.desk.begin(x)),
    c(M::Help, P::Core, "О программе", "Версия и на чём сделано", "", when::always, |a, _| a.windows.about = true),

    // ── Старые меню ──
    c(M::Classic, P::Poses, "Проигрыватель движений: подчинённый", "Движения VMD на копии открытой модели", "", when::model, |a, _| a.show_player(true)),
    c(M::Classic, P::Poses, "Проигрыватель движений: независимый", "Движения VMD; модель можно открыть и другую", "", when::model, |a, _| a.show_player(false)),
    c(M::Classic, P::Core, "3D-окно", "Показать окно с моделью", "", when::always, |a, x| a.switch_view_window(x)).switch(|a| a.legacy() && a.is_view_apart()),
    c(M::Classic, P::Exchange, "Импорт…", "Взять из файла всю модель, только вершины или только развёртку", "", when::model, |a, _| a.import_dialog()),
    c(M::Classic, P::Exchange, "Экспорт…", "Записать модель в X, PMD, OBJ или PMX другого размера", "", when::model, |a, _| a.port_export_dialog()),
    c(M::Classic, P::Exchange, "Копировать модель в CSV", "Вся модель текстом CSV — в буфер обмена", "", when::model, |a, x| a.copy_model_csv(x)),
    c(M::Classic, P::Exchange, "Вставить модель из CSV", "Строки CSV из буфера обмена — во все списки модели: одноимённые объекты заменяются, новые встают в конец", "", when::model, |a, x| a.classic.ask_model(x)),
    c(M::Classic, P::Core, "Версия файла: автовыбор", "При записи ставить наименьшую подходящую версию", "", App::legacy, |a, _| a.auto_version()).switch(|a| a.settings.habits.fits_version),
    c(M::Classic, P::Core, "Версия файла 2.0", "Записывать модель как PMX 2.0", "", when::model, |a, _| a.set_version(2.0)).switch(|a| a.version_chosen(false)),
    c(M::Classic, P::Core, "Версия файла 2.1", "Записывать модель как PMX 2.1: мягкие тела и QDEF; MMD такие файлы не открывает", "", when::model, |a, _| a.set_version(2.1)).switch(|a| a.version_chosen(true)),
    c(M::Classic, P::Core, "Архив…", "Копии модели, отложенные за этот запуск программы", "", when::model, |a, _| a.show_archive()),
    c(M::Classic, P::Core, "Отложить в архив", "Запомнить модель такой, какая она сейчас", "", when::model, |a, _| { a.archive_push(); a.say(t!("Копия модели отложена в архив")); }),
    c(M::Classic, P::Core, "Стереть историю изменений…", "Освободить память: отменить уже сделанное будет нельзя", "", when::model, |a, x| if a.legacy() { a.ask_edit(super::asks::Ask::ClearUndo, x) } else { a.classic.clearing = true }),
    c(M::Classic, P::Core, "Обновить списки", "Перечитать картинки текстур и показать выбранную строку", "", when::model, |a, _| { a.reload_textures(); a.filter.clear(); a.reveal = true; }),
    c(M::Classic, P::Core, "Вернуться после перехода", "Назад к объекту, от которого ушли двойным щелчком по имени", "", |a| a.legacy() || a.can_jump_back(), |a, _| a.jump_back()),
    c(M::Classic, P::Mesh, "Неверные SDEF в BDEF2", "Вершины SDEF без одной из костей получают обычную привязку", "", when::model, |a, _| { let n = a.edit("Неверные SDEF в BDEF2", Sections::VERTICES, pmx_doc::ops::batch::bad_sdef_to_bdef2); a.say(t!("Исправлено вершин: {}", n.unwrap_or(0))); }),
    c(M::Classic, P::Core, "Объединить все материалы", "Вся модель становится одним материалом со свойствами первого", "", when::model, |a, _| a.merge_all_materials()),
    c(M::Classic, P::Core, "Выбрать видимые материалы", "Выбрать в списке материалы, не скрытые маской", "", when::model, |a, _| a.choose_shown_materials()),
    c(M::Classic, P::Skeleton, "Скрыть концевые кости", "Кости «…先» становятся невидимыми и никуда не ведут", "", when::model, |a, _| a.all_bones("Скрыть концевые кости", classic::hide_tips)),
    c(M::Classic, P::Skeleton, "Смещения в концевые кости", "Костям, чей хвост задан смещением, возвращаются концевые кости «…先»", "", when::model, |a, _| a.all_bones("Смещения в концевые кости", |p| classic::offsets_to_tips(p, "先"))),
    c(M::Classic, P::Core, "Скопировать место", "Середина выбранного — в память и в буфер обмена", "", when::model, |a, x| a.copy_place(x)),
    c(M::Classic, P::Core, "Поставить в скопированное место", "Всё выбранное в 3D-виде встаёт в эту точку", "", when::model, |a, x| a.put_at_copied(x, [true; 3])),
    c(M::Classic, P::Core, "Поставить в скопированное место: X", "Всё выбранное в 3D-виде встаёт в эту точку", "", when::model, |a, x| a.put_at_copied(x, [true, false, false])),
    c(M::Classic, P::Core, "Поставить в скопированное место: Y", "Всё выбранное в 3D-виде встаёт в эту точку", "", when::model, |a, x| a.put_at_copied(x, [false, true, false])),
    c(M::Classic, P::Core, "Поставить в скопированное место: Z", "Всё выбранное в 3D-виде встаёт в эту точку", "", when::model, |a, x| a.put_at_copied(x, [false, false, true])),
    c(M::Classic, P::Core, "Поставить на позицию помощника", "Всё выбранное в 3D-виде встаёт на позицию из «Помощника выделения»", "", |a| a.legacy() && when::model(a), |a, _| a.put_by_guide([true; 3], false)),
    c(M::Classic, P::Core, "Поставить на позицию помощника: X", "Всё выбранное в 3D-виде встаёт на позицию из «Помощника выделения»", "", |a| a.legacy() && when::model(a), |a, _| a.put_by_guide([true, false, false], false)),
    c(M::Classic, P::Core, "Поставить на позицию помощника: Y", "Всё выбранное в 3D-виде встаёт на позицию из «Помощника выделения»", "", |a| a.legacy() && when::model(a), |a, _| a.put_by_guide([false, true, false], false)),
    c(M::Classic, P::Core, "Поставить на позицию помощника: Z", "Всё выбранное в 3D-виде встаёт на позицию из «Помощника выделения»", "", |a| a.legacy() && when::model(a), |a, _| a.put_by_guide([false, false, true], false)),
    c(M::Classic, P::Core, "Поставить в место из буфера", "Три числа из буфера обмена — место для выбранного", "", when::model, |a, x| a.put_at_clipboard(x)),
    c(M::Classic, P::Core, "Оставить самое близкое", "Из выбранного остаётся только ближайшее к камере", "", when::model, |a, _| a.keep_nearest(true)),
    c(M::Classic, P::Core, "Оставить ближние к камере", "Из выбранного остаётся ближняя к камере половина", "", when::model, |a, _| a.keep_nearest(false)),
    c(M::Classic, P::Mesh, "Вершины без контура", "Толщина контура выбранных вершин — 0", "", when::vertices, |a, _| a.set_edges(0.0)),
    c(M::Classic, P::Mesh, "Обычный контур вершин", "Толщина контура выбранных вершин — 1", "", when::vertices, |a, _| a.set_edges(1.0)),
    c(M::Classic, P::Mesh, "Показать необычный контур", "На виду остаются вершины, у которых толщина контура не 1", "", when::model, |a, _| a.mask_plain_edges()),
    c(M::Classic, P::Poses, "Трансформации", "Второе 3D-окно: поза, движения и физика на копии модели", "", when::model, |a, _| a.toggle_transform()).switch(App::is_transforming),
    c(M::Classic, P::Mesh, "Редактировать анкер…", "Объёмы у костей, по которым вершинам раздают веса", "", when::model, |a, _| a.anchors.shown ^= true).switch(|a| a.anchors.shown),
    c(M::Classic, P::Core, "Дополнительное окно", "Ещё один 3D-вид той же модели: свои камера, показ и выбор", "", when::model, |a, _| a.toggle_second()).switch(App::is_second_shown),
    c(M::Classic, P::Core, "Закрыть добавочные виды", "Убрать «Дополнительное окно» и «Трансформации» и освободить память", "", when::always, |a, _| a.close_views()),
    c(M::Classic, P::Core, "Показывать панели", "Полосы кнопок над 3D-видом и под ним", "", when::always, |a, _| { a.settings.show_view_tools ^= true; a.store_settings(); }).switch(|a| a.settings.show_view_tools),
    c(M::Classic, P::Skeleton, "Удерживать выбор костей", "Щелчок мимо костей не снимает их выбора", "", when::always, |a, _| a.old.keep_bones ^= true).switch(|a| a.old.keep_bones),
    c(M::Classic, P::Core, "Удалить объекты", "Выбранные в 3D-виде кости, тела, соединения и анкеры", "", when::model, |a, x| a.delete_objects(x)),
    c(M::Classic, P::Mesh, "Вершины выбранных граней", "Выбрать вершины, на которых держатся выбранные грани", "", when::model, |a, _| a.choose_corners()),
    c(M::Classic, P::Mesh, "Соседние грани", "Выбор граней растекается по общим рёбрам на весь кусок сетки", "", when::model, |a, _| a.spread_faces()),
    c(M::Classic, P::Core, "Отразить модель", "Поменять у модели левое и правое вместе с именами костей, тел и соединений", "", when::model, |a, x| a.reflect_model(x)),
    c(M::Classic, P::Skeleton, "Отразить кости на другую сторону", "Парные кости встают зеркально выбранным", "", when::bones, |a, _| a.reflect_bones()),
    c(M::Classic, P::Skeleton, "Создать IK из выбранных костей", "Выбранная кость IK получает целью ближайшую из выбранных, остальные становятся звеньями", "", when::bones, |a, x| a.gather_ik(x)),
    c(M::Classic, P::Poses, "Регулятор поз…", "Две позы и ползунки между ними", "", when::model, |a, _| a.dialogs.poses ^= true).switch(|a| a.dialogs.poses),
    c(M::Classic, P::Morphs, "Открыть редактор морфа", "Окно правки выбранного морфа", "", when::morphs, |a, _| a.edit_morph()),
    c(M::Classic, P::Morphs, "Собрать морф правкой…", "Новый морф вершин или UV — разница между тем, что вышло, и тем, что было", "", when::model, |a, _| a.sculpt_morph(None)),
    c(M::Classic, P::Morphs, "Регулятор морфа…", "Ползунки всех морфов по панелям", "", when::model, |a, _| a.dialogs.morphs ^= true).switch(|a| a.dialogs.morphs),
    c(M::Classic, P::Uv, "UV-декаль", "Выбранные вершины ложатся на заданную область текстуры так, как их видит камера", "", when::vertices, |a, x| a.confirm(t!("Наложить UV-декаль на выбранное по заданному диапазону?"), x, |a, _| a.decal())),
    c(M::Classic, P::Uv, "Область декали…", "Часть текстуры, на которую ложится UV-декаль", "", when::always, |a, _| a.ask_decal()),
    c(M::Classic, P::Uv, "Картинка из кадров…", "Сложить до шестнадцати картинок в одну сеткой 2×2 или 4×4", "", when::always, |a, _| a.ask_joined_picture()),
    c(M::Classic, P::Uv, "Скопировать UV между наборами…", "Перенести развёртку выбранных вершин в дополнительный набор или обратно", "", when::vertices, |a, _| a.ask_copy_uv()),
    c(M::Classic, P::Mesh, "Усечь в новый материал", "Выбранные грани собираются в один новый материал", "", when::faces, |a, x| a.confirm(t!("Удаление выбранных граней на новый материал?"), x, |a, _| a.truncate_faces(false))),
    c(M::Classic, P::Mesh, "Усечь, оторвав вершины", "То же, но у вынесенных граней свои вершины", "", when::faces, |a, x| a.confirm(t!("Отделение полигонов (и вершин) в новый материал. Продолжить?"), x, |a, _| a.truncate_faces(true))),
    c(M::Classic, P::Mesh, "Удалить повторы среди выбранных", "Из выбранных граней на одних и тех же вершинах остаётся одна", "", when::faces, |a, x| a.confirm(t!("Удалить повторяющиеся грани?"), x, |a, _| a.remove_repeated(false))),
    c(M::Classic, P::Mesh, "Удалить повторы в одном материале", "То же, но сравниваются только грани одного материала", "", when::faces, |a, x| a.confirm(t!("Удалить повторяющиеся грани в пределах материала?"), x, |a, _| a.remove_repeated(true))),
    c(M::Classic, P::Mesh, "Нормали по граням", "Каждая вершина выбранных граней смотрит туда же, куда её грань", "", when::faces, |a, x| a.confirm(t!("Направить нормали выбранных граней по самим граням?"), x, |a, _| a.flatten_normals())),
    c(M::Classic, P::Mesh, "Общая нормаль", "Все выбранные вершины получают одну, среднюю нормаль", "", when::vertices, |a, _| a.one_normal()),
    c(M::Classic, P::Physics, "Тела на костях", "По телу на каждую выбранную кость; тело следует за костью", "", when::bones, |a, x| a.confirm(t!("Создать каркасы, следующие за выбранными костями?"), x, |a, _| a.build_on_bones(OnBones::Bodies(pmx::BodyMode::Static)))),
    c(M::Classic, P::Physics, "Динамические тела на костях", "По телу на каждую выбранную кость; тело движет физика", "", when::bones, |a, x| a.confirm(t!("Создать на выбранных костях каркасы с физикой?"), x, |a, _| a.build_on_bones(OnBones::Bodies(pmx::BodyMode::Dynamic)))),
    c(M::Classic, P::Physics, "Соединения на костях", "Соединения между телами выбранных костей и их родителей", "", when::bones, |a, x| a.confirm(t!("Создать привязки на выбранных костях?"), x, |a, _| a.build_on_bones(OnBones::Joints))),
    c(M::Classic, P::Physics, "Тела и соединения на костях", "Готовая цепочка физики по выбранным костям", "", when::bones, |a, x| a.confirm(t!("Создать на выбранных костях каркасы и связать их привязками?"), x, |a, _| a.build_on_bones(OnBones::Chain))),
    c(M::Classic, P::Skeleton, "Скопировать направление кости", "Направление от кости к её хвосту — тремя числами в буфер обмена", "", |a| if a.legacy() { when::model(a) } else { when::bones(a) }, |a, x| a.copy_direction(x)),
    c(M::Classic, P::Mesh, "Сбросить все веса", "Все вершины модели целиком переходят на кость 0", "", when::model, |a, x| a.confirm(t!("Сбросить веса всех вершин?"), x, |a, _| { let all = a.document().map_or(0, |d| d.pmx().vertices.len()); a.edit("Сбросить все веса", Sections::VERTICES, |p| classic::reset_weights(p, &(0..all).collect::<Vec<_>>())); })),
    c(M::Classic, P::Mesh, "Сбросить веса выбранных", "Выбранные вершины целиком переходят на кость 0", "", when::vertices, |a, x| a.confirm(t!("Сбросить веса выбранных вершин?"), x, |a, _| a.on_vertices("Сбросить веса выбранных", Sections::VERTICES, classic::reset_weights))),
    c(M::Classic, P::Mesh, "Выровнять вес кости", "Вес главной из выбранных костей у выбранных вершин становится одинаковым", "", when::vertices, |a, x| a.level_weight(true, x)),
    c(M::Classic, P::Mesh, "Приблизить вес кости к среднему", "То же, но не до конца: насколько — задаёт сила сглаживания", "", when::vertices, |a, x| a.level_weight(false, x)),
    c(M::Classic, P::Mesh, "Сила сглаживания веса…", "Насколько вес приближается к среднему за один раз", "", when::always, |a, _| if a.legacy() { a.ask_smoothing() } else { a.ask_leveling() }),
    c(M::Classic, P::Mesh, "Привязать к ближайшей кости", "Каждая выбранная вершина целиком переходит на кость, начало которой ближе", "", when::vertices, |a, _| a.bind_nearest(false)),
    c(M::Classic, P::Mesh, "Привязать к ближайшей кости по оси", "То же, но расстояние считается до всей кости, а не до её начала", "", when::vertices, |a, _| a.bind_nearest(true)),
    c(M::Classic, P::Core, "Границы видов на место", "Четыре вида снова одного размера", "", when::always, |a, _| a.old.cross = egui::vec2(0.5, 0.5)),
    c(M::Classic, P::Mesh, "Выбрать грани вершин", "Грани, у которых выбраны все вершины", "", when::loose_vertices, |a, _| a.faces_of_vertices()),
    c(M::Classic, P::Core, "Рисовать эффекты", "Показывать модель с назначенными эффектами", "", when::always, |a, _| a.toggle_effects()).switch(|a| a.effects_on()),
    c(M::Classic, P::Core, "Обновить эффекты", "Прочитать файлы эффектов заново", "", when::always, |a, _| a.reload_effects()),
    c(M::Classic, P::Core, "Закрыть дополнительные окна", "Убрать все вспомогательные окна", "", when::always, |a, _| a.close_windows()),
];

/// Действия команд, которым мало одной строки.
impl App {
    pub(super) fn say(&mut self, message: impl Into<String>) {
        self.notice = Some((message.into(), Instant::now()));
    }

    /// Правка модели одним шагом истории.
    pub(super) fn edit<R>(&mut self, label: &str, sections: Sections, apply: impl FnOnce(&mut Pmx) -> R) -> Option<R> {
        Some(self.model.as_mut()?.doc.edit(label, sections, apply))
    }

    /// Работает ли часть программы, к которой относится команда.
    pub(super) fn offers(&self, command: &Command) -> bool {
        self.legacy() || command.module == Module::Core || self.settings.has(command.module)
    }

    /// Выполнить команду по названию — то же, что пункт меню. Возвращает `false`, если её нет или она недоступна.
    pub fn run_command(&mut self, title: &str, ctx: &egui::Context) -> bool {
        let Some(command) = COMMANDS.iter().find(|c| c.title == title && self.offers(c) && (c.ready)(self)) else { return false };
        sabi_ui::crash::note(format!("команда {}", command.title));
        (command.run)(self, ctx);
        true
    }

    /// Включён ли переключатель с этим названием.
    pub fn is_command_on(&self, title: &str) -> bool {
        COMMANDS.iter().find(|c| c.title == title).and_then(|c| c.on).is_some_and(|on| on(self))
    }

    pub(super) fn choose_vertices(&mut self, pick: impl FnOnce(&OpenModel) -> Vec<usize>) {
        if let Some(model) = &mut self.model {
            let picked = pick(model);
            self.notice = Some((t!("Выбрано вершин: {}", picked.len()), Instant::now()));
            model.remember_selection();
            model.select_vertices(picked, SelectMode::Replace);
            self.show_vertices();
        }
    }

    fn choose_bones(&mut self, pick: impl FnOnce(&OpenModel) -> Vec<usize>) {
        if let Some(model) = &mut self.model {
            let picked = pick(model);
            self.notice = Some((t!("Выбрано костей: {}", picked.len()), Instant::now()));
            model.selection.bone.set_many(picked, None);
            self.show_made(Tab::Bones);
        }
    }

    /// Показать, что получилось. Прежний вид ни списка, ни кнопок для этого не переключает.
    fn show_made(&mut self, tab: Tab) {
        if !self.legacy() {
            self.go_to(tab);
        }
    }

    /// Сделать вершины видимыми и доступными мыши, если это не так.
    fn show_vertices(&mut self) {
        if self.legacy() {
            if !self.kind_on(Tab::Vertices) && !self.kind_on(Tab::Faces) {
                self.show_kind(Tab::Vertices);
            }
        } else if !matches!(self.tab, Tab::Vertices | Tab::Faces) {
            self.tab = Tab::Vertices;
        }
    }

    /// Чем сейчас занят человек: в виде Legacy список и 3D-вид живут отдельно.
    pub(super) fn focus_tab(&self) -> Tab {
        if self.legacy() && self.view_focus { self.view_tab() } else { self.tab }
    }

    /// Команды выбора относятся к вершинам, а не к строкам списка.
    fn on_mesh(&self) -> bool {
        if self.legacy() && self.view_focus { self.picks_vertices() } else { matches!(self.tab, Tab::Vertices | Tab::Faces) }
    }

    pub(super) fn go_to(&mut self, tab: Tab) {
        self.tab = tab;
        self.show_kind(tab);
        self.filter.clear();
        self.reveal = true;
    }

    fn choose_all(&mut self) {
        if self.legacy() && self.view_focus {
            return self.choose_everything();
        }
        if self.on_mesh() {
            self.choose_vertices(|m| (0..m.vertex_selection.len()).collect());
        } else {
            self.select_all = true;
        }
    }

    fn choose_none(&mut self) {
        if self.knife.on {
            self.stop_knife();
            return;
        }
        let list = if self.on_mesh() { None } else { self.tab.list() };
        let Some(model) = &mut self.model else { return };
        model.remember_selection();
        match list {
            Some(list) => model.selection.of(list).set(None),
            None => model.select_vertices([], SelectMode::Replace),
        }
    }

    /// Правка выбранных вершин.
    pub(super) fn on_vertices(&mut self, label: &str, sections: Sections, apply: impl FnOnce(&mut Pmx, &[usize])) {
        let chosen = self.selected_vertices();
        self.edit(label, sections, |p| apply(p, &chosen));
    }

    /// Правка выбранных граней (все три вершины выбраны). Выбор остаётся на тех же и на новых вершинах граней.
    pub(super) fn on_faces(&mut self, label: &str, apply: impl FnOnce(&mut Pmx, &[usize])) {
        let Some(model) = &mut self.model else { return };
        let faces = model.chosen_faces();
        if faces.is_empty() {
            self.say(t!("Выберите грани: щелчком на вкладке «Грани» или рамкой по вершинам"));
            return;
        }
        let kept = model.selected_vertices();
        let before = model.doc.pmx().vertices.len();
        let sections = Sections::VERTICES | Sections::FACES | Sections::MATERIALS | Sections::MORPHS;
        model.doc.edit(label, sections, |p| apply(p, &faces));
        model.reconcile();
        let after = model.doc.pmx().vertices.len();
        model.select_vertices(kept.into_iter().chain(before..after), SelectMode::Replace);
        self.say(t!("Граней: {}, новых вершин: {}", faces.len(), after - before));
    }

    fn extrude(&mut self, distance: f32) {
        let mut cap = Vec::new();
        self.on_faces("Выдавить грани", |p, f| cap = shape::extrude(p, f, distance));
        if let Some(model) = &mut self.model
            && !cap.is_empty()
        {
            model.select_vertices(cap, SelectMode::Replace);
        }
    }

    fn align(&mut self, axes: [bool; 3]) {
        self.on_vertices("Выровнять вершины", Sections::VERTICES, |p, v| shape::align(p, v, axes, None));
    }

    pub(super) fn toggle_knife(&mut self) {
        if self.knife.on {
            return self.stop_knife();
        }
        self.switch_builder(false);
        self.switch_weigher(false);
        (self.knife.on, self.knife.from) = (true, None);
        if !self.legacy() {
            return self.show_vertices();
        }
        // Пока режут, инструмент — рамка, а ручки нет.
        self.knife.before = Some((self.view.tool, self.view.gizmo));
        (self.view.tool, self.view.gizmo) = (SelectTool::Rect, false);
        self.old.handle.at = None;
    }

    /// Убрать нож; прежний вид возвращает инструмент и кнопку ручки. Сама ручка появится со следующим выбором.
    pub(super) fn stop_knife(&mut self) {
        (self.knife.on, self.knife.from) = (false, None);
        if let Some((tool, handle)) = self.knife.before.take() {
            (self.view.tool, self.view.gizmo) = (tool, handle);
        }
    }

    fn toggle_brush(&mut self) {
        if self.legacy() {
            return self.toggle_old_brush();
        }
        self.vertex_tools.brush ^= true;
        if self.vertex_tools.brush {
            self.brush_bone();
            self.go_to(Tab::Vertices);
        }
    }

    /// Поставить выбранные объекты на место главного по отмеченным осям.
    fn align_objects(&mut self, axes: [bool; 3]) {
        fn put(target: [f32; 3], axes: [bool; 3], position: &mut [f32; 3]) {
            (0..3).filter(|k| axes[*k]).for_each(|k| position[k] = target[k]);
        }
        let Some(list) = self.view_tab().list().or(self.tab.list()) else { return };
        let Some(model) = &mut self.model else { return };
        let picked = model.selection.get(list);
        let (Some(main), all) = (picked.primary(), picked.all()) else { return };
        let label = "Поставить как главный";
        match list {
            List::Bones => model.doc.edit(label, Sections::BONES, |p| {
                let target = p.bones[main].position;
                all.iter().for_each(|i| put(target, axes, &mut p.bones[*i].position));
            }),
            List::Bodies => model.doc.edit(label, Sections::BODIES, |p| {
                let target = p.rigid_bodies[main].position;
                all.iter().for_each(|i| put(target, axes, &mut p.rigid_bodies[*i].position));
            }),
            List::Joints => model.doc.edit(label, Sections::JOINTS, |p| {
                let target = p.joints[main].position;
                all.iter().for_each(|i| put(target, axes, &mut p.joints[*i].position));
            }),
            _ => self.say(t!("Выберите несколько костей, тел или соединений")),
        }
    }

    fn clamp_colors(&mut self) {
        let count = self.edit("Ограничить цвета материалов", Sections::MATERIALS, |p| {
            let fix = |colors: &mut [f32]| {
                let bad = colors.iter().any(|v| !(0.0..=1.0).contains(v));
                colors.iter_mut().for_each(|v| *v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 1.0 });
                bad
            };
            p.materials
                .iter_mut()
                .map(|m| fix(&mut m.diffuse) | fix(&mut m.ambient) | fix(&mut m.specular) | fix(&mut m.edge_color))
                .filter(|bad| *bad)
                .count()
        });
        self.say(t!("Изменено материалов: {}", count.unwrap_or(0)));
    }

    /// Половина модели. Прежний вид берёт только вершины на виду, а стоящие на оси относит к левой.
    fn choose_half(&mut self, right: bool) {
        if !self.legacy() {
            return self.choose_vertices(|m| shape::half(m.doc.pmx(), right));
        }
        let shown = self.old_visible_vertices();
        let Some(model) = &mut self.model else { return };
        let side = model.doc.pmx().vertices.iter().zip(shown).enumerate();
        let picked: Vec<usize> = side.filter(|(_, (v, shown))| *shown && (v.position[0] < 0.0) == right).map(|(i, _)| i).collect();
        model.select_vertices(picked, SelectMode::Replace);
    }

    /// Выбрать грани, у которых выбраны все вершины.
    fn faces_of_vertices(&mut self) {
        if let Some(model) = &mut self.model {
            let faces = mesh::selected_triangles(model.doc.pmx(), &model.vertex_selection);
            model.choose_faces(faces);
        }
    }

    /// Середина вращения камеры: выбранное или вся модель.
    fn orbit_around(&mut self, kind: Option<Tab>) {
        if self.legacy() {
            return self.old_turn_about(kind);
        }
        let Some(model) = &self.model else { return };
        let p = model.doc.pmx();
        let points: Vec<Vec3> = match kind {
            None => p.vertices.iter().map(|v| v.position.into()).collect(),
            Some(Tab::Bones) => model.selection.bone.all().into_iter().map(|i| p.bones[i].position.into()).collect(),
            Some(Tab::Faces) => {
                let faces = model.chosen_faces();
                mesh::triangle_vertices(p, &faces).into_iter().map(|v| p.vertices[v].position.into()).collect()
            }
            Some(_) => model.selected_vertices().into_iter().map(|v| p.vertices[v].position.into()).collect(),
        };
        let (low, high) = points.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(l, h), p| (l.min(*p), h.max(*p)));
        if low.is_finite() {
            self.camera.target = (low + high) * 0.5;
        }
    }

    pub(super) fn switch_layout(&mut self, ctx: &egui::Context) {
        use crate::settings::Layout;
        let layout = if self.legacy() { Layout::New } else { Layout::Legacy };
        // Старый редактор без модели не бывает: он открывается с пустой.
        if layout == Layout::Legacy && self.model.is_none() && self.loading.is_none() {
            self.new_model();
        }
        self.change_settings(Settings { layout, ..self.settings.clone() }, ctx);
    }

    fn toggle_on_top(&mut self, ctx: &egui::Context) {
        self.on_top ^= true;
        let level = if self.on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
    }

    pub(super) fn open_copy(&mut self, model: Option<PathBuf>) {
        let started = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args(model).spawn());
        if let Err(e) = started {
            self.error = Some(t!("второе окно не открылось: {}", e));
        }
    }

    /// Разрезать плоскостью выбранные грани, а без выбора — все видимые.
    pub(super) fn cut_by(&mut self, origin: Vec3, normal: Vec3) {
        self.cut_where(origin, normal, |_| true);
    }

    pub(super) fn cut_where(&mut self, origin: Vec3, normal: Vec3, near: impl Fn([[f32; 3]; 3]) -> bool) {
        let Some(model) = &mut self.model else { return };
        let pmx = model.doc.pmx();
        let mut faces = model.chosen_faces();
        if faces.is_empty() {
            let hidden = |m: Option<usize>| m.is_some_and(|m| model.hidden.get(m).copied().unwrap_or(false));
            let masked = model.masked_faces();
            let shown = |n: usize| !masked.get(n).copied().unwrap_or(false);
            faces = mesh::triangles(pmx).iter().enumerate().filter(|(n, t)| !hidden(t.material) && shown(*n)).map(|(n, _)| n).collect();
        }
        let all = mesh::triangles(pmx);
        let corner = |v: u32| pmx.vertices.get(v as usize).map_or([0.0; 3], |v| v.position);
        faces.retain(|n| near(std::array::from_fn(|k| corner(pmx.faces[all[*n].start + k]))));
        let sections = Sections::VERTICES | Sections::FACES | Sections::MATERIALS | Sections::MORPHS;
        let made = model.doc.edit("Разрезать сетку", sections, |p| shape::cut(p, &faces, origin, normal));
        model.reconcile();
        let count = made.len();
        model.select_vertices(made, SelectMode::Replace);
        self.say(if count == 0 {
            t!("Под линией нет граней").to_owned()
        } else {
            t!("Разрезано, новых вершин: {}", count)
        });
    }

    /// В прежнем виде новая кость — точная копия исходной.
    fn bone_copies(&self) -> bones::Copies {
        if self.legacy() { bones::Copies::Whole } else { bones::Copies::Plain }
    }

    fn duplicate_bones(&mut self, above: bool) {
        let copies = self.bone_copies();
        self.on_bones("Дублировать кости", |p, b| bones::duplicate(p, b, above, copies));
    }

    fn operation_bones(&mut self) {
        let copies = self.bone_copies();
        self.on_bones("Операционные кости", |p, b| bones::operation(p, b, copies));
    }

    /// Правка выбранных костей; возвращённые кости становятся выбранными. В прежнем виде выбор остаётся, каким был.
    pub(super) fn on_bones(&mut self, label: &str, apply: impl FnOnce(&mut Pmx, &[usize]) -> Vec<usize>) {
        let Some(model) = &mut self.model else { return };
        // Порядок важен цепочке: от первой выбранной к последней.
        let chosen = model.selection.bone.all();
        let made = model.doc.edit(label, bones::SECTIONS, |p| apply(p, &chosen));
        self.say(if made.is_empty() {
            t!("С этими костями сделать нечего").to_owned()
        } else {
            t!("Костей: {}", made.len())
        });
        if self.legacy() || made.is_empty() {
            return;
        }
        if let Some(model) = &mut self.model {
            model.selection.bone.set_many(made, None);
            self.go_to(Tab::Bones);
        }
    }

    /// Новая кость прежнего вида стоит сама по себе и выбранной не становится.
    fn bone_from_vertices(&mut self, bind: bool) {
        let (chosen, legacy) = (self.selected_vertices(), self.legacy());
        let Some(model) = &mut self.model else { return };
        let parent = model.selection.bone.primary().or(Some(0)).filter(|_| !legacy);
        let made = model.doc.edit("Кость по вершинам", bones::SECTIONS, |p| {
            let name = build::fresh(t!("Новая кость"), p.bones.iter().map(|b| b.name.as_str()));
            let made = bones::bone_at_vertices(p, &chosen, parent, bind)?;
            if legacy {
                (p.bones[made].name, p.bones[made].tail_offset) = (name, [0.0; 3]);
            }
            Some(made)
        });
        if !legacy {
            model.selection.bone.set(made);
            self.go_to(Tab::Bones);
        }
    }

    fn body_from_vertices(&mut self, shape: pmx::BodyShape) {
        let (chosen, legacy) = (self.selected_vertices(), self.legacy());
        let Some(model) = &mut self.model else { return };
        let made = model.doc.edit("Тело по вершинам", Sections::BODIES, |p| {
            if !legacy || shape == pmx::BodyShape::Capsule {
                return bones::body_around_vertices(p, &chosen, shape);
            }
            let name = build::fresh(t!("Новый каркас"), p.rigid_bodies.iter().map(|b| b.name.as_str()));
            let made = classic::body_around(p, &chosen, shape)?;
            p.rigid_bodies[made].name = name;
            Some(made)
        });
        if !legacy {
            model.selection.body.set(made);
            self.go_to(Tab::Bodies);
        }
    }

    fn mirror_objects(&mut self) {
        let tab = self.focus_tab();
        let Some(model) = &mut self.model else { return };
        let (b, r, j) = (model.selection.bone.all(), model.selection.body.all(), model.selection.joint.all());
        // Берётся только то, чья вкладка открыта; с других вкладок — кости.
        let (b, r, j) = match tab {
            Tab::Bodies => (Vec::new(), r, Vec::new()),
            Tab::Joints => (Vec::new(), Vec::new(), j),
            _ => (b, Vec::new(), Vec::new()),
        };
        let done = model.doc.edit("Зеркальная пара", bones::MIRROR_SECTIONS, |p| bones::mirror(p, &b, &r, &j));
        self.say(t!("Создано: {}, поставлено на место: {}", done.created, done.updated));
    }

    fn cross_joints(&mut self, swing: f32) {
        let Some(model) = &mut self.model else { return };
        let chosen = model.selection.body.all();
        let made =
            model.doc.edit("Поперечные соединения", Sections::JOINTS, |p| bones::cross_joints(p, &chosen, swing));
        self.say(if made.is_empty() {
            t!("Соединять нечего: выберите тела хотя бы двух соседних прядей").to_owned()
        } else {
            t!("Создано соединений: {}", made.len())
        });
        if let Some(model) = &mut self.model
            && !made.is_empty()
        {
            model.selection.joint.set_many(made, None);
            self.go_to(Tab::Joints);
        }
    }

    fn join_morphs(&mut self, sum: bool) {
        let legacy = self.legacy();
        let Some(model) = &mut self.model else { return };
        let chosen = model.selection.morph.all();
        let joined = model.doc.edit("Объединить морфы", List::Morphs.sections(), |p| combine::join(p, &chosen, sum));
        if legacy && joined == 0 {
            return;
        }
        model.reconcile();
        // Старый редактор ничего не сообщает и снимает выбор.
        model.selection.morph.set(chosen.first().copied().filter(|_| !legacy));
        if !legacy {
            self.say(t!("Присоединено морфов: {}", joined));
        }
    }

    /// Действие над главным из выбранных морфов; получившийся морф становится выбранным.
    fn on_morph(&mut self, label: &str, apply: impl FnOnce(&mut Pmx, usize, &[usize]) -> Option<usize>) {
        let vertices = self.selected_vertices();
        let Some(model) = &mut self.model else { return };
        let Some(morph) = model.selection.morph.primary() else { return };
        let made = model.doc.edit(label, List::Morphs.sections(), |p| apply(p, morph, &vertices));
        model.reconcile();
        match made {
            Some(made) => {
                model.selection.morph.set(Some(made));
                self.go_to(Tab::Morphs);
            }
            None => self.say(t!("С этим морфом так сделать нельзя")),
        }
    }

    fn scale_morphs(&mut self, factor: f32) {
        let Some(model) = &mut self.model else { return };
        let chosen = model.selection.morph.all();
        let count = model
            .doc
            .edit("Усилить морф", Sections::MORPHS, |p| chosen.iter().filter(|m| combine::scale(p, **m, factor)).count());
        self.say(t!("Изменено морфов: {}", count));
    }

    fn group_morphs(&mut self, flip: bool) {
        let legacy = self.legacy();
        let Some(model) = &mut self.model else { return };
        let chosen = model.selection.morph.all();
        let made = model.doc.edit("Собрать морфы", List::Morphs.sections(), |p| match legacy {
            true => ops::classic::group_morphs(p, &chosen, flip, t!("Новый морф")),
            false => combine::group(p, &chosen, flip),
        });
        if legacy && made.is_none() {
            return;
        }
        model.reconcile();
        model.selection.morph.set(made);
        self.go_to(Tab::Morphs);
    }

    fn resize_model(&mut self, factor: f32) {
        let legacy = self.legacy();
        self.edit("Размер модели", Sections::ALL, |p| match legacy {
            true => merge::resize(p, factor),
            false => merge::transform(p, factor, [0.0; 3]),
        });
        self.frame_model = !legacy;
    }

    pub(super) fn fix_everything(&mut self) {
        let done = self.edit("Исправить замечания", Sections::ALL, assist::fix_all).unwrap_or_default();
        self.say(if done.is_empty() {
            t!("Исправлять нечего").to_owned()
        } else {
            t!("Исправлено видов замечаний: {}", done.len())
        });
    }

    fn open_uv(&mut self) {
        if !self.show_panel("uv") {
            self.uv.open = true;
        }
        // Развёртка открывается на материале, выбранном в списке.
        if let Some(material) = self.model.as_ref().and_then(|m| m.selection.material.primary()) {
            self.uv.material = material;
        }
    }

    fn open_tags(&mut self) {
        // В прежнем виде пункт меню и закрывает окно.
        if self.legacy() && self.tag_rows.take().is_some() {
            return;
        }
        let Some(model) = &self.model else { return };
        self.tag_rows = Some(tags::list(&model.doc.pmx().info.comment_en));
    }

    /// Подвести камеру к выбранному.
    fn frame_selection(&mut self) {
        let Some(model) = &self.model else { return };
        let p = model.doc.pmx();
        let points: Vec<Vec3> = match self.focus_tab() {
            Tab::Bones => model.selection.bone.all().into_iter().map(|i| p.bones[i].position.into()).collect(),
            Tab::Bodies => model.selection.body.all().into_iter().map(|i| p.rigid_bodies[i].position.into()).collect(),
            Tab::Joints => model.selection.joint.all().into_iter().map(|i| p.joints[i].position.into()).collect(),
            Tab::Materials => {
                let own = model.selection.material.all().into_iter().flat_map(|m| uv::material_vertices(p, m));
                own.map(|v| p.vertices[v].position.into()).collect()
            }
            _ => model.selected_vertices().into_iter().map(|v| p.vertices[v].position.into()).collect(),
        };
        let (low, high) = points.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(l, h), p| (l.min(*p), h.max(*p)));
        if low.is_finite() {
            let aspect = self.view_rect.width() / self.view_rect.height().max(1.0);
            self.camera.frame(low - Vec3::splat(0.5), high + Vec3::splat(0.5), aspect);
        } else {
            self.frame_model = true;
        }
    }

    /// Спросить числа и выполнить действие с ними. В прежнем виде одно число спрашивает обычное окошко.
    pub(super) fn ask(&mut self, title: &'static str, fields: &[(&'static str, f32, f64)], run: fn(&mut App, &[f32])) {
        if let (true, [(label, value, _)]) = (self.legacy(), fields) {
            let entry = Entry { note: crate::i18n::tr(label).to_owned(), wide: ENTRY, text: value.to_string() };
            return self.type_in(crate::i18n::tr(title), entry, move |app, typed| {
                if let Some(value) = typed.as_deref().and_then(old_menu::number) {
                    run(app, &[value.clamp(-100_000.0, 100_000.0)]);
                }
            });
        }
        self.question = Some(Question { title, fields: fields.to_vec(), run });
    }
}

/// Окно «задать числа»: название, поля (подпись, значение, шаг) и действие.
pub(super) struct Question {
    pub title: &'static str,
    pub fields: Vec<(&'static str, f32, f64)>,
    pub run: fn(&mut App, &[f32]),
}

/// Нож: включён ли и где начата линия разреза.
#[derive(Clone, Copy, Default)]
pub(super) struct Knife {
    pub on: bool,
    pub from: Option<egui::Pos2>,
    /// Резать только грани, повёрнутые к зрителю (прежний вид).
    pub facing: bool,
    /// Инструмент и кнопка ручки, какими они были до ножа (прежний вид).
    pub before: Option<(SelectTool, bool)>,
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn commands_are_unique_and_their_keys_are_valid() {
        let mut titles = HashSet::new();
        let mut keys = HashSet::new();
        for command in COMMANDS {
            assert!(titles.insert(command.title), "повтор: {}", command.title);
            assert!(!command.hint.is_empty(), "{}", command.title);
            if !command.keys.is_empty() {
                let shortcut = command.shortcut().unwrap_or_else(|| panic!("{}: непонятно «{}»", command.title, command.keys));
                assert!(keys.insert(format!("{shortcut:?}")), "{}: клавиши заняты", command.title);
            }
        }
        assert!(COMMANDS.len() > 100);
    }
}
