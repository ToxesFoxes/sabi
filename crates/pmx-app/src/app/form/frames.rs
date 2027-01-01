//! «UV наложение»: морфы, переключающие кадры одной картинки, — и «Создание
//! изображения для UV», которое собирает такую картинку из отдельных.

use image::RgbaImage;
use image::imageops::{FilterType, overlay, resize};

use super::morph::{PANELS, add_morph};
use super::tool::{self, Item, stretch, tool};
use super::*;

/// Картинка, прочитанная для окна, и она же для показа.
struct Sheet {
    path: PathBuf,
    image: RgbaImage,
    shown: egui::TextureHandle,
}

impl Sheet {
    fn new(ctx: &egui::Context, path: PathBuf, image: RgbaImage) -> Self {
        let shown = ctx.load_texture("кадры", preview(&image), egui::TextureOptions::LINEAR);
        Self { path, image, shown }
    }
}

/// Для показа хватает и уменьшенной картинки.
fn preview(image: &RgbaImage) -> egui::ColorImage {
    let (w, h) = image.dimensions();
    let most = w.max(h);
    let small = if most > 1024 {
        let side = |v: u32| (v * 1024 / most).max(1);
        resize(image, side(w), side(h), FilterType::Triangle)
    } else {
        image.clone()
    };
    egui::ColorImage::from_rgba_unmultiplied([small.width() as usize, small.height() as usize], &small)
}

/// Картинка из файла для показа в окне.
pub(super) fn picture(ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
    Some(ctx.load_texture("картинка", preview(&read(path)?), egui::TextureOptions::LINEAR))
}

/// Картинка без прозрачности: старый редактор терял её при чтении.
fn read(path: &Path) -> Option<RgbaImage> {
    let read = pmx_render::read_picture(path).ok()?;
    let mut image = RgbaImage::from_raw(read.width, read.height, read.mips.into_iter().next()?)?;
    image.pixels_mut().for_each(|p| p.0[3] = 255);
    Some(image)
}

pub(in crate::app) struct Frames {
    sheet: Option<Sheet>,
    sixteen: bool,
    frame: usize,
    names: String,
    map_uv: bool,
    skip_empty: bool,
    /// Поля кадра в точках картинки: с боков и сверху-снизу.
    margin: [i32; 2],
    shift: [f32; 2],
    panel: usize,
    join: bool,
    pub picture: Picture,
}

impl Default for Frames {
    fn default() -> Self {
        Self {
            sheet: None,
            sixteen: false,
            frame: 0,
            names: String::new(),
            map_uv: true,
            skip_empty: true,
            margin: [0; 2],
            shift: [0.0; 2],
            panel: 3,
            join: true,
            picture: Picture::default(),
        }
    }
}

/// Окно «Создание изображения для UV».
pub(in crate::app) struct Picture {
    pub open: bool,
    files: Vec<(PathBuf, RgbaImage)>,
    chosen: Option<usize>,
    size: [i32; 2],
    sheet: Option<Sheet>,
}

impl Default for Picture {
    fn default() -> Self {
        Self { open: false, files: Vec::new(), chosen: None, size: [512; 2], sheet: None }
    }
}

const MOST_FILES: usize = 16;

/// Сложить картинки в клетки: до четырёх — два на два, больше — четыре на четыре.
fn joined(files: &[(PathBuf, RgbaImage)], size: [i32; 2]) -> Option<RgbaImage> {
    let [w, h] = size.map(|v| u32::try_from(v).ok().filter(|v| (1..=16384).contains(v)));
    let (w, h) = (w?, h?);
    if files.is_empty() {
        return None;
    }
    let side = if files.len() <= 4 { 2 } else { 4 };
    let mut out = RgbaImage::from_pixel(w, h, image::Rgba([255; 4]));
    let (cw, ch) = (w / side, h / side);
    if cw > 0 && ch > 0 {
        for (n, (_, image)) in files.iter().enumerate() {
            let (x, y) = (n as u32 % side * cw, n as u32 / side * ch);
            overlay(&mut out, &resize(image, cw, ch, FilterType::Triangle), x.into(), y.into());
        }
    }
    Some(out)
}

