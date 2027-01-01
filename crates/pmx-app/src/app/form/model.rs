//! Вкладки «Инфо», «Вершины», «Полигоны» и «Материалы».

use mmd_format::pmx::{Encoding, Material, MaterialFlags, NONE, SphereMode, Toon, Vertex};
pub(super) use pmx_doc::ops::material::{shared_toon, texture_number};
use pmx_doc::places::{Deform, Places};

use super::*;

pub(super) fn info(form: &mut Form<'_>, model: &mut OpenModel, state: &mut FormState, wishes: &mut Vec<Wish>) {
    let doc = &mut model.doc;
    let (header, info) = (doc.pmx().header.clone(), doc.pmx().info.clone());
    // Эта вкладка растёт от левого края: списка на ней нет.
    let dx = std::mem::take(&mut form.dx);
    form.group(20.0, 11.0, 548.0, 46.0, t!("Формат"));
    // Версию выбирает сама программа или меню «Файл», здесь она только показана.
    form.label(30.0, 32.0, 73.0, t!("Версия PMX:"));
    form.label(110.0, 32.0, 52.0, &format!("{:.2}", header.version));
    let caption = form.c.ui.interact(form.at(30.0, 32.0, 73.0, 13.0), form.c.ui.scope_id().with("версия"), egui::Sense::CLICK);
    caption.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, t!("Версия PMX")));
    if caption.double_clicked() {
        wishes.push(Wish::ShowVersion);
    }
    form.label(180.0, 32.0, 72.0, t!("Кодировка:"));
    let encodings = ["UTF-16 (LE)".to_owned(), "UTF-8".to_owned()];
    let utf8 = usize::from(header.encoding == Encoding::Utf8);
    if let Some(v) = form.combo(t!("Кодировка"), 256.0, 29.0, 101.0, &encodings, Some(utf8)) {
        let encoding = if v == 1 { Encoding::Utf8 } else { Encoding::Utf16Le };
        doc.edit("Кодировка", Sections::HEADER, |p| p.header.encoding = encoding);
    }
    form.label(400.0, 32.0, 96.0, t!("Добавочные UV:"));
    let counts: Vec<String> = (0..=4).map(|n| n.to_string()).collect();
    if let Some(v) = form.combo(t!("Добавочные UV"), 500.0, 29.0, 48.0, &counts, Some(header.additional_uv_count.into())) {
        doc.edit("Число дополнительных UV", Sections::HEADER, |p| p.header.additional_uv_count = v as u8);
    }
    form.group(20.0, 63.0, 528.0 + dx, 213.0 + form.low, t!("Модель"));
    form.label(30.0, 91.0, 60.0, t!("Имя:"));
    if let Some(v) = form.title(93.0, 88.0, 316.0 + dx, &info.name, &info.name_en, state.english) {
        doc.edit("Имя модели", Sections::INFO, |p| *if state.english { &mut p.info.name_en } else { &mut p.info.name } = v);
    }
    form.language(462.0 + dx, 89.0, &mut state.english);
    form.label(30.0, 118.0, 62.0, t!("Комменты:"));
    let comment = if state.english { &info.comment_en } else { &info.comment };
    let rect = form.at(93.0, 115.0, 419.0 + dx, 121.0 + form.low);
    if let Some(v) = form.long_area(t!("Комментарий"), rect, comment) {
        let english = state.english;
        doc.edit("Комментарий", Sections::INFO, |p| {
            *if english { &mut p.info.comment_en } else { &mut p.info.comment } = v;
        });
    }
}

