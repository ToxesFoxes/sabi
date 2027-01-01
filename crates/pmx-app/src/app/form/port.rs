//! Импорт и экспорт прежнего вида: одно окно выбора файла, а за ним — окошко с
//! размером и тем, что взять. Туда же попадают файлы, брошенные в окно.

use pmx_doc::merge::MergeOptions;
use pmx_doc::primitive::{Figure, FigureOptions};

use super::tool::tool;
use super::*;
use crate::app::bridge::OldPlugin;

/// Что берут из файла.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Way {
    #[default]
    New,
    Add,
    /// Только места вершин и нормали; только развёртка.
    Shape,
    Uv,
}

/// Размер: набранный, в 10 раз больше или меньше.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Size {
    chosen: usize,
    typed: f32,
    edge: bool,
}

impl Size {
    fn new(chosen: usize) -> Self {
        Self { chosen, typed: 1.0, edge: true }
    }

    fn factor(&self) -> f32 {
        [self.typed, 10.0, 0.1][self.chosen]
    }

    fn apply(&self, p: &mut Pmx) {
        let factor = self.factor();
        if factor == 1.0 {
            return;
        }
        merge::resize(p, factor);
        if self.edge {
            p.materials.iter_mut().for_each(|m| m.edge_size *= factor);
        }
    }
}

/// Картинки, которые импорт превращает в плоскость.
const PICTURES: [(&str, &str); 3] = [("BMP", "bmp"), ("JPG", "jpg"), ("PNG", "png")];

/// Формат штатного плагина старого редактора.
const OBJ: (&str, &str) = ("Alias Wavefront OBJ File", "obj");

fn is_picture(path: &Path) -> bool {
    PICTURES.iter().any(|(_, end)| is(path, &[end]))
}

/// Плоскость с этой картинкой: двадцатая часть её размера в каждую сторону от середины.
fn picture_plane(path: &Path) -> Result<Pmx, String> {
    let found = image::ImageReader::open(path).and_then(image::ImageReader::with_guessed_format).map_err(|e| e.to_string())?;
    let (w, h) = found.into_dimensions().map_err(|e| e.to_string())?;
    let mut p = merge::blank();
    p.textures.push(file_name(path));
    p.materials.push(pmx::Material {
        name: path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        diffuse: [0.5, 0.5, 0.5, 1.0],
        specular: [0.5; 3],
        specular_power: 0.0,
        ambient: [0.5; 3],
        flags: pmx::MaterialFlags::DOUBLE_SIDED,
        texture: 0,
        sphere_mode: pmx::SphereMode::Multiply,
        ..pmx::Material::default()
    });
    let figure = Figure::Plane { width: w as f32 / 10.0, height: h as f32 / 10.0, columns: 1, rows: 1 };
    let options = FigureOptions { name: String::new(), position: [0.0; 3], material: Some(0), bone: false, body: false, soft_body: false };
    pmx_doc::primitive::create(&mut p, &figure, &options);
    Ok(p)
}

#[derive(Default)]
pub(in crate::app) struct Port {
    import: Option<Import>,
    export: Option<Export>,
    /// Файл умеют несколько плагинов: выбирают один.
    pick: Option<Pick>,
    /// Импорт, который ждёт ответа плагина.
    reading: Option<Job>,
}

/// Импорт, прочитавший часть своих файлов.
struct Job {
    ask: Import,
    found: Vec<(PathBuf, Pmx)>,
    /// Номер файла, до которого дошла очередь.
    at: usize,
    /// Плагин, который читает. В новом виде он один на все файлы.
    plugin: Option<OldPlugin>,
}

impl Job {
    fn new(ask: Import) -> Self {
        Self { ask, found: Vec::new(), at: 0, plugin: None }
    }

    fn file(&self) -> Option<PathBuf> {
        self.ask.paths.get(self.at).cloned()
    }

    /// Файл прочитан: перейти к следующему.
    fn took(&mut self, p: Pmx) {
        self.found.extend(self.file().map(|path| (path, p)));
        self.at += 1;
    }
}

struct Pick {
    plugins: Vec<OldPlugin>,
    chosen: usize,
    then: After,
}

enum After {
    Import(Job),
    Export(Export),
}

impl Port {
    pub(in crate::app) fn asks(&self) -> bool {
        self.import.is_some() || self.export.is_some() || self.pick.is_some()
    }
}