#[derive(Clone, Copy, PartialEq)]
enum Deed {
    Up,
    Down,
    Remove,
    Clear,
    Create,
}

impl App {
    /// Вершины и материал, которым достанутся кадры: выбранные грани, а без них — грани выбранных вершин.
    fn frame_target(&self) -> (Vec<usize>, Vec<usize>) {
        let Some(model) = &self.model else { return Default::default() };
        let p = model.doc.pmx();
        let faces = model.chosen_faces();
        let corners = |n: usize| p.faces.get(n * 3..n * 3 + 3).unwrap_or_default().iter().map(|v| *v as usize);
        let (vertices, faces) = if faces.is_empty() {
            let vertices = model.selected_vertices();
            let mut own = vec![false; p.vertices.len()];
            vertices.iter().for_each(|v| own[*v] = true);
            let whole = |n: &usize| corners(*n).all(|v| own.get(v).copied().unwrap_or(false));
            let faces = if vertices.is_empty() { Vec::new() } else { (0..p.faces.len() / 3).filter(whole).collect() };
            (vertices, faces)
        } else {
            let mut vertices: Vec<usize> = faces.iter().flat_map(|n| corners(*n)).collect();
            vertices.sort_unstable();
            vertices.dedup();
            (vertices, faces)
        };
        let mut materials: Vec<usize> = Vec::new();
        let mut end = 0;
        for (m, material) in p.materials.iter().enumerate() {
            let start = end;
            end += material.index_count.max(0) as usize / 3;
            if faces.iter().any(|n| (start..end).contains(n)) {
                materials.push(m);
            }
        }
        (vertices, materials)
    }

    pub(in crate::app) fn frames_ui(&mut self, ctx: &egui::Context) {
        if !self.dialogs.frames {
            return;
        }
        let (vertices, materials) = self.frame_target();
        let Some(model) = &self.model else { return };
        let p = model.doc.pmx();
        let one = if let [m] = materials[..] { Some(m) } else { None };
        let own = one.and_then(|m| p.textures.get(usize::try_from(p.materials[m].texture).ok()?)).filter(|t| !t.is_empty());
        let own = own.map(|t| model.base_dir().join(t));
        let waiting = !self.messages.is_empty() || self.error.is_some();
        let s = &mut self.form.frames;
        let (mut open, mut create, mut load, mut take, mut reset) = (true, false, false, false, false);
        let mut dropped = None;
        tool(ctx, t!("UV наложение"), vec2(375.0, 441.0), &mut open, |f| {
            f.label(15.0, 15.0, 131.0, t!("Вершина／Полигон :"));
            match (one, materials.is_empty()) {
                (Some(m), _) => f.name(150.0, 15.0, 219.0, &p.materials[m].name),
                (None, true) => f.name(150.0, 15.0, 219.0, "-"),
                (None, false) => f.name_in(150.0, 15.0, 219.0, t!("!Выбрано несколько материалов."), Color32::RED),
            }
            load = f.press(9.0, 35.0, 89.0, 23.0, t!("Текстура"));
            f.name(104.0, 40.0, 179.0, &s.sheet.as_ref().map_or_else(|| "-".to_owned(), |s| file_name(&s.path)));
            f.when(own.is_some(), |f| take = f.press(291.0, 35.0, 78.0, 23.0, t!("←Матер")));
            f.name_in(12.0, 61.0, 160.0, t!("Можно перетащить файл"), Color32::BLUE);
            f.when(one.is_some(), |f| {
                panel(f, s);
                f.label(83.0, 412.0, 46.0, t!("Группа:"));
                let panels = [t!("Брови"), t!("Глаза"), t!("Губы"), t!("Другое")].map(str::to_owned);
                if let Some(n) = f.combo(t!("Группа морфов"), 130.0, 409.0, 92.0, &panels, Some(s.panel)) {
                    s.panel = n;
                }
                create = f.press(228.0, 407.0, 75.0, 23.0, t!("Создать"));
            });
            f.name_in(43.0, 384.0, 328.0, t!("Будет добавлено морфов: [кадров-1]+[привязка], без первого кадра"), Color32::BLUE);
            reset = f.press(9.0, 407.0, 57.0, 23.0, t!("Сброс"));
            if f.check(313.0, 411.0, 60.0, t!("Привяз"), s.join) {
                s.join ^= true;
            }
            if !waiting {
                dropped = f.c.ui.input_mut(|i| std::mem::take(&mut i.raw.dropped_files)).first().map(|d| d.path().to_owned());
            }
        });
        self.dialogs.frames = open;
        if load {
            dropped = self.dialog_here().pick_file();
        } else if take {
            dropped = own;
        }
        if let Some(path) = dropped {
            self.frame_sheet(ctx, path);
        }
        if reset {
            self.agree(t!("Сбросить все настройки?"), |app, _| {
                let picture = std::mem::take(&mut app.form.frames.picture);
                app.form.frames = Frames { picture, ..Frames::default() };
            });
        }
        if let (true, Some(material)) = (create, one) {
            self.create_frames(&vertices, material);
        }
    }

