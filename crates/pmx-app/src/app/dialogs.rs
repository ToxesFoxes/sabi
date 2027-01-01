//! Окна инструментов: параметры отображения, выбора и объекта, маскировка,
//! наборы выбора, построение, объёмный текст, перенос из другой модели,
//! просмотр текстур.

use pmx_doc::primitive::{FigureOptions, text};
use pmx_doc::take::{Take, take};
use pmx_render::glam::Mat3;

use super::select::KINDS;
use super::*;
use crate::props::{grid, number_row, reference_row, section, vector_row};
use crate::sets::SelectionSet;
use crate::settings::Display;

/// Относительно чего вращают и растягивают.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pivot {
    #[default]
    Selection,
    Origin,
    Custom,
}

/// Состояние окон. Значения полей сохраняются между открытиями.
pub(super) struct Dialogs {
    pub display: bool,
    pub select: bool,
    pub mask: bool,
    pub object: bool,
    pub sets: bool,
    pub build: bool,
    pub text: bool,
    pub texture: bool,
    /// Окна только прежнего вида: рисование веса и ползунки морфов.
    pub paint: bool,
    pub morphs: bool,
    pub poses: bool,
    pub frames: bool,
    pub copy_uv: bool,
    pub decal: bool,
    pivot: Pivot,
    pub custom: [f32; 3],
    pub shift: [f32; 3],
    pub turn: [f32; 3],
    pub factors: [f32; 3],
    /// Повторять преобразование с другой стороны модели.
    pub mirrored: bool,
    pub memory: Option<[f32; 3]>,
    set_name: String,
    pub letters: String,
    pub font: Option<PathBuf>,
    pub height: f32,
    pub depth: f32,
    pub place: [f32; 3],
    take: Option<(PathBuf, Pmx, Take)>,
    pub shown: usize,
    pub zoom: f32,
    pub pictures: Thumbs,
}

impl Default for Dialogs {
    fn default() -> Self {
        Self {
            display: false,
            select: false,
            mask: false,
            object: false,
            sets: false,
            build: false,
            text: false,
            texture: false,
            paint: false,
            morphs: false,
            poses: false,
            frames: false,
            copy_uv: false,
            decal: false,
            pivot: Pivot::default(),
            custom: [0.0; 3],
            shift: [0.0; 3],
            turn: [0.0; 3],
            factors: [1.0; 3],
            mirrored: false,
            memory: None,
            set_name: String::new(),
            letters: "PMX".to_owned(),
            font: None,
            height: 2.0,
            depth: 0.4,
            place: [0.0, 10.0, -2.0],
            take: None,
            shown: 0,
            zoom: 1.0,
            pictures: Thumbs::with_limit(4096),
        }
    }
}

impl Dialogs {
    /// Выбранный шрифт, а пока не выбирали — системный.
    pub fn usual_font(&mut self) -> Option<PathBuf> {
        self.font = self.font.take().or_else(system_font);
        self.font.clone()
    }

    pub fn choose_font(&mut self) {
        let mut dialog = sabi_ui::files::FileDialog::new().add_filter(t!("Шрифты"), &["ttf", "otf", "ttc"]);
        if let Some(folder) = self.font.as_deref().and_then(Path::parent) {
            dialog = dialog.set_directory(folder);
        }
        self.font = dialog.pick_file().or(self.font.take());
    }
}

pub(super) fn window<'a>(title: &'a str, open: &'a mut bool) -> crate::pane::Window<'a> {
    // Место зависит от названия: окна, открытые вместе, не ложатся точно друг на друга.
    let shift = (title.chars().map(|c| c as u32).sum::<u32>() % 7) as f32;
    let place = egui::pos2(430.0 + shift * 55.0, 120.0 + shift * 32.0);
    crate::pane::Window::new(title).open(open).resizable(true).default_pos(place).default_width(340.0)
}