pub(super) fn vertices(form: &mut Form<'_>, model: &mut OpenModel, state: &mut FormState, index: Option<usize>, sum: bool) {
    let v = index.and_then(|i| model.doc.pmx().vertices.get(i)).cloned().unwrap_or(Vertex { edge_scale: 0.0, ..Vertex::default() });
    let chosen = state.vertices.all();
    let extra = usize::from(model.doc.pmx().header.additional_uv_count).min(4);
    model.kept.refresh(model.doc.revision(), model.doc.pmx());
    let (doc, kept) = (&mut model.doc, &mut model.kept);
    let places = index.map_or_else(|| Places::from(&v.skinning), |i| kept.places(i, &v.skinning));
    if index.is_some() && state.deform != Some(places.deform) {
        (state.deform, state.sdef_open) = (Some(places.deform), places.deform == Deform::Sdef);
    }
    // Введённое получают все выбранные вершины.
    let mut set = |label: &str, change: &mut dyn FnMut(&mut Vertex)| {
        doc.edit(label, Sections::VERTICES, |p| chosen.iter().for_each(|i| change(&mut p.vertices[*i])));
    };
    let axes = |form: &Form<'_>, xs: &[f32], y: f32, names: &str| {
        names.chars().zip(xs).for_each(|(name, x)| form.label(x - 13.0, y + 3.0, 12.0, &name.to_string()));
    };

    form.group(186.0, 15.0, 341.0, 76.0, t!("Позиция"));
    let xs = [259.0, 352.0, 444.0];
    form.vector(191.0, 38.0, 54.0, t!("Вершина:"));
    axes(form, &xs, 35.0, "xyz");
    if let Some(row) = form.row(t!("Вершина"), &xs, 35.0, 72.0, &v.position, 1.0) {
        set("Позиция вершины", &mut |v| row.put(&mut v.position));
    }
    form.vector(191.0, 66.0, 54.0, t!("Нормаль:"));
    axes(form, &xs, 63.0, "xyz");
    if let Some(row) = form.row(t!("Нормаль"), &xs, 63.0, 72.0, &v.normal, 1.0) {
        set("Нормаль вершины", &mut |v| row.put(&mut v.normal));
    }
    form.group(533.0, 42.0, 95.0, 49.0, t!("Контур"));
    form.label(535.0, 65.0, 53.0, t!("Толщина:"));
    if let Some(n) = form.num(t!("Толщина контура вершины"), 590.0, 62.0, 25.0, v.edge_scale) {
        set("Толщина контура вершин", &mut |v| v.edge_scale = n);
    }

    form.group(186.0, 96.0, 442.0, 73.0, "UV");
    form.vector(215.0, 116.0, 30.0, "UV:");
    axes(form, &[261.0, 354.0], 113.0, "uv");
    if let Some(row) = form.row("UV", &[261.0, 354.0], 113.0, 70.0, &v.uv, 1.0) {
        set("Координаты UV", &mut |v| row.put(&mut v.uv));
    }
    form.name_in(452.0, 121.0, 170.0, t!("※Добавочные UV"), Color32::from_rgb(0, 0, 255));
    let channels: Vec<String> = (1..=extra).map(|n| t!("Доб.UV{}", n)).collect();
    state.channel = state.channel.min(extra.saturating_sub(1));
    form.part(extra > 0, |form| {
        if let Some(n) = form.combo(t!("Дополнительный UV"), 198.0, 140.0, 72.0, &channels, Some(state.channel)) {
            state.channel = n;
        }
        form.tag = form.c.last.take();
        let xs = [289.0, 375.0, 461.0, 548.0];
        axes(form, &xs, 140.0, "xyzw");
        let channel = state.channel;
        if let Some(row) = form.row(&t!("Дополнительный UV{}", channel + 1), &xs, 140.0, 70.0, &v.additional_uv[channel], 1.0)
        {
            set("Координаты UV", &mut |v| row.put(&mut v.additional_uv[channel]));
        }
    });

    form.group(186.0, 175.0, 442.0, 129.0, t!("Параметры деформации"));
    form.label(191.0, 193.0, 80.0, t!("Метод:"));
    form.label(296.0, 192.0, 74.0, t!("Кость №"));
    form.label(376.0, 192.0, 32.0, t!("Вес"));
    // Меняется только то, что ввели, а вид привязки у каждой вершины остаётся свой.
    let mut bind = |label: &str, change: &mut dyn FnMut(&mut Places)| {
        doc.edit(label, Sections::VERTICES, |p| {
            for &i in &chosen {
                let mut places = kept.places(i, &p.vertices[i].skinning);
                change(&mut places);
                if chosen.len() == 1 {
                    places.complete();
                }
                p.vertices[i].skinning = kept.keep(i, places);
            }
        });
    };
    let count = places.deform.count();
    let on = form.on;
    for slot in 0..4 {
        let y = 207.0 + 23.0 * slot as f32;
        let (bone, part) = if on { (places.bones[slot], places.weights[slot]) } else { (0, 0.0) };
        if let Some(bone) = form.part(!on || slot < count, |f| f.int(&t!("Кость вершины {}", slot + 1), 279.0, y, 58.0, bone)) {
            bind("Кость вершины", &mut |p| p.bones[slot] = bone);
        }
        // Второй вес из двух дополняет первый, его не вводят.
        let own = !on || slot < count && (count > 2 || count == 2 && slot == 0);
        if let Some(part) = form.part(own, |f| f.num(&t!("Вес вершины {}", slot + 1), 343.0, y, 58.0, part)) {
            bind("Вес вершины", &mut |p| p.weights[slot] = part);
        }
    }
    if form.press(196.0, 257.0, 76.0, 23.0, t!("Нормализ.")) {
        bind("Нормализовать веса", &mut |p| p.normalize(sum));
    }
    if form.check(492.0, 187.0, 60.0, "SDEF", state.sdef) {
        state.sdef ^= true;
        // Галочка открывает поля у вершины любого вида.
        state.sdef_open = state.sdef;
    }
    if state.sdef {
        form.part(!on || state.sdef_open, |form| {
            let xs = [444.0, 502.0, 560.0];
            form.label(415.0, 218.0, 46.0, "-SDEF-");
            xs.iter().zip(["x", "y", "z"]).for_each(|(x, axis)| form.label(x + 42.0, 218.0, 12.0, axis));
            for (n, (title, value)) in ["C", "R0", "R1"].into_iter().zip(places.points).enumerate() {
                let y = 233.0 + 21.0 * n as f32;
                form.vector(417.0, y + 3.0, 26.0, &format!("{title} :"));
                if let Some(row) = form.row(&format!("SDEF {title}"), &xs, y, 55.0, &value, 1.0) {
                    bind("Точки SDEF", &mut |p| row.put(&mut p.points[n]));
                }
            }
        });
    }
    let kinds = ["BDEF1", "BDEF2", "BDEF4", "SDEF", "QDEF"].map(str::to_owned);
    if let Some(kind) = form.combo(t!("Вид привязки"), 196.0, 210.0, 75.0, &kinds, on.then_some(places.deform as usize)) {
        bind("Вид привязки вершин", &mut |p| p.deform = Deform::ALL[kind]);
    }
    if !state.sdef {
        for (slot, bone) in places.bones.into_iter().enumerate() {
            let bone = if on { bone } else { NONE };
            let name = or_dash(item(&model.doc.pmx().bones, bone).map(|b| b.name.as_str())).to_owned();
            // К кости ведёт имя только у единственной выбранной вершины.
            let bone = if chosen.len() == 1 { bone } else { NONE };
            form.link((415.0, 210.0 + 23.0 * slot as f32, 206.0), &name, Tab::Bones, bone);
        }
    }
}