    /// Взять картинку с кадрами.
    pub fn frame_sheet(&mut self, ctx: &egui::Context, path: PathBuf) {
        if !path.is_file() {
            self.error = Some(t!("Файла текстуры нет: {}", path.display()));
        } else if let Some(image) = read(&path) {
            self.form.frames.sheet = Some(Sheet::new(ctx, path, image));
            self.form.frames.frame = 0;
        } else {
            self.error = Some(t!("Не удалось прочитать {}", file_name(&path)));
        }
    }

    fn create_frames(&mut self, vertices: &[usize], material: usize) {
        let s = &self.form.frames;
        let Some(sheet) = &s.sheet else { return };
        if vertices.is_empty() {
            return;
        }
        if self.legacy() && self.model.as_ref().is_some_and(|m| m.fresh && m.doc.path().is_none()) {
            self.error = Some(t!("Сначала сохраните PMX: это нужно для записи текстуры.").to_owned());
            return;
        }
        let side = if s.sixteen { 4 } else { 2 };
        let cell = 1.0 / side as f32;
        let (w, h) = sheet.image.dimensions();
        let margin = [s.margin[0] as f32 / w.max(1) as f32, s.margin[1] as f32 / h.max(1) as f32];
        let lines: Vec<&str> = s.names.lines().collect();
        let named: Vec<(usize, String)> = (1..side * side)
            .filter_map(|n| match lines.get(n - 1).filter(|l| !l.is_empty()) {
                Some(name) => Some((n, (*name).to_owned())),
                None => (!s.skip_empty).then(|| (n, format!("UVSkin{n}"))),
            })
            .collect();
        let (shift, join, map, panel) = (s.shift, s.join, s.map_uv, PANELS[s.panel.min(3)]);
        let path = sheet.path.clone();
        let seen = if map { self.seen_box(vertices) } else { Vec::new() };
        let Some(model) = &mut self.model else { return };
        let texture = path.strip_prefix(model.base_dir()).unwrap_or(&path).to_string_lossy().replace('/', "\\");
        // Флип-морфы есть только в PMX 2.1; в файл 2.0 старый редактор писал их групповыми.
        let flips = model.doc.pmx().header.version > 2.05;
        let sections = Sections::VERTICES | Sections::MATERIALS | List::Textures.sections() | List::Morphs.sections();
        let made = model.doc.edit("Морфы кадров", sections, |p| {
            for (v, at) in seen {
                p.vertices[v].uv = std::array::from_fn(|i| margin[i] + (cell - 2.0 * margin[i]) * at[i]);
            }
            let known = p.textures.iter().position(|t| *t == texture);
            p.materials[material].texture = known.unwrap_or_else(|| {
                p.textures.push(texture);
                p.textures.len() - 1
            }) as i32;
            let mut made = Vec::new();
            for (n, name) in named {
                let offset = [(n % side) as f32 * cell + shift[0], (n / side) as f32 * cell + shift[1], 0.0, 0.0];
                let offsets = vertices.iter().map(|&v| pmx::UvOffset { vertex: v as u32, offset }).collect();
                let offsets = MorphOffsets::Uv { channel: 0, offsets };
                made.push(add_morph(p, pmx::Morph { name, name_en: String::new(), panel, offsets }));
            }
            if join && !made.is_empty() {
                let rows = made.iter().map(|m| pmx::GroupOffset { morph: *m as i32, ratio: 1.0 }).collect();
                let offsets = if flips { MorphOffsets::Flip(rows) } else { MorphOffsets::Group(rows) };
                p.morphs.push(pmx::Morph { name: "UVSkinFlip".to_owned(), name_en: String::new(), panel, offsets });
            }
            made
        });
        model.reconcile();
        model.selection.morph.set(made.first().copied());
        self.result(t!("Выполнено."));
    }

