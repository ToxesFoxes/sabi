//! «Просмотр текстур» прежнего вида: окна текстуры, сферы и toon выбранного материала.

use pmx_render::{PrepareOptions, TextureImage, TextureKey, load_texture, read_picture};

use super::model::{shared_toon, texture_number};
use super::tool::{Item, drop_menu, drop_rows, rows, stretch_as, sub};
use super::*;
use crate::thumbs::modified;

/// Меню, полоса кнопок и строка размера: сколько места они занимают вокруг картинки.
const ROUND: egui::Vec2 = vec2(0.0, 74.0);
/// Наименьший размер окна внутри рамки.
const LEAST: egui::Vec2 = vec2(226.0, 247.0);

/// Размер показа, пока ни одной картинки не было, в точках экрана.
const EMPTY: egui::Vec2 = vec2(256.0, 256.0);

/// Какую картинку материала показывает окно.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Role {
    Texture,
    Sphere,
    Toon,
}

/// Чем открывать картинку, если в TexEdit.txt ничего не названо.
const PAINT: &str = "mspaint.exe";

/// Программы из текста TexEdit.txt: по одной в строке, «;» начинает примечание. Хотя бы одна есть всегда.
fn editors_in(text: &str) -> Vec<String> {
    let lines = text.trim_start_matches('\u{feff}').lines().map(str::trim);
    let mut all: Vec<String> = lines.filter(|l| !l.is_empty() && !l.starts_with(';')).map(str::to_owned).collect();
    if all.is_empty() {
        all.push(PAINT.to_owned());
    }
    all
}

/// Имя программы для меню: без папки и расширения.
fn program_name(program: &str) -> &str {
    let file = program.rsplit(['\\', '/']).next().unwrap_or(program);
    file.rsplit_once('.').map_or(file, |(name, _)| name)
}

const ROLES: [Role; 3] = [Role::Texture, Role::Sphere, Role::Toon];

#[derive(Clone, PartialEq)]
enum Source {
    None,
    File(PathBuf),
    Shared(u8),
}

/// Прочитанная картинка и её размер.
type Picture = Option<(egui::TextureHandle, egui::Vec2)>;

#[derive(Default)]
struct Viewer {
    open: bool,
    /// Файл, открытый вместо картинки материала.
    other: Option<PathBuf>,
    /// Материал и его картинка, для которых окно настроено.
    of: Option<(usize, Source)>,
    picture: Option<(Source, Option<std::time::SystemTime>, Picture)>,
    /// Размер, в который картинка растянута на экране: он остаётся, пока его не сменят.
    size: egui::Vec2,
    /// Собственный размер картинки, показанной последней: от него считается масштаб.
    full: Option<egui::Vec2>,
    /// Размер, который окно должно принять в этом кадре.
    wanted: Option<egui::Vec2>,
}

pub(in crate::app) struct Viewers {
    all: [Viewer; 3],
    auto: [bool; 3],
    /// Программы для правки картинок из TexEdit.txt.
    editors: Vec<String>,
}

impl Default for Viewers {
    fn default() -> Self {
        Self { all: Default::default(), auto: [true; 3], editors: Vec::new() }
    }
}

#[derive(Clone, Copy)]
enum Press {
    Open,
    Apply,
    Edit,
    /// Открыть программой с этим номером.
    EditIn(usize),
    Auto,
    Any,
    Scale(f32),
}

impl App {
    pub(in crate::app) fn viewer_shown(&self, role: Role) -> bool {
        self.form.viewers.all[role as usize].open
    }

    pub(in crate::app) fn toggle_viewer(&mut self, role: Role) {
        let viewer = &mut self.form.viewers.all[role as usize];
        // Открытое заново окно показывает материал, а не файл, который смотрели раньше; размер показа прежний.
        *viewer = Viewer { open: !viewer.open, size: viewer.size, full: viewer.full, ..Viewer::default() };
        if viewer.open {
            self.form.viewers.editors = self.picture_editors();
        }
    }

    /// Программы из TexEdit.txt рядом с настройками. Файла ещё нет — он появляется с одним Paint, как у старого редактора.
    fn picture_editors(&self) -> Vec<String> {
        let path = self.data_folder.as_ref().map(|folder| folder.join("TexEdit.txt"));
        if let Some(path) = path.as_ref().filter(|path| !path.exists()) {
            let text = format!(
                ";{}\r\n{PAINT}\r\n;C:\\Program Files\\Paint.NET\\PaintDotNet.exe\r\n",
                t!("Программ может быть несколько, по одной в строке")
            );
            let _ = std::fs::write(path, text);
        }
        let bytes = path.and_then(|path| std::fs::read(path).ok()).unwrap_or_default();
        editors_in(&mmd_format::text::decode_any(&bytes))
    }