struct Import {
    paths: Vec<PathBuf>,
    way: Way,
    size: Size,
    /// Назвать кость именем файла, поставить её в середину, срастить одноимённые кости.
    name_bone: bool,
    place_bone: bool,
    merge_bones: bool,
    glow: bool,
    /// Файл .x из «Открыть»: он и так откроется вместо модели, спрашивают только размер.
    fixed: bool,
    /// Этот файл открывает плагин и ждёт, пока человек выберет размер.
    plugin: bool,
}

impl Import {
    /// Взять файл как есть, ничего не увеличивая и не сращивая.
    fn plain(path: PathBuf, way: Way) -> Self {
        Self {
            paths: vec![path],
            way,
            size: Size::new(0),
            name_bone: false,
            place_bone: false,
            merge_bones: false,
            glow: way == Way::New,
            fixed: false,
            plugin: false,
        }
    }
}

struct Export {
    path: PathBuf,
    size: Size,
    glow: bool,
}

fn is(path: &Path, kinds: &[&str]) -> bool {
    path.extension().is_some_and(|e| kinds.iter().any(|k| e.eq_ignore_ascii_case(k)))
}

impl App {
    /// Виды файлов в окне импорта прежнего вида: подпись и расширения.
    pub fn import_kinds(&self) -> Vec<(String, Vec<String>)> {
        let own = [PICTURES.as_slice(), &[OBJ]].concat();
        self.port_kinds("PMX／PMD／X／PSK", &["pmx", "pmd", "x", "psk"], "import", &own)
    }

    /// То же в окне экспорта.
    pub fn export_kinds(&self) -> Vec<(String, Vec<String>)> {
        self.port_kinds("PMX／PMD／X", &["pmx", "pmd", "x"], "export", &[OBJ])
    }

    /// Сначала всё, что умел сам редактор, потом форматы плагинов; `own` — штатные, которые читает и пишет Sabi.
    fn port_kinds(&self, title: &str, main: &[&str], kind: &str, own: &[(&str, &str)]) -> Vec<(String, Vec<String>)> {
        let mut formats: Vec<(String, String)> = Vec::new();
        let own = own.iter().map(|(title, end)| ((*title).to_owned(), (*end).to_owned()));
        for (title, end) in self.plugin_formats(kind).into_iter().chain(own) {
            let end = end.to_lowercase();
            if !formats.iter().any(|(_, known)| *known == end) {
                formats.push((title, end));
            }
        }
        let all: Vec<String> = main.iter().map(|end| format!("*.{end}")).collect();
        let first = (format!("{title} ({})", all.join(";")), main.iter().map(|end| (*end).to_owned()).collect());
        let formats = formats.into_iter().map(|(title, end)| (format!("{title} (*.{end})"), vec![end]));
        std::iter::once(first).chain(formats).chain([(t!("Все файлы").to_owned(), vec!["*".to_owned()])]).collect()
    }

    pub(in crate::app) fn import_dialog(&mut self) {
        if self.legacy() {
            let dialog = self.import_kinds().into_iter().fold(self.dialog_at_file(), |d, (title, ends)| d.add_filter(title, &ends));
            if let Some(paths) = dialog.pick_files() {
                self.import_files(paths, true);
            }
            return;
        }
        let mut dialog = self.dialog_here().add_filter(t!("Модели"), &mmd_format::MODEL_EXTENSIONS);
        let plugins = self.plugin_formats("import");
        for (title, end) in PICTURES.iter().filter(|(_, end)| !plugins.iter().any(|(_, known)| known.eq_ignore_ascii_case(end))) {
            dialog = dialog.add_filter(*title, &[end]);
        }
        for (title, end) in plugins {
            dialog = dialog.add_filter(title, &[end]);
        }
        dialog = dialog.add_filter(t!("Все файлы"), &["*"]);
        if let Some(paths) = dialog.pick_files() {
            self.import_files(paths, true);
        }
    }