    /// Открыть «Создание изображения для UV».
    pub(in crate::app) fn ask_joined_picture(&mut self) {
        self.form.frames.picture = Picture { open: true, ..Picture::default() };
    }

    /// Добавить картинки в список; лишние и нечитаемые пропускаются.
    pub fn add_pictures(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        let s = &mut self.form.frames.picture;
        for path in paths {
            if s.files.len() >= MOST_FILES {
                break;
            }
            if let Some(image) = read(&path) {
                s.files.push((path, image));
            }
        }
        s.build(ctx);
    }

    pub(in crate::app) fn picture_ui(&mut self, ctx: &egui::Context) {
        const SIZE: egui::Vec2 = vec2(312.0, 296.0);
        if !self.form.frames.picture.open {
            return;
        }
        let s = &mut self.form.frames.picture;
        let (mut open, mut deeds, mut dropped, mut resized) = (true, Vec::new(), Vec::new(), false);
        stretch(ctx, t!("Создание изображения для UV"), SIZE, &mut open, |f, size| {
            let grown = size - SIZE;
            f.label(10.0, 11.0, 136.0, t!("Список изображений (до16)"));
            f.label(149.0, 11.0, 90.0, t!("Просмотр"));
            let (count, chosen) = (s.files.len(), s.chosen);
            let rows = Rows {
                count,
                text: &|n| file_name(&s.files[n].0),
                chosen: &|n| chosen == Some(n),
                main: chosen,
                reveal: false,
                marked: None,
                checks: None,
                colors: None,
                many: false,
            };
            let any = chosen.is_some();
            let items = [
                Item::Row("Поднять|U", "Ctrl+Up", None, chosen.is_some_and(|n| n > 0), Deed::Up),
                Item::Row("Опустить|D", "Ctrl+Down", None, chosen.is_some_and(|n| n + 1 < count), Deed::Down),
                Item::Line,
                Item::Row("Удалить|D", "Delete", None, any, Deed::Remove),
                Item::Line,
                Item::Row("Сброс|I", "", None, any, Deed::Clear),
            ];
            let mut wish = None;
            f.hot(&items, &mut wish);
            let mut menu = |ui: &mut Ui| tool::rows(ui, &items, &mut wish);
            let list = f.at(12.0, 26.0, 124.0, 136.0 + grown.y);
            let picked = f.c.list(t!("Изображения"), list, &rows, Some(&mut menu));
            deeds.extend(wish);
            let view = f.at(151.0, 26.0, 148.0 + grown.x, 140.0 + grown.y);
            if let Some(sheet) = &s.sheet {
                egui::Image::new(&sheet.shown).paint_at(f.c.ui, view);
            }
            f.c.ui.painter().rect_stroke(view, 0.0, Stroke::new(1.0, Color32::from_gray(130)), StrokeKind::Outside);
            f.name_in(12.0, 169.0 + grown.y, 130.0, t!("Можно перетаскивать"), Color32::BLUE);
            f.group(12.0, 201.0 + grown.y, 200.0, 48.0, t!("Внутр. размер текстуры"));
            for (n, x, sign, name) in [(0, 25.0, "↔", t!("Ширина картинки")), (1, 119.0, "↕", t!("Высота картинки"))]
            {
                f.label(x, 224.0 + grown.y, 20.0, sign);
                if let Some(v) = f.int(name, x + 23.0, 221.0 + grown.y, 48.0, s.size[n]) {
                    (s.size[n], resized) = (v, true);
                }
            }
            if f.press(212.0 + grown.x, 262.0 + grown.y, 87.0, 23.0, t!("Создать")) {
                deeds.push(Deed::Create);
            }
            if let Some((n, _)) = picked {
                s.chosen = Some(n);
            }
            dropped = f.c.ui.input_mut(|i| std::mem::take(&mut i.raw.dropped_files)).iter().map(|d| d.path().to_owned()).collect();
        });
        s.open = open;
        if resized {
            s.build(ctx);
        }
        if !dropped.is_empty() {
            self.add_pictures(ctx, dropped);
        }
        deeds.into_iter().for_each(|deed| self.picture_do(deed, ctx));
    }