    pub(in crate::app) fn close_viewers(&mut self) {
        self.form.viewers.all = Default::default();
    }

    /// Картинка выбранного материала для окна.
    fn viewed(&self, role: Role) -> Option<(usize, Source)> {
        let model = self.model.as_ref()?;
        let p = model.doc.pmx();
        let n = model.selection.material.primary()?;
        let m = p.materials.get(n)?;
        let index = match (role, m.toon) {
            (Role::Texture, _) => m.texture,
            (Role::Sphere, _) => m.sphere,
            (Role::Toon, pmx::Toon::Texture(i)) => i,
            (Role::Toon, pmx::Toon::Shared(i)) => return Some((n, Source::Shared(i))),
        };
        let name = item(&p.textures, index).filter(|name| !name.is_empty());
        Some((n, name.map_or(Source::None, |name| Source::File(model.base_dir().join(name)))))
    }

    pub(in crate::app) fn old_textures(&mut self, ctx: &egui::Context) {
        if !self.legacy() {
            return;
        }
        for role in ROLES {
            if self.form.viewers.all[role as usize].open {
                self.old_texture(role, ctx);
            }
        }
    }

    fn old_texture(&mut self, role: Role, ctx: &egui::Context) {
        let of = self.viewed(role);
        let options = self.prepare_options();
        let mut viewer = std::mem::take(&mut self.form.viewers.all[role as usize]);
        let fresh = viewer.of != of;
        if fresh {
            (viewer.other, viewer.of) = (None, of.clone());
        }
        let own = of.map_or(Source::None, |of| of.1);
        let source = viewer.other.clone().map_or(own, Source::File);
        let changed = viewer.load(ctx, &source, &options);
        let full = viewer.picture.as_ref().and_then(|p| p.2.as_ref()).map(|p| p.1);
        let auto = self.form.viewers.auto[role as usize];
        viewer.full = full.or(viewer.full);
        if viewer.size == egui::Vec2::ZERO {
            viewer.resize(EMPTY / ctx.pixels_per_point(), auto);
        }
        // Без картинки или без подгонки размер остаётся прежним, и новая картинка растягивается в него.
        if (fresh || changed)
            && auto
            && let Some(full) = full
        {
            let screen = ctx.input(|i| i.viewport().monitor_size).unwrap_or(vec2(1280.0, 800.0));
            let full = full / ctx.pixels_per_point();
            let mut scale = 1.0;
            // Большая картинка уменьшается вдвое, пока окно с ней не поместится на экране.
            while scale > 0.001 && {
                let whole = full * scale + ROUND;
                whole.x >= screen.x || whole.y >= screen.y
            } {
                scale *= 0.5;
            }
            viewer.resize(full * scale, auto);
        }
        // Обычный toon лежит не в модели: менять и править его негде.
        let own = !matches!(source, Source::Shared(_));
        let file = matches!(&source, Source::File(path) if path.is_file());
        let (mut open, mut wish) = (true, None);
        let title = match role {
            Role::Texture => t!("Просмотр текстур - Текстура"),
            Role::Sphere => t!("Просмотр текстур - Сфера"),
            Role::Toon => t!("Просмотр текстур - Toon"),
        };
        let editors = self.form.viewers.editors.clone();
        let first = (viewer.size + ROUND).max(LEAST);
        stretch_as(ctx, title, title, (first, LEAST), viewer.wanted.take(), &mut open, |f, size| {
            use Press::*;
            let head = [
                Item::Row("Открыть|O", "Ctrl+O", None, own, Open),
                Item::Line,
                Item::Row("Применить текстуру|C", "Ctrl+P", None, own, Apply),
            ];
            let edit = [Item::Row("Открыть в редакторе|E", "Ctrl+E", None, own && file, Edit)];
            let look = [Item::Row("Подогнать размер окна|A", "", Some(auto), true, Auto), Item::Line];
            let sizes = [
                Item::Row("Другой…|S", "", None, true, Any),
                Item::Line,
                Item::Row("100%|0", "", None, true, Scale(1.0)),
                Item::Row("50%|1", "", None, true, Scale(0.5)),
                Item::Row("25%|2", "", None, true, Scale(0.25)),
                Item::Line,
                Item::Row("200%|3", "", None, true, Scale(2.0)),
                Item::Row("400%|4", "", None, true, Scale(4.0)),
            ];
            f.menus(size.x, |ui| {
                drop_rows(ui, "Файл|F", &head, &mut wish);
                drop_menu(ui, "Правка|E", |ui| {
                    rows(ui, &edit, &mut wish);
                    if editors.len() < 2 {
                        return;
                    }
                    ui.separator();
                    for (n, program) in editors.iter().enumerate() {
                        let row = sabi_ui::menu::Row {
                            name: program_name(program),
                            key: None,
                            keys: "",
                            on: None,
                            enabled: own && file,
                            gap: " ",
                        };
                        if sabi_ui::menu::row(ui, row).clicked() {
                            wish = Some(EditIn(n));
                            ui.close();
                        }
                    }
                });
                drop_menu(ui, "Вид|V", |ui| {
                    rows(ui, &look, &mut wish);
                    sub(ui, "Размер|S", |ui| rows(ui, &sizes, &mut wish));
                });
            });
            f.hot(&head, &mut wish);
            f.hot(&edit, &mut wish);
            let mut x = 4.0;
            let sized = |share: &str| t!("Задать размер ({})", share);
            for (title, w, tip, what) in [
                (t!("Размер:"), 48.0, t!("Выбрать размер...").to_owned(), Any),
                ("100%", 38.0, sized("100%"), Scale(1.0)),
                ("50%", 32.0, sized("50%"), Scale(0.5)),
                ("200%", 38.0, sized("200%"), Scale(2.0)),
                (t!("Применить"), 60.0, t!("Применить текстуру").to_owned(), Apply),
            ] {
                let last = matches!(what, Apply);
                if last {
                    let line = f.at(x + 1.0, 28.0, 1.0, 18.0);
                    f.c.ui.painter().rect_filled(line, 0.0, Color32::from_gray(200));
                    x += 4.0;
                }
                f.when(!last || own, |f| {
                    if f.press(x, 27.0, w, 21.0, title) {
                        wish = Some(what);
                    }
                    if let Some(button) = f.c.last.take() {
                        button.on_hover_text(tip);
                    }
                });
                x += w + 1.0;
            }
            let area = f.at(0.0, 51.0, size.x, size.y - ROUND.y);
            let mut child = f.c.ui.new_child(egui::UiBuilder::new().id_salt("картинка").max_rect(area));
            child.set_clip_rect(area.intersect(f.c.ui.clip_rect()));
            if let Some((_, _, Some((picture, _)))) = &viewer.picture {
                egui::ScrollArea::both().auto_shrink(false).show(&mut child, |ui| {
                    ui.add(egui::Image::new(picture).fit_to_exact_size(viewer.size).alt_text(t!("Картинка текстуры")));
                });
            }
            let told = full.map_or_else(|| "-".to_owned(), |s| format!("{} x {}", s.x, s.y));
            f.label(4.0, size.y - 18.0, size.x - 8.0, &told);
            if own && let Some(path) = f.c.ui.input(|i| i.raw.dropped_files.first().map(|d| d.path().to_owned())) {
                viewer.show(ctx, path);
            }
        });
        viewer.open = open;
        let full = viewer.full.unwrap_or(EMPTY) / ctx.pixels_per_point();
        match wish {
            Some(Press::Scale(k)) => viewer.resize(full * k, auto),
            Some(Press::Auto) => self.form.viewers.auto[role as usize] ^= true,
            Some(Press::Any) => self.enter_in("Выберите масштаб %", 194.0, "100".to_owned(), move |a, text| {
                let Ok(percent) = text.trim().replace(',', ".").parse::<f32>() else { return };
                if percent > 0.0 && percent.is_finite() {
                    a.form.viewers.all[role as usize].resize(full * (percent / 100.0).min(64.0), auto);
                }
            }),
            Some(press @ (Press::Edit | Press::EditIn(_))) => {
                let n = if let Press::EditIn(n) = press { n } else { 0 };
                if let (Source::File(path), Some(program)) = (&source, editors.get(n)) {
                    self.edit_picture_in(program, path);
                }
            }
            Some(Press::Open) => {
                if let Some(path) = sabi_ui::files::FileDialog::new().add_filter(t!("Все файлы"), &["*"]).pick_file() {
                    viewer.show(ctx, path);
                }
            }
            Some(Press::Apply) => {
                if let Some(path) = viewer.other.clone() {
                    self.confirm(t!("Сменить текстуру материала на показанную?"), ctx, move |a, _| {
                        a.apply_viewed(role, &path)
                    });
                }
            }
            None => {}
        }
        self.form.viewers.all[role as usize] = viewer;
    }