/// Шрифт, который наверняка есть в системе и содержит японские знаки, если они там есть.
fn system_font() -> Option<PathBuf> {
    let known = [
        "C:/Windows/Fonts/meiryo.ttc",
        "C:/Windows/Fonts/msgothic.ttc",
        "C:/Windows/Fonts/arial.ttf",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    known.iter().map(PathBuf::from).find(|f| f.is_file())
}

/// То же преобразование, отражённое относительно плоскости X = 0.
pub(super) fn reflected(transform: &Transform) -> Transform {
    let flip = |v: Vec3| Vec3::new(-v.x, v.y, v.z);
    match *transform {
        Transform::Move(delta) => Transform::Move(flip(delta)),
        Transform::Rotate { pivot, rotation: r } => {
            Transform::Rotate { pivot: flip(pivot), rotation: Quat::from_xyzw(r.x, -r.y, -r.z, r.w) }
        }
        Transform::Scale { pivot, basis, factors } => {
            let mirror = Mat3::from_diagonal(Vec3::new(-1.0, 1.0, 1.0));
            Transform::Scale { pivot: flip(pivot), basis: mirror * basis * mirror, factors }
        }
    }
}

/// Вершины, стоящие зеркально к выбранным; сами выбранные не повторяются.
pub(super) fn mirrored_vertices(pmx: &Pmx, chosen: &[usize], tolerance: f32) -> Vec<usize> {
    let cell = |p: [f32; 3]| p.map(|v| (v / tolerance).round() as i64);
    let mut wanted = std::collections::HashSet::new();
    for v in chosen {
        let [x, y, z] = pmx.vertices[*v].position;
        let [x, y, z] = cell([-x, y, z]);
        for k in 0..27 {
            wanted.insert([x + k % 3 - 1, y + k / 3 % 3 - 1, z + k / 9 - 1]);
        }
    }
    let own: std::collections::HashSet<usize> = chosen.iter().copied().collect();
    (0..pmx.vertices.len()).filter(|v| !own.contains(v) && wanted.contains(&cell(pmx.vertices[*v].position))).collect()
}

impl App {
    /// `owner` — 3D-окно, за которым едут его окна.
    pub(super) fn dialogs_ui(&mut self, ctx: &egui::Context, owner: egui::ViewportId) {
        use crate::pane::owned;
        owned(ctx, Some(owner));
        self.display_ui(ctx);
        self.select_ui(ctx);
        self.mask_ui(ctx);
        self.object_ui(ctx);
        self.sets_ui(ctx);
        self.build_ui(ctx);
        self.old_paint(ctx);
        owned(ctx, Some(egui::ViewportId::ROOT));
        self.texture_ui(ctx);
        self.old_textures(ctx);
        owned(ctx, None);
        self.text_ui(ctx);
        self.take_ui(ctx);
        self.old_morphs(ctx);
        self.old_shaping(ctx);
        self.old_little(ctx);
        self.classic_ui(ctx);
    }

    /// Окна, которым нужна модель, закрываются вместе с ней.
    fn shown(open: bool, model: &Option<OpenModel>) -> bool {
        open && model.is_some()
    }

    fn display_ui(&mut self, ctx: &egui::Context) {
        self.old_shadow_ui(ctx);
        self.old_mip_ui(ctx);
        if !self.dialogs.display {
            return;
        }
        if self.legacy() {
            return self.old_display(ctx);
        }
        let mut open = true;
        let mut next = self.settings.clone();
        let d = next.show_mut();
        let dark = ctx.style_of(ctx.theme()).visuals.dark_mode;
        window(t!("Параметры отображения"), &mut open).show(ctx, |ui| {
            let color = |ui: &mut egui::Ui, label: &str, value: &mut [f32; 3]| {
                ui.label(label);
                ui.color_edit_button_rgb(value);
                ui.end_row();
            };
            grid(ui, "отображение", |ui| {
                let mut background = crate::theme::view_background(&self.settings, dark);
                let before = background;
                color(ui, t!("Цвет фона"), &mut background);
                if background != before {
                    d.background = Some(background);
                }
                color(ui, t!("Цвет света"), &mut d.light_color);
                if let Some(v) = vector_row(ui, t!("Направление света"), d.light, 0.01, 1.0) {
                    d.light = v;
                }
                if let Some(v) = number_row(ui, t!("Угол обзора, °"), d.fov, 0.2, 5.0..=120.0) {
                    d.fov = v;
                }
                if let Some(v) = number_row(ui, t!("Размер точек"), d.dot_size, 0.05, 1.0..=20.0) {
                    d.dot_size = v;
                }
                if let Some(v) = number_row(ui, t!("Размер выбранных точек"), d.mark_size, 0.05, 1.0..=40.0) {
                    d.mark_size = v;
                }
                if let Some(v) = number_row(ui, t!("Размер костей"), d.bone_size, 0.1, 6.0..=40.0) {
                    d.bone_size = v;
                }
                if let Some(v) = number_row(ui, t!("Длина нормалей"), d.normal_length, 0.005, 0.01..=10.0) {
                    d.normal_length = v;
                }
                if let Some(v) = number_row(ui, t!("Толщина контура"), d.edge_scale, 0.01, 0.1..=10.0) {
                    d.edge_scale = v;
                }
                color(ui, t!("Цвет рёбер"), &mut d.wire_color);
            });
            ui.checkbox(&mut d.points, t!("Вершины точками"));
            ui.checkbox(&mut d.hidden_bones, t!("Скрытые кости"));
            ui.checkbox(&mut d.wire, t!("Рёбра граней поверх"));
            ui.add_enabled(d.wire, egui::Checkbox::new(&mut d.wire_only, t!("Только рёбра, без поверхности")));
            ui.checkbox(&mut d.normals, t!("Нормали отрезками"));
            ui.checkbox(&mut d.ground_shadow, t!("Тень на полу"));
            ui.checkbox(&mut d.self_shadow, t!("Своя тень модели"));
            ui.checkbox(&mut self.show_edges, t!("Контур"));
            ui.checkbox(&mut self.show_grid, t!("Сетка пола"));
            ui.add_space(4.0);
            if ui.button(t!("Вернуть обычные")).clicked() {
                *d = Display::default();
            }
        });
        self.dialogs.display = open;
        if next != self.settings {
            self.change_settings(next, ctx);
        }
    }

    fn select_ui(&mut self, ctx: &egui::Context) {
        if !self.dialogs.select {
            return;
        }
        if self.legacy() {
            return self.old_select(ctx);
        }
        let mut open = true;
        window(t!("Параметры выбора"), &mut open).resizable(false).show(ctx, |ui| {
            ui.checkbox(&mut self.vertex_tools.facing_only, t!("Только обращённые к камере"));
            grid(ui, "выбор", |ui| {
                if let Some(v) = number_row(ui, t!("Радиус круга"), self.view.radius, 0.5, 2.0..=500.0) {
                    self.view.radius = v;
                }
                if let Some(v) = number_row(ui, t!("Щелчок берёт не дальше, точек"), self.settings.mouse.reach, 0.1, 2.0..=60.0)
                {
                    self.settings.mouse.reach = v;
                }
            });
            ui.weak(t!("Shift добавляет к выбранному, Ctrl убирает."));
        });
        self.dialogs.select = open;
        if !open {
            self.store_settings();
        }
    }

    fn mask_ui(&mut self, ctx: &egui::Context) {
        if !Self::shown(self.dialogs.mask, &self.model) {
            return;
        }
        if self.legacy() {
            return self.old_mask(ctx);
        }
        let (mut open, mut wish, mut asked) = (true, None, Vec::new());
        window(t!("Маскировка"), &mut open).show(ctx, |ui| {
            ui.weak(t!("Скрытое не рисуется и не выбирается; в модели ничего не меняется."));
            ui.horizontal_wrapped(|ui| {
                for title in ["Скрыть выбранное", "Показать только выбранное", "Обратить скрытое", "Показать всё скрытое"]
                {
                    if ui.button(crate::i18n::tr(title)).clicked() {
                        wish = Some(title);
                    }
                }
            });
            section(ui, t!("Материалы"));
            let Some(model) = &mut self.model else { return };
            let mut solo = None;
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for (i, material) in model.doc.pmx().materials.iter().enumerate() {
                    let Some(hidden) = model.hidden.get_mut(i) else { break };
                    let picked = &mut model.selection.material;
                    ui.horizontal(|ui| {
                        let mut shown = !*hidden;
                        let title = egui::RichText::new(format!("{i}: {}", material.name));
                        let title = if picked.contains(i) { title.strong().underline() } else { title };
                        let check = ui.checkbox(&mut shown, title);
                        if check.changed() {
                            *hidden = !shown;
                        }
                        crate::panels::row_menu(&check, picked, i, &mut |ui| menus::of_mask(ui, &mut asked));
                        if ui.small_button(t!("только он")).clicked() {
                            solo = Some(i);
                        }
                    });
                }
            });
            if let Some(solo) = solo {
                model.hidden.iter_mut().enumerate().for_each(|(i, hidden)| *hidden = i != solo);
            }
        });
        self.dialogs.mask = open;
        self.grant(asked, ctx);
        if let Some(title) = wish {
            self.run_command(title, ctx);
        }
    }

    /// Середина того, что держит манипулятор.
    pub(super) fn selection_centre(&self) -> Option<Vec3> {
        let model = self.model.as_ref()?;
        Some(self.gizmo.grab(self.view_tab(), model)?.pivot())
    }

    /// Преобразовать выбранное; с `mirrored` — и парное ему с другой стороны.
    pub(super) fn transform_selected(&mut self, transform: &Transform, mirrored: bool) -> bool {
        let tab = self.view_tab();
        let other = if mirrored { self.opposite() } else { None };
        let Some(model) = &mut self.model else { return false };
        let Some(grab) = self.gizmo.grab(tab, model) else { return false };
        model.doc.edit(grab.label(transform), grab.sections(), |p| {
            grab.apply(p, transform);
            if let Some(other) = &other {
                other.apply(p, &reflected(transform));
            }
        });
        true
    }

    /// Стоящее зеркально к выбранному: вершины и кости.
    pub(super) fn opposite(&self) -> Option<transform::Grab> {
        let model = self.model.as_ref()?;
        let pmx = model.doc.pmx();
        match self.view_tab() {
            Tab::Vertices | Tab::Faces => transform::Grab::vertices(pmx, &mirrored_vertices(pmx, &model.selected_vertices(), 0.005)),
            Tab::Bones => {
                let chosen = model.selection.bone.all();
                let pairs = chosen.iter().filter_map(|b| ops::skeleton::mirrored_bone(pmx, *b)).filter(|b| !chosen.contains(b));
                transform::Grab::bones(pmx, &pairs.collect::<Vec<_>>(), self.gizmo.with_children)
            }
            _ => None,
        }
    }

    fn object_ui(&mut self, ctx: &egui::Context) {
        if !Self::shown(self.dialogs.object, &self.model) {
            return;
        }
        if self.legacy() {
            return self.old_object(ctx);
        }
        let centre = self.selection_centre();
        let (mut open, mut wish) = (true, None);
        let d = &mut self.dialogs;
        window(t!("Параметры объекта"), &mut open).resizable(false).show(ctx, |ui| {
            let Some(centre) = centre else {
                ui.label(t!("Выберите вершины, кости, тела или соединения."));
                return;
            };
            grid(ui, "место объекта", |ui| {
                if let Some(v) = vector_row(ui, t!("Середина"), centre.into(), 0.01, 1.0) {
                    wish = Some(Transform::Move(Vec3::from(v) - centre));
                }
            });
            ui.horizontal(|ui| {
                if ui.button(t!("Запомнить место")).clicked() {
                    d.memory = Some(centre.into());
                }
                let back = ui.add_enabled(d.memory.is_some(), egui::Button::new(t!("Поставить туда")));
                if let (true, Some(at)) = (back.clicked(), d.memory) {
                    wish = Some(Transform::Move(Vec3::from(at) - centre));
                }
            });
            section(ui, t!("Преобразовать"));
            ui.horizontal(|ui| {
                for (pivot, title) in
                    [(Pivot::Selection, t!("от середины")), (Pivot::Origin, t!("от нуля")), (Pivot::Custom, t!("от точки"))]
                {
                    ui.selectable_value(&mut d.pivot, pivot, title);
                }
            });
            grid(ui, "преобразование", |ui| {
                if d.pivot == Pivot::Custom
                    && let Some(v) = vector_row(ui, t!("Точка"), d.custom, 0.01, 1.0)
                {
                    d.custom = v;
                }
                if let Some(v) = vector_row(ui, t!("Сдвиг"), d.shift, 0.01, 1.0) {
                    d.shift = v;
                }
                if let Some(v) = vector_row(ui, t!("Поворот, °"), d.turn, 0.5, 1.0) {
                    d.turn = v;
                }
                if let Some(v) = vector_row(ui, t!("Растяжение"), d.factors, 0.01, 1.0) {
                    d.factors = v;
                }
            });
            ui.checkbox(&mut d.mirrored, t!("И с другой стороны"))
                .on_hover_text(t!("Зеркально повторить для вершин и костей, парных выбранным"));
            let pivot = match d.pivot {
                Pivot::Selection => centre,
                Pivot::Origin => Vec3::ZERO,
                Pivot::Custom => d.custom.into(),
            };
            ui.horizontal(|ui| {
                if ui.button(t!("Сдвинуть")).clicked() {
                    wish = Some(Transform::Move(d.shift.into()));
                }
                if ui.button(t!("Повернуть")).clicked() {
                    let rotation = Quat::from_mat3(&transform::euler_matrix(d.turn.map(f32::to_radians)));
                    wish = Some(Transform::Rotate { pivot, rotation });
                }
                if ui.button(t!("Растянуть")).clicked() {
                    wish = Some(Transform::Scale { pivot, basis: Mat3::IDENTITY, factors: d.factors.into() });
                }
            });
        });
        self.dialogs.object = open;
        if let Some(transform) = wish {
            self.transform_selected(&transform, self.dialogs.mirrored);
        }
    }

    fn sets_ui(&mut self, ctx: &egui::Context) {
        if !Self::shown(self.dialogs.sets, &self.model) {
            return;
        }
        if self.legacy() {
            return self.old_guide(ctx);
        }
        let mut open = true;
        let (mut save, mut load, mut chosen) = (false, false, None);
        let Some(model) = &mut self.model else { return };
        let name = &mut self.dialogs.set_name;
        window(t!("Наборы выбора"), &mut open).show(ctx, |ui| {
            ui.weak(t!("Набор запоминает номера выбранных вершин, костей, тел и прочего. После удаления вершин номера сдвигаются."));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(name).hint_text(t!("Имя набора")).desired_width(170.0));
                if ui.button(t!("Запомнить выбранное")).clicked() {
                    let title = if name.trim().is_empty() { t!("Набор {}", model.sets.len() + 1) } else { std::mem::take(name) };
                    let set = SelectionSet::take(model, title);
                    model.sets.push(set);
                }
            });
            let mut remove = None;
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                for (i, set) in model.sets.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.button(set.name.as_str()).on_hover_text(t!("Выбрать только это")).clicked() {
                            chosen = Some((i, SelectMode::Replace));
                        }
                        if ui.small_button("+").on_hover_text(t!("Добавить к выбранному")).clicked() {
                            chosen = Some((i, SelectMode::Add));
                        }
                        if ui.small_button("−").on_hover_text(t!("Убрать из выбранного")).clicked() {
                            chosen = Some((i, SelectMode::Remove));
                        }
                        ui.weak(set.count().to_string());
                        if ui.small_button(t!("Забыть")).clicked() {
                            remove = Some(i);
                        }
                    });
                }
            });
            if let Some(i) = remove {
                model.sets.remove(i);
            }
            ui.horizontal(|ui| {
                save = ui.add_enabled(!model.sets.is_empty(), egui::Button::new(t!("Сохранить в файл…"))).clicked();
                load = ui.button(t!("Открыть файл…")).clicked();
            });
        });
        if let Some((i, mode)) = chosen {
            let set = model.sets[i].clone();
            set.apply(model, mode);
        }
        self.dialogs.sets = open;
        self.sets_files(save, load);
    }

    /// Спросить файл и сохранить в него наборы или открыть их.
    pub(super) fn sets_files(&mut self, save: bool, load: bool) {
        let dialog = || sabi_ui::files::FileDialog::new().add_filter(t!("Наборы выбора"), &["json"]);
        if save && let Some(path) = dialog().set_file_name("selection.json").save_file() {
            self.save_sets(&path);
        }
        if load && let Some(path) = dialog().pick_file() {
            self.load_sets(&path);
        }
    }

    pub fn save_sets(&mut self, path: &Path) {
        let Some(model) = &self.model else { return };
        let bytes = serde_json::to_vec_pretty(&model.sets).map_err(std::io::Error::other);
        match bytes.and_then(|bytes| std::fs::write(path, bytes)) {
            Ok(()) => self.say(t!("Сохранено: {}", file_name(path))),
            Err(e) => self.error = Some(format!("{}: {e}", file_name(path))),
        }
    }

    pub fn load_sets(&mut self, path: &Path) {
        let read = std::fs::read(path).map_err(|e| e.to_string());
        let sets = read.and_then(|bytes| serde_json::from_slice::<Vec<SelectionSet>>(&bytes).map_err(|e| e.to_string()));
        match (sets, &mut self.model) {
            (Ok(sets), Some(model)) => model.sets.extend(sets),
            (Err(e), _) => self.error = Some(format!("{}: {e}", file_name(path))),
            _ => {}
        }
    }

    fn build_ui(&mut self, ctx: &egui::Context) {
        if !Self::shown(self.dialogs.build, &self.model) {
            self.view.build = None;
            self.close_build();
            // Режим живёт и без окна, но не без модели.
            if self.model.is_none() {
                self.switch_builder(false);
            }
            return;
        }
        if self.legacy() {
            return self.old_build(ctx);
        }
        let mut open = true;
        let view = &mut self.view;
        window(t!("Построение щелчками"), &mut open).resizable(false).show(ctx, |ui| {
            let before = view.build;
            ui.radio_value(&mut view.build, Some(Build::Faces), t!("Грани: каждые три щелчка — грань"));
            ui.radio_value(&mut view.build, Some(Build::Bones), t!("Кости цепочкой: каждый щелчок — следующая кость"));
            ui.radio_value(&mut view.build, None, t!("Не строить: мышь выбирает"));
            if before != view.build {
                view.corners.clear();
            }
            ui.separator();
            ui.checkbox(&mut view.snap, t!("Брать готовую вершину, если щелчок рядом с ней"));
            ui.checkbox(&mut view.strip, t!("Продолжать полосой: следующей грани хватает одной точки"));
            if ui.button(t!("Начать заново")).clicked() {
                view.corners.clear();
            }
            ui.weak(t!("Точка ставится на поверхность под указателем, а мимо модели — в плоскость экрана. Грани попадают в выбранный материал, первая кость становится потомком выбранной."));
        });
        self.dialogs.build = open;
        if !open {
            (self.view.build, self.view.corners) = (None, Vec::new());
        }
    }

    fn text_ui(&mut self, ctx: &egui::Context) {
        if !Self::shown(self.dialogs.text, &self.model) {
            return;
        }
        let (mut open, mut create) = (true, false);
        let d = &mut self.dialogs;
        d.usual_font();
        window(t!("Объёмный текст"), &mut open).resizable(false).show(ctx, |ui| {
            let label = ui.label(t!("Текст"));
            ui.add(egui::TextEdit::multiline(&mut d.letters).desired_rows(2).desired_width(300.0)).labelled_by(label.id);
            ui.horizontal(|ui| {
                ui.label(d.font.as_deref().map_or_else(|| t!("Шрифт не выбран").to_owned(), file_name));
                if ui.button(t!("Шрифт…")).clicked() {
                    d.choose_font();
                }
            });
            grid(ui, "текст", |ui| {
                if let Some(v) = number_row(ui, t!("Высота"), d.height, 0.05, 0.01..=1000.0) {
                    d.height = v;
                }
                if let Some(v) = number_row(ui, t!("Толщина"), d.depth, 0.01, 0.0..=1000.0) {
                    d.depth = v;
                }
                if let Some(v) = vector_row(ui, t!("Место"), d.place, 0.05, 1.0) {
                    d.place = v;
                }
            });
            create = ui.add_enabled(d.font.is_some(), egui::Button::new(t!("Создать текст"))).clicked();
        });
        d.text = open;
        if create && let Some(font) = d.font.clone() {
            self.create_text(&font);
        }
    }

    pub(super) fn create_text(&mut self, font: &Path) {
        let d = &self.dialogs;
        let (letters, height, depth, position) = (d.letters.clone(), d.height, d.depth, d.place);
        let bytes = match std::fs::read(font) {
            Ok(bytes) => bytes,
            Err(e) => {
                self.error = Some(format!("{}: {e}", file_name(font)));
                return;
            }
        };
        let name = letters.lines().next().unwrap_or_default().trim().to_owned();
        let options = FigureOptions { name, position, material: None, bone: false, body: false, soft_body: false };
        let figure = text::Text { text: &letters, font: &bytes, height, depth };
        let made = self.edit("Объёмный текст", Sections::ALL, |p| text::create(p, &figure, &options));
        match made {
            Some(Ok(made)) => {
                self.choose_vertices(|_| made.vertices.collect());
                self.say(t!("Создан текст: новый материал №{}", made.material));
            }
            Some(Err(problem)) => self.error = Some(problem),
            None => {}
        }
    }

    pub(super) fn take_dialog(&mut self) {
        let Some(path) = sabi_ui::files::FileDialog::new().add_filter(t!("Модели"), &mmd_format::MODEL_EXTENSIONS).pick_file() else {
            return;
        };
        self.stage_take(path);
    }

    /// Прочитать модель, из которой будут взяты части вершин.
    pub fn stage_take(&mut self, path: PathBuf) {
        match mmd_format::open_model(&path) {
            Ok(opened) => self.dialogs.take = Some((path, opened.pmx, Take { uv: true, ..Take::default() })),
            Err(e) => self.error = Some(format!("{}: {e}", file_name(&path))),
        }
    }

    fn take_ui(&mut self, ctx: &egui::Context) {
        let (Some(model), Some((path, other, what))) = (&mut self.model, &mut self.dialogs.take) else { return };
        let (mut open, mut done) = (true, None);
        window(t!("Взять из другой модели"), &mut open).resizable(false).show(ctx, |ui| {
            ui.strong(file_name(path));
            let (own, theirs) = (model.doc.pmx().vertices.len(), other.vertices.len());
            if own == theirs {
                ui.weak(t!("Вершин в обеих моделях: {}", own));
            } else {
                ui.colored_label(
                    WARNING_COLOR,
                    t!("Вершин в моделях разное число: {} и {}. Взять можно только у копии той же модели.", own, theirs),
                );
            }
            ui.checkbox(&mut what.uv, t!("Развёртку"));
            ui.checkbox(&mut what.additional_uv, t!("Дополнительные UV"));
            ui.checkbox(&mut what.positions, t!("Положения вершин"));
            ui.checkbox(&mut what.normals, t!("Нормали"));
            ui.checkbox(&mut what.weights, t!("Привязку к костям (кости сопоставляются по именам)"));
            if ui.add_enabled(own == theirs && *what != Take::default(), egui::Button::new(t!("Взять"))).clicked() {
                done = Some(model.doc.edit("Взять из другой модели", Sections::VERTICES, |p| take(p, other, *what)));
            }
        });
        if !open || done.is_some() {
            self.dialogs.take = None;
        }
        match done {
            Some(Ok(count)) => self.say(t!("Изменено вершин: {}", count)),
            Some(Err(problem)) => self.error = Some(problem),
            None => {}
        }
    }

    fn texture_ui(&mut self, ctx: &egui::Context) {
        if !Self::shown(self.dialogs.texture, &self.model) {
            return;
        }
        let (mut open, mut edit) = (true, false);
        let (Some(model), d) = (&self.model, &mut self.dialogs) else { return };
        window(t!("Просмотр текстуры"), &mut open).default_size(egui::vec2(560.0, 560.0)).show(ctx, |ui| {
            let names: Vec<&str> = model.doc.pmx().textures.iter().map(String::as_str).collect();
            if names.is_empty() {
                ui.weak(t!("У модели нет текстур."));
                return;
            }
            grid(ui, "просмотр текстуры", |ui| {
                if let Some(v) = reference_row(ui, t!("Текстура"), t!("просмотр"), d.shown as i32, &names) {
                    d.shown = usize::try_from(v).unwrap_or(0);
                }
            });
            ui.horizontal(|ui| {
                ui.add(egui::Slider::new(&mut d.zoom, 0.05..=16.0).logarithmic(true).text(t!("Масштаб")));
                if ui.button("1:1").clicked() {
                    d.zoom = 1.0;
                }
                edit = ui.button(t!("Открыть в редакторе")).clicked();
            });
            match d.pictures.picture(ui.ctx(), model, d.shown) {
                Some((picture, [width, height])) => {
                    ui.weak(format!("{width} × {height}"));
                    let size = egui::vec2(width as f32, height as f32) * d.zoom / ui.pixels_per_point();
                    egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                        ui.add(egui::Image::new(&picture).fit_to_exact_size(size).alt_text(t!("Картинка текстуры")));
                    });
                }
                None => drop(ui.weak(t!("Картинка не читается: файла нет или формат неизвестен."))),
            }
        });
        d.texture = open;
        if edit {
            self.edit_texture();
        }
    }

    /// Показать текстуру выбранной строки: саму её или картинку выбранного материала.
    pub(super) fn view_texture(&mut self, of: fn(&pmx::Material) -> i32) {
        let Some(model) = &self.model else { return };
        let pmx = model.doc.pmx();
        let own = if self.tab == Tab::Textures { model.selection.texture.primary() } else { None };
        let by_material = || usize::try_from(of(pmx.materials.get(model.selection.material.primary()?)?)).ok();
        if let Some(texture) = own.or_else(by_material) {
            self.dialogs.shown = texture;
        }
        self.dialogs.texture = true;
    }

    /// Открыть файл показанной текстуры программой, назначенной в системе.
    fn edit_texture(&mut self) {
        let Some(model) = &self.model else { return };
        let Some(name) = model.doc.pmx().textures.get(self.dialogs.shown) else { return };
        let path = model.base_dir().join(name);
        self.edit_picture(&path);
    }

    /// Открыть картинку программой, назначенной в системе.
    pub(super) fn edit_picture(&mut self, path: &Path) {
        // Открываются только настоящие картинки: путь в модели может вести куда угодно.
        let picture = path.extension().is_some_and(|e| {
            ["png", "bmp", "jpg", "jpeg", "tga", "dds", "psd", "gif", "tif", "tiff", "webp"].iter().any(|k| e.eq_ignore_ascii_case(k))
        });
        if !picture || !path.is_file() {
            self.say(t!("Такого файла картинки нет: {}", path.display()));
        } else if self.settings_path.is_some() {
            self.open_outside(path);
        }
    }

    /// Открыть картинку названной программой. Если по полному пути программы нет, ничего не происходит, как и в старом редакторе.
    pub(super) fn edit_picture_in(&mut self, program: &str, path: &Path) {
        let missing = Path::new(program).is_absolute() && !Path::new(program).is_file();
        if missing || !path.is_file() || self.settings_path.is_none() {
            return;
        }
        if !run_with(program, path) {
            self.error = Some(t!("Не удалось открыть во внешнем редакторе.").to_owned());
        }
    }

    /// Натянуть на выбранные вершины развёртку так, как их сейчас видит камера.
    pub(super) fn project_uv(&mut self) {
        let chosen = self.selected_vertices();
        let view = PickView::new(&self.camera, self.view_rect.width(), self.view_rect.height());
        let Some(pmx) = self.document().map(Document::pmx) else { return };
        let seen: Vec<_> = chosen.iter().filter_map(|v| Some((*v, view.project(pmx.vertices[*v].position)?))).collect();
        let bounds = seen.iter().map(|(_, at)| *at).fold(None, |b: Option<(_, _)>, at| match b {
            Some((low, high)) => Some((at.min(low), at.max(high))),
            None => Some((at, at)),
        });
        let Some((low, high)) = bounds else { return };
        // Обе стороны делятся на одно число: картинка не растягивается.
        let side = (high - low).max_element().max(1e-6);
        self.edit("Развёртка с вида", Sections::VERTICES, |p| {
            seen.iter().for_each(|(v, at)| p.vertices[*v].uv = ((*at - low) / side).into());
        });
        self.say(t!("Развёрнуто вершин: {}", seen.len()));
    }

    /// Привязать выбранные вершины к ближайшим костям.
    pub(super) fn weights_by_distance(&mut self, softness: f32, most: f32) {
        let Some(model) = &self.model else { return };
        let vertices = model.selected_vertices();
        let bones = match model.selection.bone.all() {
            all if all.is_empty() => (0..model.doc.pmx().bones.len()).collect(),
            some => some,
        };
        let most = most.round().clamp(1.0, 4.0) as usize;
        let done = self.edit("Веса по близости костей", Sections::VERTICES, |p| {
            pmx_doc::auto_weights::assign(p, &vertices, &bones, softness, most)
        });
        self.say(t!("Вершин: {}, костей на выбор: {}", done.unwrap_or(0), bones.len()));
    }

    /// Морфы кадров: выбранные вершины показывают клетки листа по очереди.
    pub(super) fn sprite_morphs(&mut self, columns: f32, rows: f32, frames: f32) {
        let chosen = self.selected_vertices();
        let count = |v: f32| v.round().max(1.0) as usize;
        let sheet = pmx_doc::morphs::sprites::Sheet { columns: count(columns), rows: count(rows), frames: count(frames), shrink: true };
        let sections = Sections::VERTICES | List::Morphs.sections();
        let made = self.edit("Морфы кадров", sections, |p| pmx_doc::morphs::sprites::create(p, &chosen, sheet, "кадр")).unwrap_or_default();
        if made.is_empty() {
            self.say(t!("Нужны хотя бы два кадра и выбранные вершины"));
            return;
        }
        if let Some(model) = &mut self.model {
            model.reconcile();
            model.selection.morph.set(made.first().copied());
        }
        self.go_to(Tab::Morphs);
        self.say(t!("Создано морфов: {}", made.len()));
    }

    /// Удалить то, что выбрано: на вкладке списка — строки, в 3D-виде — вершины или грани.
    pub(super) fn remove_selected(&mut self) {
        let tab = self.focus_tab();
        if let Some(list) = tab.list() {
            self.list_action(list, ListAction::Remove);
            return;
        }
        let legacy = self.legacy();
        let Some(model) = &mut self.model else { return };
        let message = if tab == Tab::Faces {
            let faces = model.chosen_faces();
            t!("Удалено граней: {}", model.doc.edit("Удалить грани", mesh::SECTIONS, |p| mesh::remove_triangles(p, &faces)))
        } else if KINDS.contains(&tab) {
            let chosen = model.selected_vertices();
            if legacy {
                return self.count_and_tidy("Удалить вершины", |p, v| ops::remove_vertices(p, v).1.vertices);
            }
            let (_, gone) =
                model.doc.edit("Удалить вершины", ops::VERTEX_REMOVAL_SECTIONS, |p| ops::remove_vertices(p, &chosen));
            t!("Удалено вершин: {}, треугольников: {}", gone.vertices, gone.triangles)
        } else {
            return;
        };
        self.say(message);
    }

    /// Правка сетки с готовым сообщением о числе изменённого.
    pub(super) fn count_edit(
        &mut self,
        label: &'static str,
        sections: Sections,
        apply: impl FnOnce(&mut Pmx, &[usize], &VertexTools) -> usize,
    ) {
        self.counted_edit(label, sections, apply);
    }

    /// То же, но число ещё и возвращается.
    pub(super) fn counted_edit(
        &mut self,
        label: &'static str,
        sections: Sections,
        apply: impl FnOnce(&mut Pmx, &[usize], &VertexTools) -> usize,
    ) -> usize {
        let chosen = self.selected_vertices();
        let Some(model) = &mut self.model else { return 0 };
        let tools = &self.vertex_tools;
        let count = model.doc.edit(label, sections, |p| apply(p, &chosen, tools));
        model.reconcile();
        self.say(t!("{}: {}", crate::i18n::tr(label), count));
        count
    }

    /// То же для выбранных граней.
    pub(super) fn count_faces(&mut self, label: &'static str, apply: impl FnOnce(&mut Pmx, &[usize]) -> usize) {
        let faces = self.model.as_ref().map(|m| m.chosen_faces()).unwrap_or_default();
        self.count_edit(label, mesh::SECTIONS, |p, _, _| apply(p, &faces));
    }
}

/// Запустить программу с файлом так, как это делает Windows: она находит и те программы, которых нет в PATH.
#[cfg(windows)]
fn run_with(program: &str, file: &Path) -> bool {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (program, file) = (wide(program), wide(&format!("\"{}\"", file.display())));
    let null = std::ptr::null();
    // SAFETY: обе строки кончаются нулём и живут до конца вызова.
    let code = unsafe { ShellExecuteW(std::ptr::null_mut(), null, program.as_ptr(), file.as_ptr(), null, SW_SHOWNORMAL) };
    code as isize > 32
}

#[cfg(not(windows))]
fn run_with(program: &str, file: &Path) -> bool {
    std::process::Command::new(program).arg(file).spawn().is_ok()
}