    fn picture_do(&mut self, deed: Deed, ctx: &egui::Context) {
        let s = &mut self.form.frames.picture;
        let Some(at) = s.chosen.filter(|n| *n < s.files.len()).or((deed == Deed::Create).then_some(0)) else { return };
        match deed {
            Deed::Up | Deed::Down => {
                let to = if deed == Deed::Up { at.saturating_sub(1) } else { (at + 1).min(s.files.len() - 1) };
                s.files.swap(at, to);
                s.chosen = Some(to);
            }
            Deed::Remove => {
                s.files.remove(at);
                s.chosen = None;
            }
            Deed::Clear => {
                s.files.clear();
                s.chosen = None;
            }
            Deed::Create => {
                let Some(sheet) = &s.sheet else { return };
                let mut dialog = sabi_ui::files::FileDialog::new()
                    .add_filter(t!("Файлы BMP"), &["bmp"])
                    .add_filter(t!("Файлы PNG"), &["png"])
                    .add_filter(t!("Все файлы"), &["*"]);
                if let Some(dir) = s.files.first().and_then(|(p, _)| p.parent()) {
                    dialog = dialog.set_directory(dir);
                }
                if let Some(path) = dialog.save_file()
                    && let Err(e) = write(&sheet.image, &path)
                {
                    self.error = Some(t!("не удалось записать {}: {}", path.display(), e));
                }
                return;
            }
        }
        s.build(ctx);
    }
}

impl Picture {
    fn build(&mut self, ctx: &egui::Context) {
        self.sheet = joined(&self.files, self.size).map(|image| Sheet::new(ctx, PathBuf::new(), image));
    }
}

/// PNG — по расширению, всё остальное — BMP.
fn write(image: &RgbaImage, path: &Path) -> image::ImageResult<()> {
    let png = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"));
    let format = if png { image::ImageFormat::Png } else { image::ImageFormat::Bmp };
    image::DynamicImage::ImageRgba8(image.clone()).into_rgb8().save_with_format(path, format)
}