pub(super) fn faces(form: &mut Form<'_>, model: &mut OpenModel, state: &mut FormState, index: Option<usize>) {
    let p = model.doc.pmx();
    let face: [u32; 3] = index.and_then(|i| p.faces.get(i * 3..i * 3 + 3)).map_or([0; 3], |f| [f[0], f[1], f[2]]);
    let count = p.vertices.len();
    form.vector(205.0, 39.0, 56.0, t!("Вершина:"));
    let cell =
        |n: usize| Cell {
            name: t!("Вершина грани {}", n + 1), at: (264.0 + 73.0 * n as f32, 36.0, 67.0), value: face[n] as f32, on: true
        };
    let typed = form.cells(&[0, 1, 2].map(cell), 1.0, &|v| format!("{v:.0}"));
    // Старый редактор принимал любой номер; грань на несуществующей вершине испортила бы файл.
    let fits = |v: &f32| *v >= 0.0 && v.fract() == 0.0 && (*v as usize) < count;
    if let Some(row) = typed.filter(|t| t.0.iter().flatten().all(fits)) {
        let chosen = state.faces.all();
        model.doc.edit("Вершины грани", Sections::FACES, |p| {
            for i in chosen {
                p.faces[i * 3..i * 3 + 3].iter_mut().zip(row.0).for_each(|(old, new)| *old = new.map_or(*old, |v| v as u32));
            }
        });
    }
    let p = model.doc.pmx();
    let point = |v: u32| p.vertices.get(v as usize).map_or(Vec3::ZERO, |v| Vec3::from(v.position));
    let [a, b, c] = face.map(point);
    let normal = if index.is_some() { (b - a).cross(c - a).normalize_or_zero() } else { Vec3::ZERO };
    form.label(205.0, 75.0, 56.0, t!("Нормаль:"));
    form.label(263.0, 75.0, 349.0, &format!("({}, {}, {} )", number(normal.x), number(normal.y), number(normal.z)));

    form.group(201.0, 109.0, 222.0, 132.0, t!("Обработка полигонов"));
    let flip = form.press(213.0, 134.0, 98.0, 23.0, t!("Инвертировать"));
    if form.check(316.0, 139.0, 100.0, t!("Нормаль"), !state.keep_normals) {
        state.keep_normals ^= true;
    }
    let order = form.press(213.0, 169.0, 118.0, 23.0, t!("Нормализовать"));
    if flip || order {
        let chosen = state.faces.all();
        let normals = !state.keep_normals;
        if flip {
            model.doc.edit("Развернуть грани", Sections::FACES.union(Sections::VERTICES), |p| {
                mesh::flip_triangles(p, &chosen);
                if normals {
                    let vertices = mesh::triangle_vertices(p, &chosen);
                    mesh::flip_normals(p, &vertices);
                }
            });
        } else {
            // Обход грани начинается с вершины с наименьшим номером; сторона при этом не меняется.
            model.doc.edit("Упорядочить вершины граней", Sections::FACES, |p| {
                for f in &chosen {
                    let face = &mut p.faces[f * 3..f * 3 + 3];
                    let least = (0..3).min_by_key(|i| face[*i]).unwrap_or(0);
                    face.rotate_left(least);
                }
            });
        }
    }
    if form.press(213.0, 204.0, 180.0, 23.0, t!("Копировать вектор нормали")) {
        copy_vector(form.c.ui.ctx(), normal.to_array().to_vec());
    }
}