    pub(in crate::app) fn port_export_dialog(&mut self) {
        let Some(model) = &self.model else { return };
        if self.legacy() {
            let mut dialog = self.export_kinds().into_iter().fold(self.dialog_here(), |d, (title, ends)| d.add_filter(title, &ends));
            if let Some(file) = model.file() {
                dialog = dialog.set_file_name(file_name(&file.with_extension("x")));
            }
            if let Some(path) = dialog.save_file() {
                self.export_file(path);
            }
            return;
        }
        let name = model.source.file_stem().map_or_else(|| "model".to_owned(), |s| s.to_string_lossy().into_owned());
        let mut dialog = self.dialog_here().set_file_name(name);
        for (title, extension) in [("X (*.x)", "x"), ("PMX (*.pmx)", "pmx"), ("PMD (*.pmd)", "pmd"), ("OBJ (*.obj)", "obj")] {
            dialog = dialog.add_filter(title, &[extension]);
        }
        for (title, end) in self.plugin_formats("export") {
            dialog = dialog.add_filter(title, &[end]);
        }
        if let Some(path) = dialog.save_file() {
            self.export_file(path);
        }
    }

    /// Спросить размер и записать файл.
    pub fn export_file(&mut self, path: PathBuf) {
        // Незнакомое расширение старый редактор молча пропускал.
        if self.legacy() && !is(&path, &["pmx", "pmd", "x", "obj"]) && self.plugins_for("export", &path).is_empty() {
            return;
        }
        let size = Size::new(if is(&path, &["x"]) { 2 } else { 0 });
        self.port.export = Some(Export { path, size, glow: true });
    }

    /// Файлы, брошенные в окно или выбранные для импорта. По первому видно, что это.
    pub fn import_files(&mut self, mut paths: Vec<PathBuf>, add: bool) {
        let Some(first) = paths.first() else { return };
        if is(first, &["csv"]) {
            let tables = paths.into_iter().filter(|path| is(path, &["csv"])).collect();
            self.load_csv(tables);
        } else if is(first, &["fx", "cfx"]) {
            self.add_effect(paths.swap_remove(0), None);
        } else if is(first, &["psk"]) {
            self.load_skeleton(paths.swap_remove(0));
        } else if self.legacy() && is(first, &["vmd", "vpd"]) {
            // Движения и позы старый редактор принимает только в своих окнах.
        } else if is(first, &["vmd"]) {
            self.load_motion(paths.swap_remove(0));
        } else if is(first, &["vpd"]) {
            self.load_pose(paths.swap_remove(0));
        } else if is(first, &mmd_format::MODEL_EXTENSIONS)
            || is(first, &["zip"])
            || is_picture(first)
            || !self.plugins_for("import", first).is_empty()
        {
            let way = if add || paths.len() > 1 { Way::Add } else { Way::New };
            // Чтение .x уже увеличивает его вдесятеро, как это делало окно импорта.
            let size = Size::new(if is(first, &["x"]) { 1 } else { 0 });
            self.port.import = Some(Import {
                paths,
                way,
                size,
                name_bone: true,
                place_bone: true,
                merge_bones: true,
                glow: true,
                fixed: false,
                plugin: false,
            });
        }
    }

    /// Спросить размер файла .x, который открывают вместо модели.
    pub(in crate::app) fn ask_size(&mut self, path: PathBuf) {
        // Галочка «Контур» в PMX Editor здесь действовала наоборот и была снята. Итог по умолчанию тот же: контур
        // меняется вместе с размером, а галочка значит то, что на ней написано.
        let size = Size { edge: true, ..Size::new(1) };
        let way = Way::New;
        let paths = vec![path];
        self.port.import =
            Some(Import { paths, way, size, name_bone: true, place_bone: true, merge_bones: true, glow: true, fixed: true, plugin: false });
    }

    /// То же, но файл открывает плагин: он ждёт, пока человек ответит.
    pub(in crate::app) fn ask_size_for_plugin(&mut self, path: PathBuf) {
        self.ask_size(path);
        self.port.import.iter_mut().for_each(|ask| ask.plugin = true);
    }

    /// Открыть .x, размер которого спросили. Отказ старый редактор понимает как «размер 1».
    fn open_sized(&mut self, mut ask: Import, agreed: bool, ctx: &egui::Context) {
        let (factor, edge) = if agreed { (ask.size.factor(), ask.size.edge) } else { (1.0, false) };
        let path = ask.paths.swap_remove(0);
        if ask.plugin {
            let size = Size { chosen: 0, typed: factor, edge };
            let done = self.bring_as(Import { size, ..Import::plain(path, Way::New) }, None);
            return self.pay_plugin(done);
        }
        self.start_loading(path, Some(loader::Size { factor, edge }), ctx);
    }