    /// Показанный файл становится картинкой выбранного материала.
    fn apply_viewed(&mut self, role: Role, path: &Path) {
        let Some(model) = &mut self.model else { return };
        let Some(n) = model.selection.material.primary() else { return };
        let name = path.strip_prefix(model.base_dir()).unwrap_or(path).to_string_lossy().into_owned();
        let label = match role {
            Role::Texture => "Текстура материала",
            Role::Sphere => "Сфера материала",
            Role::Toon => "Toon материала",
        };
        model.doc.edit(label, Sections::MATERIALS | Sections::TEXTURES, |p| {
            let index = if role == Role::Toon && shared_toon(&name).is_some() { -1 } else { texture_number(p, &name) };
            let m = &mut p.materials[n];
            match role {
                Role::Texture => m.texture = index,
                Role::Sphere => {
                    m.sphere = index;
                    match path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase().as_str() {
                        "sph" => m.sphere_mode = pmx::SphereMode::Multiply,
                        "spa" => m.sphere_mode = pmx::SphereMode::Add,
                        _ => {}
                    }
                }
                Role::Toon => m.toon = shared_toon(&name).map_or(pmx::Toon::Texture(index), pmx::Toon::Shared),
            }
        });
    }
}

impl Viewer {
    /// Показать этот файл вместо картинки материала. Не картинка ничего не меняет.
    fn show(&mut self, ctx: &egui::Context, path: PathBuf) {
        let most = ctx.input(|i| i.max_texture_side);
        if read_picture(&path).is_ok_and(|image| image.width.max(image.height) as usize <= most) {
            self.other = Some(path);
        }
    }