/// Закрашенный квадратик: по нажатию картинка открывается в своём окне.
fn picture(form: &mut Form<'_>, name: &str, color: Color32, x: f32, y: f32) -> bool {
    let rect = form.at(x, y, 22.0, 22.0);
    let id = form.c.ui.scope_id().with(("картинка", x as i32, y as i32));
    let response = form.c.ui.interact(rect, id, egui::Sense::CLICK);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("{}: показать", name)));
    form.c.ui.painter().rect(rect, 0.0, color, Stroke::new(1.0, Color32::from_gray(100)), StrokeKind::Inside);
    response.clicked()
}

/// Что показывают поля материала: он сам и пути его текстуры, сферы и toon.
#[derive(Clone)]
pub(super) struct Shown {
    m: Material,
    files: [String; 3],
}

impl Default for Shown {
    fn default() -> Self {
        let none = Material::default();
        let m = Material { diffuse: [0.0; 4], ambient: [0.0; 3], edge_color: [0.0; 4], specular_power: 0.0, edge_size: 0.0, ..none };
        Self { m, files: Default::default() }
    }
}

impl Shown {
    fn of(p: &Pmx, m: &Material) -> Self {
        let path = |t: i32| item(&p.textures, t).cloned().unwrap_or_default();
        let toon = match m.toon {
            Toon::Shared(n) => shared_name(n),
            Toon::Texture(t) => path(t),
        };
        Self { m: m.clone(), files: [path(m.texture), path(m.sphere), toon] }
    }
}