    pub(in crate::app) fn port_ui(&mut self, ctx: &egui::Context) {
        self.port_pick(ctx);
        if let Some(mut ask) = self.port.import.take() {
            let (mut open, mut done) = (true, None);
            let title = if ask.fixed { t!("Регулировка размера") } else { t!("Параметры импорта") };
            tool(ctx, title, vec2(379.0, 230.0), &mut open, |f| {
                f.group(12.0, 12.0, 130.0, 143.0, t!("Импортировать как"));
                f.label(18.0, 84.0, 90.0, t!("-Замена-"));
                for (y, title, way) in [
                    (32.0, t!("Новый"), Way::New),
                    (54.0, t!("Добавить"), Way::Add),
                    (104.0, t!("Поз. Верш/Норм"), Way::Shape),
                    (126.0, t!("Вершины UV"), Way::Uv),
                ] {
                    f.when(!ask.fixed || matches!(way, Way::Shape | Way::Uv), |f| {
                        if f.radio(28.0, y, 108.0, title, ask.way == way) {
                            ask.way = way;
                        }
                    });
                }
                f.group(148.0, 12.0, 219.0, 177.0, t!("Настройка модели"));
                let x = is(&ask.paths[0], &["x"]);
                // Размер действует и у «Поз. Верш/Норм», хотя PMX Editor его там по ошибке закрывал.
                let sized = ask.way != Way::Uv;
                let whole = matches!(ask.way, Way::New | Way::Add);
                f.when(ask.way == Way::Add, |f| {
                    ask.name_bone ^= f.check(166.0, 30.0, 190.0, t!("Автоименование костей"), ask.name_bone);
                    ask.place_bone ^= f.check(166.0, 52.0, 190.0, t!("Выравнивание костей"), ask.place_bone);
                    ask.merge_bones ^= f.check(166.0, 74.0, 190.0, t!("Слияние похожих костей"), ask.merge_bones);
                });
                f.when(x && whole, |f| {
                    ask.glow ^= f.check(166.0, 96.0, 190.0, t!("Излучение -> Фон"), ask.glow);
                });
                let words = [t!("Размер"), t!("Другое"), t!("10 раз"), t!("1／10 раз"), t!("Контур")];
                f.when(sized, |f| size_group(f, (156.0, 118.0, 205.0, 65.0), (75.0, 135.0), words, &mut ask.size));
                if f.press(211.0, 195.0, 75.0, 23.0, "OK") {
                    done = Some(true);
                }
                if f.press(292.0, 195.0, 75.0, 23.0, t!("Отмена")) {
                    done = Some(false);
                }
            });
            match done {
                None if open => self.port.import = Some(ask),
                _ if ask.fixed => self.open_sized(ask, done == Some(true), ctx),
                Some(true) if ask.way == Way::New && self.is_dirty() => {
                    self.agree(t!("Несохранённые изменения будут потеряны. Продолжить?"), move |a, _| a.take_in(ask));
                }
                Some(true) => self.take_in(ask),
                _ => {}
            }
        }
        if let Some(mut ask) = self.port.export.take() {
            let (mut open, mut done) = (true, None);
            tool(ctx, t!("Регулировка размера"), vec2(254.0, 159.0), &mut open, |f| {
                f.when(is(&ask.path, &["x"]), |f| {
                    ask.glow ^= f.check(14.0, 16.0, 226.0, t!("Emissive <- Ambient (только экспорт X)"), ask.glow);
                });
                let words = [t!("размер"), t!("Выбрать"), t!("10х"), t!("1／10х"), t!("Грань")];
                size_group(f, (14.0, 43.0, 210.0, 65.0), (65.0, 153.0), words, &mut ask.size);
                if f.press(86.0, 124.0, 75.0, 23.0, "OK") {
                    done = Some(true);
                }
                if f.press(167.0, 124.0, 75.0, 23.0, "Cancel") {
                    done = Some(false);
                }
            });
            match done {
                Some(true) => self.put_out(ask),
                None if open => self.port.export = Some(ask),
                _ => {}
            }
        }
    }