    fn resize(&mut self, size: egui::Vec2, auto: bool) {
        self.size = size.max(vec2(1.0, 1.0));
        self.wanted = auto.then(|| (self.size + ROUND).max(LEAST));
    }

    /// Прочитать картинку, если показать надо другую или файл изменился. `true` — теперь она другая.
    fn load(&mut self, ctx: &egui::Context, source: &Source, options: &PrepareOptions) -> bool {
        let stamp = if let Source::File(path) = source { modified(path) } else { None };
        let same = self.picture.as_ref().is_some_and(|(s, _, _)| s == source);
        if same && self.picture.as_ref().is_some_and(|p| p.1 == stamp) {
            return false;
        }
        let read: Option<TextureImage> = match source {
            Source::None => None,
            Source::File(path) => read_picture(path).ok(),
            Source::Shared(n) => load_texture(&Pmx::default(), Path::new(""), options, TextureKey::SharedToon(*n)).ok(),
        };
        let made = read.and_then(|image| {
            let size = [image.width as usize, image.height as usize];
            let pixels = image.mips.first().filter(|p| p.len() == size[0] * size[1] * 4)?;
            let most = ctx.input(|i| i.max_texture_side);
            if size[0].max(size[1]) > most {
                return None;
            }
            let picture = egui::ColorImage::from_rgba_unmultiplied(size, pixels);
            Some((ctx.load_texture("просмотр", picture, egui::TextureOptions::LINEAR), vec2(size[0] as f32, size[1] as f32)))
        });
        self.picture = Some((source.clone(), stamp, made));
        !same
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_of_editors_is_read_as_the_old_editor_read_it() {
        let text = "\u{feff};примечание\r\n  C:\\Paint.NET\\PaintDotNet.exe \r\n\r\n;gimp.exe\r\nmspaint.exe\r\n";
        let all = editors_in(text);
        assert_eq!(all, ["C:\\Paint.NET\\PaintDotNet.exe", "mspaint.exe"]);
        assert_eq!(all.iter().map(|p| program_name(p)).collect::<Vec<_>>(), ["PaintDotNet", "mspaint"]);
        assert_eq!(editors_in(";пусто"), [PAINT]);
    }

    #[test]
    fn a_small_picture_does_not_squeeze_the_window() {
        let mut viewer = Viewer::default();
        viewer.resize(vec2(16.0, 16.0), true);
        assert_eq!(viewer.wanted, Some(vec2(226.0, 247.0)));
    }
}