/// Имя общего toon по его номеру с нуля.
fn shared_name(n: u8) -> String {
    format!("toon{:02}.bmp", u32::from(n) + 1)
}

/// Образец цвета: нажатие открывает выбор.
fn swatch(form: &mut Form<'_>, name: &str, x: f32, y: f32, color: [f32; 3]) -> Option<[f32; 3]> {
    let rect = form.at(x, y, 37.0, 19.0);
    let id = form.c.ui.scope_id().with(("образец", name));
    let live = form.live();
    let mut next = sabi_ui::color::bytes(color);
    let response = sabi_ui::color::swatch(form.c.ui, id, rect, form.on, &mut next);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, live, name));
    form.c.last = Some(response.clone());
    response.changed().then(|| sabi_ui::color::shares(next))
}

/// Выбранный в окне цвет: прозрачность остаётся своей.
fn whole([r, g, b]: [f32; 3]) -> Typed {
    Typed([Some(r), Some(g), Some(b), None])
}

pub(super) fn material(
    form: &mut Form<'_>,
    model: &mut OpenModel,
    state: &mut FormState,
    index: Option<usize>,
    limited: bool,
    wishes: &mut Vec<Wish>,
) {
    let limit = |v: f32| if limited { v.clamp(0.0, 1.0) } else { v };
    let p = model.doc.pmx();
    if let Some(m) = index.and_then(|i| p.materials.get(i)) {
        state.material = Some(Shown::of(p, m));
    }
    let Shown { m, files: [texture, sphere, toon] } = state.material.clone().unwrap_or_default();
    let i = index.unwrap_or(0);
    let chosen = state.chosen.clone();
    let s = Sections::MATERIALS;

    form.label(190.0, 17.0, 44.0, t!("Имя:"));
    let english = state.english;
    if let Some(v) = form.slow(|f| f.title(237.0, 14.0, 202.0, &m.name, &m.name_en, english)) {
        model
            .doc
            .edit("Имя материала", s, |p| *if english { &mut p.materials[i].name_en } else { &mut p.materials[i].name } = v);
    }
    form.language(444.0, 13.0, &mut state.english);
    form.label(500.0, 17.0, 72.0, t!("Полигонов:"));
    form.label(580.0, 17.0, 56.0, &(m.index_count / 3).to_string());

    form.group(176.0, 36.0, 444.0, 88.0, t!("Цвет"));
    [(341.0, "R"), (403.0, "G"), (465.0, "B"), (593.0, "A")].iter().for_each(|(x, name)| form.bold(*x, 44.0, name));
    let sync = state.sync_ambient;
    let [r, g, b, alpha] = m.diffuse;
    let color = |form: &mut Form<'_>, doc: &mut Document, y: f32, title: &str, name: &str, value: [f32; 3], which: usize| {
        let label = ["Цвет материала", "Цвет блика", "Цвет окружения"][which];
        let open = which == 1 || !sync;
        // Пока рассеянный и фоновый цвета общие, их числа закрыты: рассеянный берут из образца, а подпись действует и тогда.
        let (square, caption) = [(-1.0, 2.0), (0.0, 3.0), (0.0, 3.0)][which];
        let picked = form.part(which == 0 || open, |form| swatch(form, name, 247.0, y + square, value));
        form.vector(181.0, y + caption, 62.0, title);
        let cell = |n: usize| Cell {
            name: format!("{name} {}", ["X", "Y", "Z"][n]),
            at: ([295.0, 357.0, 419.0][n], y, 60.0),
            value: value[n],
            on: open,
        };
        let mut cells: Vec<Cell> = (0..3).map(cell).collect();
        if which == 0 {
            cells.push(Cell { name: t!("Непрозрачность").to_owned(), at: (558.0, 58.0, 49.0), value: alpha, on: true });
        }
        let typed = form.cells(&cells, 1.0, &number).map(|t| Typed(t.0.map(|v| v.map(limit))));
        let Some(row) = picked.map(whole).or(typed) else { return };
        // Одна непрозрачность — отдельный шаг истории.
        let (label, step) =
            if row.0[..3] == [None; 3] { ("Непрозрачность материала", 4) } else { (label, which as u64 + 1) };
        // Введённое пишется всем выбранным прямо, даже если у первого оно такое и было.
        doc.edit_merged(label, s, step << 48 | i as u64, |p| {
            for &n in &chosen {
                let m = &mut p.materials[n];
                let color: &mut [f32] = match which {
                    0 => &mut m.diffuse,
                    1 => &mut m.specular,
                    _ => &mut m.ambient,
                };
                row.put(color);
                // У единственного выбранного старый редактор ограничивал и нетронутые числа.
                if picked.is_none() && chosen.len() == 1 {
                    color.iter_mut().for_each(|v| *v = limit(*v));
                }
                // Фоновый следует только за образцом: ряд, вставленный у подписи, его не меняет.
                if sync && which == 0 && picked.is_some() {
                    m.ambient.copy_from_slice(&m.diffuse[..3]);
                }
            }
        });
    };
    color(form, &mut model.doc, 58.0, t!("Рассеян:"), t!("Рассеянный"), [r, g, b], 0);
    color(form, &mut model.doc, 79.0, t!("Блик:"), t!("Блик"), m.specular, 1);
    color(form, &mut model.doc, 101.0, t!("Фоновый:"), t!("Фоновый"), m.ambient, 2);
    let doc = &mut model.doc;
    form.label(479.0, 61.0, 77.0, t!("Прозрачность:"));
    form.label(479.0, 82.0, 77.0, t!("Сила блика:"));
    if let Some(v) = form.num(t!("Сила блика"), 558.0, 79.0, 49.0, m.specular_power) {
        doc.edit("Степень блика", s, |p| chosen.iter().for_each(|i| p.materials[*i].specular_power = v));
    }
    if form.check(493.0, 102.0, 126.0, t!("Фоновый-Рассеян"), state.sync_ambient) {
        state.sync_ambient ^= true;
    }

    form.group(176.0, 130.0, 223.0, 68.0, t!("Тени и прорисовка"));
    for (x, y, w, title, flag) in [
        (183.0, 148.0, 84.0, t!("2х-сторон."), MaterialFlags::DOUBLE_SIDED),
        (270.0, 148.0, 58.0, t!("Тень"), MaterialFlags::GROUND_SHADOW),
        (183.0, 172.0, 84.0, t!("Своя карта"), MaterialFlags::CAST_SHADOW),
        (270.0, 172.0, 74.0, t!("Своя тень"), MaterialFlags::RECEIVE_SHADOW),
        (346.0, 172.0, 50.0, t!("Текс"), MaterialFlags::VERTEX_COLOR),
        (417.0, 148.0, 48.0, t!("Вкл."), MaterialFlags::EDGE),
    ] {
        let set = m.flags.contains(flag);
        if form.check(x, y, w, title, set) {
            doc.edit("Отрисовка материала", s, |p| p.materials[i].flags.set(flag, !set));
        }
    }
    let (points, lines) = (m.flags.contains(MaterialFlags::POINTS), m.flags.contains(MaterialFlags::LINES));
    let draws = [t!("Треуг."), t!("Точка"), t!("Линия")].map(str::to_owned);
    if let Some(v) = form.combo(t!("Чем рисовать"), 332.0, 146.0, 57.0, &draws, Some(if points { 1 } else { usize::from(lines) * 2 }))
    {
        doc.edit("Отрисовка материала", s, |p| {
            p.materials[i].flags.set(MaterialFlags::POINTS, v == 1);
            p.materials[i].flags.set(MaterialFlags::LINES, v == 2);
        });
    }

    form.group(405.0, 130.0, 223.0, 68.0, t!("Контур"));
    let edge = m.edge_color;
    if let Some(v) = swatch(form, t!("Цвет контура"), 467.0, 145.0, [edge[0], edge[1], edge[2]]) {
        doc.edit_merged("Цвет контура", s, 9 << 48 | i as u64, |p| {
            chosen.iter().for_each(|n| whole(v).put(&mut p.materials[*n].edge_color));
        });
    }
    let tag = form.c.last.take();
    form.label(520.0, 148.0, 60.0, t!("Толщина:"));
    if let Some(v) = form.num(t!("Толщина контура"), 582.0, 145.0, 24.0, m.edge_size) {
        doc.edit("Толщина контура", s, |p| chosen.iter().for_each(|i| p.materials[*i].edge_size = v));
    }
    form.bold(610.0, 156.0, "A");
    form.tag = tag;
    if let Some(row) = form.row(t!("Контур"), &[415.0, 467.0, 519.0, 571.0], 170.0, 49.0, &edge, 1.0) {
        let row = Typed(row.0.map(|v| v.map(limit)));
        doc.edit("Цвет контура", s, |p| {
            chosen.iter().for_each(|n| row.put(&mut p.materials[*n].edge_color));
            if chosen.len() == 1 {
                p.materials[i].edge_color = p.materials[i].edge_color.map(limit);
            }
        });
    }

    form.group(176.0, 204.0, 452.0, 98.0 + form.low, t!("Текстуры"));
    let both = s.union(Sections::TEXTURES);
    form.label(181.0, 225.0, 43.0, t!("Основ.:"));
    if let Some(v) = form.slow(|f| f.line(t!("Текстура"), 225.0, 222.0, 161.0, &texture)) {
        model.doc.edit("Текстура материала", both, |p| p.materials[i].texture = texture_number(p, &v));
    }
    let blue = Color32::from_rgb(192, 255, 255);
    if picture(form, t!("Текстура"), blue, 391.0, 219.0) {
        wishes.push(Wish::Command("Просмотр текстуры…"));
    }
    form.label(181.0, 251.0, 43.0, t!("Сфера:"));
    if let Some(v) = form.slow(|f| f.line(t!("Сфера"), 225.0, 249.0, 161.0, &sphere)) {
        model.doc.edit("Сфера материала", both, |p| p.materials[i].sphere = texture_number(p, &v));
    }
    let blue = Color32::from_rgb(192, 192, 255);
    if picture(form, t!("Сфера"), blue, 391.0, 246.0) {
        wishes.push(Wish::Command("Просмотр сферы…"));
    }
    let modes = [t!("Откл. Сферу"), t!("Умножить"), t!("Добавить"), t!("Вычесть")].map(str::to_owned);
    if let Some(v) = form.combo(t!("Режим сферы"), 419.0, 248.0, 87.0, &modes, Some(m.sphere_mode.to_byte().min(3).into())) {
        model.doc.edit("Режим сферы", s, |p| p.materials[i].sphere_mode = SphereMode::from_byte(v as u8));
    }
    form.label(417.0, 225.0, 66.0, t!("Тун-шейдер:"));
    if let Some(v) = form.slow(|f| f.line("Toon", 484.0, 222.0, 107.0, &toon)) {
        model.doc.edit("Toon материала", both, |p| {
            p.materials[i].toon = shared_toon(&v).map_or_else(|| Toon::Texture(texture_number(p, &v)), Toon::Shared);
        });
    }
    if picture(form, "Toon", Color32::from_gray(224), 595.0, 219.0) {
        wishes.push(Wish::Command("Просмотр toon…"));
    }
    let names: Vec<String> = std::iter::once("-".to_owned()).chain((0..10).map(shared_name)).collect();
    if let Some(v) = form.combo(t!("Обычный toon"), 512.0, 248.0, 110.0, &names, state.toon) {
        state.toon = Some(v);
        model.doc.edit("Toon материала", s, |p| {
            p.materials[i].toon = if v == 0 { Toon::Texture(-1) } else { Toon::Shared(v as u8 - 1) };
        });
    }
    form.label(181.0, 280.0, 43.0, t!("Прим.:"));
    let rect = form.at(225.0, 277.0, 397.0, 19.0 + form.low);
    if let Some(v) = form.late_area(t!("Заметка"), rect, &m.memo) {
        model.doc.edit("Заметка материала", s, |p| p.materials[i].memo = v);
    }
}