    /// Окно выбора плагина, когда формат умеют несколько.
    pub(in crate::app) fn port_pick(&mut self, ctx: &egui::Context) {
        let Some(mut pick) = self.port.pick.take() else { return };
        let (mut open, mut done) = (true, false);
        tool(ctx, t!("Импорт/Экспорт выделения"), vec2(297.0, 139.0), &mut open, |f| {
            let rows = Rows {
                count: pick.plugins.len(),
                text: &|n| pick.plugins[n].menu.clone(),
                chosen: &|n| n == pick.chosen,
                main: Some(pick.chosen),
                reveal: false,
                marked: None,
                checks: None,
                colors: None,
                many: false,
            };
            let rect = f.at(12.0, 12.0, 273.0, 88.0);
            let picked = f.c.list(t!("Плагины формата"), rect, &rows, None);
            if let Some((n, _)) = picked {
                pick.chosen = n;
            }
            done = f.press(210.0, 106.0, 75.0, 23.0, "OK");
        });
        if !done && open {
            self.port.pick = Some(pick);
            return;
        }
        // Закрытое без ответа окно значит первый плагин.
        let plugin = pick.plugins.swap_remove(if done { pick.chosen } else { 0 });
        match pick.then {
            After::Import(job) => self.read_by_plugin(job, plugin),
            After::Export(ask) => self.write_by_plugin(&ask, &plugin),
        }
    }

    /// Открыть вместо нынешней модели файл, который читает плагин.
    pub(in crate::app) fn open_by_plugin(&mut self, path: PathBuf) {
        self.take_in(Import::plain(path, Way::New));
    }

    /// Просьба плагина: открыть файл вместо модели или добавить к ней. `read` — что из файла уже прочитал плагин импорта.
    /// `false` — такие файлы здесь не открывают.
    pub(in crate::app) fn bring(&mut self, path: PathBuf, add: bool, read: Option<Pmx>) -> Result<bool, String> {
        self.bring_as(Import::plain(path, if add { Way::Add } else { Way::New }), read)
    }

    fn bring_as(&mut self, ask: Import, read: Option<Pmx>) -> Result<bool, String> {
        let (path, add) = (ask.paths[0].clone(), ask.way == Way::Add);
        let known = read.is_some() || is(&path, &["pmx", "pmd", "x"]);
        // Повреждённый файл открывают после вопроса; плагин ждать ответа не может и узнаёт, что не вышло.
        if !add
            && read.is_none()
            && self.legacy()
            && let Some(part) = crate::loader::read_part(&path)
        {
            let why = t!("Не удалось прочитать {}", file_name(&path));
            self.ask_broken(move |a, yes| {
                if yes {
                    a.keep_discarded();
                    a.install_file(part, path);
                }
            });
            return Err(why);
        }
        if !add {
            self.keep_discarded();
        }
        self.error = None;
        match read {
            Some(p) => self.take_read(&ask, vec![(ask.paths[0].clone(), p)]),
            None => self.take_files(&ask),
        }
        match self.error.take() {
            None => Ok(true),
            Some(_) if !known && !add && self.legacy() => Ok(false),
            Some(why) => Err(why),
        }
    }

    /// Вместо несохранённой модели сейчас откроют другую: она остаётся среди точек возврата.
    fn keep_discarded(&mut self) {
        if self.is_dirty() {
            self.keep_point(pmx_doc::points::Kind::Discarded, None);
        }
    }

    fn read_by_plugin(&mut self, job: Job, plugin: OldPlugin) {
        let Some(file) = job.file() else { return };
        let (path, class) = plugin.place();
        self.old_import(path, class, &file);
        self.port.reading = Some(Job { plugin: Some(plugin), ..job });
    }

    pub(in crate::app) fn waits_import(&self) -> bool {
        self.port.reading.is_some()
    }

    /// Плагин не справился со своим файлом.
    pub(in crate::app) fn import_failed(&mut self, why: String) {
        if let Some(job) = self.port.reading.take() {
            self.pass_over(job, why);
        }
    }

    /// Плагин прочитал очередной файл.
    pub(in crate::app) fn import_read(&mut self, mut p: Pmx) {
        let Some(mut job) = self.port.reading.take() else { return };
        if job.ask.way != Way::Uv {
            job.ask.size.apply(&mut p);
        }
        job.took(p);
        self.read_next(job);
    }