/// Средняя часть «UV наложения»: кадры, просмотр, имена и настройки.
fn panel(f: &mut Form<'_>, s: &mut Frames) {
    f.group(12.0, 93.0, 112.0, 48.0, t!("Число кадров"));
    for (x, title, on) in [(29.0, "4", false), (73.0, "16", true)] {
        if f.radio(x, 113.0, 36.0, title, s.sixteen == on) {
            s.sixteen = on;
            if s.frame > 3 && !on {
                s.frame = 0;
            }
        }
    }
    let side = if s.sixteen { 4 } else { 2 };
    let last = side * side - 1;
    f.label(174.0, 94.0, 73.0, t!("Просмотр"));
    if let Some(v) = f.int(t!("Кадр"), 248.0, 91.0, 48.0, s.frame as i32) {
        s.frame = usize::try_from(v).ok().filter(|v| *v <= last).unwrap_or(s.frame);
    }
    if f.press(300.0, 88.0, 30.0, 23.0, "<<") {
        s.frame = s.frame.saturating_sub(1);
    }
    if f.press(332.0, 88.0, 30.0, 23.0, ">>") {
        s.frame = (s.frame + 1).min(last);
    }
    let rect = f.at(198.0, 113.0, 152.0, 134.0);
    if let Some(sheet) = &s.sheet {
        let cell = 1.0 / side as f32;
        let (w, h) = sheet.image.dimensions();
        let edge = vec2(s.margin[0] as f32 / w.max(1) as f32, s.margin[1] as f32 / h.max(1) as f32);
        let at = pos2((s.frame % side) as f32 * cell, (s.frame / side) as f32 * cell) + edge;
        let part = Rect::from_min_size(at, vec2(cell, cell) - edge * 2.0);
        f.c.ui.painter().image(sheet.shown.id(), rect, part, Color32::WHITE);
    }
    f.c.ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::from_gray(130)), StrokeKind::Inside);
    f.label(10.0, 152.0, 58.0, t!("Имя"));
    f.name_in(71.0, 152.0, 110.0, t!("Без 1-го элемента!!"), Color32::RED);
    let rect = f.at(12.0, 167.0, 152.0, 202.0);
    if let Some(v) = f.area(t!("Имена кадров"), rect, &s.names) {
        s.names = v;
    }
    f.group(177.0, 253.0, 186.0, 116.0, t!("Настройки"));
    if f.check(187.0, 271.0, 172.0, t!("Применить UV"), s.map_uv) {
        s.map_uv ^= true;
    }
    if f.check(187.0, 293.0, 172.0, t!("Пропуск пустого имени"), s.skip_empty) {
        s.skip_empty ^= true;
    }
    f.when(s.map_uv, |f| {
        f.label(187.0, 319.0, 56.0, t!("Обрез↔"));
        f.label(289.0, 319.0, 17.0, "↕");
        for (n, x, name) in [(0, 243.0, t!("Обрез сбоку")), (1, 308.0, t!("Обрез сверху"))] {
            if let Some(v) = f.int(name, x, 316.0, 40.0, s.margin[n]) {
                s.margin[n] = v;
            }
        }
    });
    f.label(196.0, 346.0, 45.0, "UV+: U");
    f.label(289.0, 346.0, 17.0, "V");
    for (n, x, name) in [(0, 243.0, t!("Сдвиг U")), (1, 308.0, t!("Сдвиг V"))] {
        if let Some(v) = f.num(name, x, 343.0, 40.0, s.shift[n]) {
            s.shift[n] = v;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_fill_cells_from_the_left_corner() {
        let one = |r: u8| (PathBuf::new(), RgbaImage::from_pixel(3, 5, image::Rgba([r, 0, 0, 255])));
        let four = joined(&[one(10), one(20), one(30)], [8, 8]).unwrap();
        assert_eq!([(1, 1), (5, 1), (1, 5), (5, 5)].map(|(x, y)| four.get_pixel(x, y).0[0]), [10, 20, 30, 255]);
        let many: Vec<_> = (0..5).map(|n| one(n * 10)).collect();
        let sheet = joined(&many, [8, 8]).unwrap();
        assert_eq!([(7, 0), (0, 2), (2, 2)].map(|(x, y)| sheet.get_pixel(x, y).0[0]), [30, 40, 255]);
        assert!(joined(&many, [0, 8]).is_none());
    }
}