    /// Прочитать файлы, до которых ещё не дошла очередь. Старый редактор о каждом спрашивал плагины заново.
    fn read_next(&mut self, mut job: Job) {
        while let Some(path) = job.file() {
            let mut plugins = match job.plugin.take().filter(|_| !self.legacy()) {
                Some(plugin) => vec![plugin],
                None => self.plugins_for("import", &path),
            };
            if plugins.len() > 1 {
                return self.port.pick = Some(Pick { plugins, chosen: 0, then: After::Import(job) });
            }
            if let Some(plugin) = plugins.pop() {
                return self.read_by_plugin(job, plugin);
            }
            match self.read_own(&job.ask, &path) {
                Ok(p) => job.took(p),
                Err(why) => {
                    let Some(mut part) = crate::loader::read_part(&path) else { return self.pass_over(job, why) };
                    return self.ask_broken(move |a, yes| {
                        if !yes {
                            return a.pass_over(job, why);
                        }
                        a.adapt(&job.ask, &path, ModelFormat::Pmx, &mut part);
                        job.took(part);
                        a.read_next(job);
                    });
                }
            }
        }
        self.take_read(&job.ask, job.found);
    }

    /// Файл не прочитался. Добавляя модели, старый редактор такие молча пропускал.
    fn pass_over(&mut self, mut job: Job, why: String) {
        if !self.legacy() || job.ask.way != Way::Add {
            return self.error = Some(why);
        }
        job.at += 1;
        self.read_next(job);
    }

    fn write_by_plugin(&mut self, ask: &Export, plugin: &OldPlugin) {
        let Some(model) = &self.model else { return };
        let mut p = model.doc.pmx().clone();
        ask.size.apply(&mut p);
        let folder = match crate::app::bridge::temp_folder() {
            Ok(folder) => folder,
            Err(e) => return self.error = Some(e),
        };
        let source = folder.join(format!("export-{}.pmx", std::process::id()));
        if let Err(e) = p.save(&source) {
            return self.error = Some(e.to_string());
        }
        let (path, class) = plugin.place();
        self.tell(&["export", path, class, &ask.path.display().to_string(), &source.display().to_string()]);
    }

    fn put_out(&mut self, ask: Export) {
        // Старый редактор сначала спрашивал плагины, а сам брался за файл, только если из них никто не взялся.
        if self.legacy() || !["pmx", "pmd", "x", "obj"].iter().any(|k| is(&ask.path, &[k])) {
            let mut plugins = self.plugins_for("export", &ask.path);
            if plugins.len() > 1 {
                self.port.pick = Some(Pick { plugins, chosen: 0, then: After::Export(ask) });
                return;
            } else if let Some(plugin) = plugins.pop() {
                return self.write_by_plugin(&ask, &plugin);
            }
        }
        let Some(model) = &self.model else { return };
        let mut p = model.doc.pmx().clone();
        ask.size.apply(&mut p);
        if self.legacy() && is(&ask.path, &["pmx"]) {
            return self.export_pmx(p, ask.path);
        }
        self.write_as(&p, &ask.path, ask.glow);
    }

    fn take_in(&mut self, mut ask: Import) {
        if self.legacy() {
            // Вместо модели берётся только первый файл, остальные не нужны.
            if ask.way != Way::Add {
                ask.paths.truncate(1);
            }
            return self.read_next(Job::new(ask));
        }
        if !is(&ask.paths[0], &mmd_format::MODEL_EXTENSIONS) && !is(&ask.paths[0], &["zip"]) {
            let mut plugins = self.plugins_for("import", &ask.paths[0]);
            if plugins.len() > 1 {
                self.port.pick = Some(Pick { plugins, chosen: 0, then: After::Import(Job::new(ask)) });
                return;
            } else if let Some(plugin) = plugins.pop() {
                return self.read_by_plugin(Job::new(ask), plugin);
            }
        }
        self.take_files(&ask);
    }

    /// Прочитать файлы самим.
    fn take_files(&mut self, ask: &Import) {
        let mut found = Vec::new();
        for path in &ask.paths {
            match self.read_own(ask, path) {
                Ok(p) => found.push((path.clone(), p)),
                Err(why) => return self.error = Some(why),
            }
        }
        self.take_read(ask, found);
    }

    /// Прочитать один файл и подогнать его под выбранное в окне.
    fn read_own(&self, ask: &Import, path: &Path) -> Result<Pmx, String> {
        let problem = |e: String| t!("Не удалось прочитать {}: {}", file_name(path), e);
        if is_picture(path) {
            let mut p = picture_plane(path).map_err(problem)?;
            ask.size.apply(&mut p);
            return Ok(p);
        }
        let opened = crate::loader::read(path, self.legacy()).map_err(problem)?;
        let mut p = opened.pmx;
        self.adapt(ask, path, opened.format, &mut p);
        Ok(p)
    }

    fn adapt(&self, ask: &Import, path: &Path, format: ModelFormat, p: &mut Pmx) {
        let mut size = ask.size;
        if format == ModelFormat::X {
            let grown = mmd_format::xfile::ACCESSORY_SCALE;
            (size.typed, size.chosen, size.edge) = (size.factor() / grown, 0, false);
            if !ask.glow {
                p.materials.iter_mut().for_each(|m| m.ambient = [0.0; 3]);
            }
            // Для старого редактора файл X вырастает только здесь, и контур новой модели — вместе с ним.
            if self.legacy() && ask.way == Way::New && ask.size.edge {
                p.materials.iter_mut().for_each(|m| m.edge_size *= ask.size.factor());
            }
        }
        if ask.way != Way::Uv {
            size.apply(p);
        }
        if let (ModelFormat::X, Way::Add, Some(_)) = (format, ask.way, p.bones.first()) {
            if ask.name_bone {
                p.bones[0].name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            }
            if ask.place_bone && !p.vertices.is_empty() {
                let sum: Vec3 = p.vertices.iter().map(|v| Vec3::from(v.position)).sum();
                p.bones[0].position = (sum / p.vertices.len() as f32).into();
            }
        }
    }

    fn take_read(&mut self, ask: &Import, found: Vec<(PathBuf, Pmx)>) {
        // Добавляют все файлы, а открывают и берут вершины только из первого.
        let taken = if ask.way == Way::Add { found.len() } else { 1 };
        self.show_readme(found.iter().take(taken).flat_map(|(path, p)| readme::named(p, path)).collect());
        match ask.way {
            Way::New => {
                let Some((path, p)) = found.into_iter().next() else { return };
                self.touch(&path);
                // Старый редактор дальше работал с самим файлом; запасная копия — по-прежнему новая модель.
                if self.legacy() && crate::loader::copy_of(&path).is_none() {
                    self.install_file(p, path);
                } else {
                    self.install_new(p, path.with_extension("pmx"));
                }
                self.tab = Tab::Info;
            }
            Way::Add => {
                let Some(target) = self.model.as_ref().map(OpenModel::base_dir) else { return };
                if found.is_empty() {
                    return;
                }
                let legacy = self.legacy();
                self.edit("Добавить модель", Sections::ALL, |p| {
                    for (path, other) in &found {
                        let options = MergeOptions {
                            merge_bones: ask.merge_bones,
                            merge_morphs: false,
                            source_dir: path.parent().map(Path::to_owned),
                            target_dir: Some(target.clone()),
                            classic: legacy,
                            ..MergeOptions::default()
                        };
                        merge::append(p, other, &options);
                    }
                });
            }
            Way::Shape | Way::Uv => {
                let other = &found[0].1;
                self.edit("Взять вершины из файла", Sections::VERTICES, |p| {
                    for (v, from) in p.vertices.iter_mut().zip(&other.vertices) {
                        if ask.way == Way::Shape {
                            (v.position, v.normal) = (from.position, from.normal);
                        } else {
                            let count = usize::from(other.header.additional_uv_count);
                            v.uv = from.uv;
                            v.additional_uv[..count].copy_from_slice(&from.additional_uv[..count]);
                        }
                    }
                });
            }
        }
        if let Some(model) = &mut self.model {
            model.reconcile();
        }
    }
}

/// Группа «Размер»: число или готовый множитель и надо ли менять контур. У импорта и экспорта
/// свои подписи (`words`) и свои места поля и галочки.
fn size_group(f: &mut Form<'_>, (x, y, w, h): (f32, f32, f32, f32), (field, check): (f32, f32), words: [&'static str; 5], size: &mut Size) {
    f.group(x, y, w, h, words[0]);
    for (n, (dx, dy)) in [(12.0, 19.0), (12.0, 41.0), (79.0, 41.0)].into_iter().enumerate() {
        if f.radio(x + dx, y + dy, 64.0, words[n + 1], size.chosen == n) {
            size.chosen = n;
        }
    }
    if let Some(v) = f.num(words[0], x + field, y + 18.0, 49.0, size.typed) {
        size.typed = v;
    }
    size.edge ^= f.check(x + check, y + 19.0, 56.0, words[4], size.edge);
}
