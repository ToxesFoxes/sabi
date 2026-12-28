//! Вкладки «Инфо», «Вершины», «Полигоны» и «Материалы».

use mmd_format::pmx::{Encoding, Material, MaterialFlags, Pmx, Skinning, SphereMode, Toon, Vertex};
use pmx_doc::{ops, weights};

use super::*;

pub(super) fn info(form: &mut Form<'_>, model: &mut OpenModel, state: &mut FormState, wishes: &mut Vec<Wish>) {
    let doc = &mut model.doc;
    let (header, info) = (doc.pmx().header.clone(), doc.pmx().info.clone());
    // Эта вкладка растёт от левого края: списка на ней нет.
    let dx = std::mem::take(&mut form.dx);
    form.group(20.0, 11.0, 548.0, 46.0, t!("Формат"));
    // Версию выбирает сама программа или меню «Файл», здесь она только показана.
    form.label(30.0, 32.0, 73.0, t!("Версия PMX:"));
    form.label(106.0, 32.0, 52.0, if header.is_v21() { "2.1" } else { "2.0" });
    let caption = form.c.ui.interact(form.at(30.0, 32.0, 73.0, 13.0), form.c.ui.scope_id().with("версия"), egui::Sense::click());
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
    form.group(20.0, 63.0, 548.0 + dx, 215.0 + form.low, t!("Модель"));
    form.label(30.0, 91.0, 60.0, t!("Имя:"));
    if let Some(v) = form.title(93.0, 88.0, 336.0 + dx, &info.name, &info.name_en, state.english) {
        doc.edit("Имя модели", Sections::INFO, |p| *if state.english { &mut p.info.name_en } else { &mut p.info.name } = v);
    }
    form.language(462.0 + dx, 88.0, &mut state.english);
    form.label(30.0, 118.0, 62.0, t!("Комменты:"));
    let comment = if state.english { &info.comment_en } else { &info.comment };
    let rect = form.at(93.0, 115.0, 419.0 + dx, 150.0 + form.low);
    if let Some(v) = form.area(t!("Комментарий"), rect, comment) {
        let english = state.english;
        doc.edit_merged("Комментарий", Sections::INFO, u64::MAX - u64::from(english), |p| {
            *if english { &mut p.info.comment_en } else { &mut p.info.comment } = v;
        });
    }
}

/// Поменять кость или вес в одном из мест привязки.
fn put(skin: &mut Skinning, slot: usize, bone: Option<i32>, value: Option<f32>) {
    match skin {
        Skinning::Bdef1 { bone: own } => *own = bone.unwrap_or(*own),
        Skinning::Bdef2 { bones, weight } | Skinning::Sdef { bones, weight, .. } => {
            bones[slot] = bone.unwrap_or(bones[slot]);
            if let Some(v) = value {
                *weight = if slot == 0 { v } else { 1.0 - v };
            }
        }
        Skinning::Bdef4 { bones, weights } | Skinning::Qdef { bones, weights } => {
            bones[slot] = bone.unwrap_or(bones[slot]);
            weights[slot] = value.unwrap_or(weights[slot]);
        }
    }
}

/// Перевести вершину на другой вид привязки. Кости остаются, лишние отбрасываются.
fn convert(p: &mut Pmx, vertex: usize, kind: usize) {
    let (mut bones, mut parts, count) = p.vertices[vertex].skinning.influences();
    let first = bones[0];
    bones[count..].fill(first);
    let pair = parts[0] + parts[1];
    let weight = if pair > 0.0 { parts[0] / pair } else { 1.0 };
    let two = Skinning::Bdef2 { bones: [bones[0], bones[1]], weight };
    if parts.iter().sum::<f32>() <= 0.0 {
        parts = [1.0, 0.0, 0.0, 0.0];
    }
    p.vertices[vertex].skinning = match kind {
        0 => Skinning::Bdef1 { bone: first },
        2 => Skinning::Bdef4 { bones, weights: parts },
        4 => Skinning::Qdef { bones, weights: parts },
        _ => two,
    };
    if kind == 3 {
        ops::shape::to_sdef(p, &[vertex]);
        if !matches!(p.vertices[vertex].skinning, Skinning::Sdef { .. }) {
            let c = p.vertices[vertex].position;
            p.vertices[vertex].skinning = Skinning::Sdef { bones: [bones[0], bones[1]], weight, c, r0: c, r1: c };
        }
    }
}

pub(super) fn vertices(form: &mut Form<'_>, model: &mut OpenModel, state: &mut FormState, index: Option<usize>) {
    let v = index.and_then(|i| model.doc.pmx().vertices.get(i)).cloned().unwrap_or(Vertex { edge_scale: 0.0, ..Vertex::default() });
    let chosen = state.vertices.all();
    let extra = usize::from(model.doc.pmx().header.additional_uv_count).min(4);
    let doc = &mut model.doc;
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
    form.label(537.0, 65.0, 50.0, t!("Толщина:"));
    if let Some(n) = form.num(t!("Толщина контура вершины"), 588.0, 62.0, 36.0, v.edge_scale) {
        set("Толщина контура вершин", &mut |v| v.edge_scale = n);
    }

    form.group(186.0, 96.0, 442.0, 73.0, "UV");
    form.vector(212.0, 116.0, 30.0, "UV:");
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
    form.label(284.0, 192.0, 56.0, t!("Кость №"));
    form.label(360.0, 192.0, 40.0, t!("Вес"));
    let kind = match v.skinning {
        Skinning::Bdef1 { .. } => 0,
        Skinning::Bdef2 { .. } => 1,
        Skinning::Bdef4 { .. } => 2,
        Skinning::Sdef { .. } => 3,
        Skinning::Qdef { .. } => 4,
    };
    let (bones, parts, count) = v.skinning.influences();
    let on = form.on;
    for slot in 0..4 {
        let y = 207.0 + 23.0 * slot as f32;
        let bone = if slot < count { bones[slot] } else { 0 };
        if let Some(bone) = form.part(!on || slot < count, |f| f.int(&t!("Кость вершины {}", slot + 1), 279.0, y, 58.0, bone)) {
            set("Кость вершины", &mut |v| put(&mut v.skinning, slot, Some(bone), None));
        }
        // Второй вес из двух дополняет первый, его не вводят.
        let own = !on || slot < count && (count > 2 || count == 2 && slot == 0);
        let part = if on { parts[slot] } else { 0.0 };
        if let Some(part) = form.part(own, |f| f.num(&t!("Вес вершины {}", slot + 1), 343.0, y, 58.0, part)) {
            set("Вес вершины", &mut |v| put(&mut v.skinning, slot, None, Some(part)));
        }
    }
    if form.press(196.0, 257.0, 76.0, 23.0, t!("Нормализ.")) {
        set("Нормализовать веса", &mut |v| v.skinning = weights::normalize(&v.skinning));
    }
    if form.check(492.0, 187.0, 60.0, "SDEF", state.sdef) {
        state.sdef ^= true;
    }
    if state.sdef {
        let [c, r0, r1] = if let Skinning::Sdef { c, r0, r1, .. } = v.skinning { [c, r0, r1] } else { [[0.0; 3]; 3] };
        form.part(!on || kind == 3, |form| {
            let xs = [444.0, 502.0, 560.0];
            xs.iter().zip(["x", "y", "z"]).for_each(|(x, axis)| form.label(x + 42.0, 218.0, 12.0, axis));
            for (n, (title, value)) in [("C", c), ("R0", r0), ("R1", r1)].into_iter().enumerate() {
                let y = 233.0 + 21.0 * n as f32;
                form.vector(417.0, y + 3.0, 26.0, &format!("{title} :"));
                if let Some(row) = form.row(&format!("SDEF {title}"), &xs, y, 55.0, &value, 1.0) {
                    set("Точки SDEF", &mut |v| {
                        if let Skinning::Sdef { c, r0, r1, .. } = &mut v.skinning {
                            row.put([c, r0, r1][n]);
                        }
                    });
                }
            }
        });
    }
    let kinds = ["BDEF1", "BDEF2", "BDEF4", "SDEF", "QDEF"].map(str::to_owned);
    if let Some(kind) = form.combo(t!("Вид привязки"), 196.0, 210.0, 75.0, &kinds, on.then_some(kind)) {
        doc.edit("Вид привязки вершин", Sections::VERTICES, |p| chosen.iter().for_each(|i| convert(p, *i, kind)));
    }
    if !state.sdef {
        #[allow(clippy::needless_range_loop)]
        for slot in 0..if on { count } else { 4 } {
            let name = or_dash(item(&doc.pmx().bones, bones[slot]).map(|b| b.name.as_str()).filter(|_| on)).to_owned();
            form.link((411.0, 210.0 + 23.0 * slot as f32, 210.0), &name, Tab::Bones, if on { bones[slot] } else { -1 });
        }
    }
}

pub(super) fn faces(form: &mut Form<'_>, model: &mut OpenModel, state: &mut FormState, index: Option<usize>, wishes: &mut Vec<Wish>) {
    let p = model.doc.pmx();
    let face: [u32; 3] = index.and_then(|i| p.faces.get(i * 3..i * 3 + 3)).map_or([0; 3], |f| [f[0], f[1], f[2]]);
    let count = p.vertices.len();
    form.vector(205.0, 39.0, 56.0, t!("Вершина:"));
    let cell =
        |n: usize| Cell {
            name: t!("Вершина грани {}", n + 1), at: (264.0 + 73.0 * n as f32, 36.0, 67.0), value: face[n] as f32, on: true
        };
    if let (Some(row), Some(i)) = (form.cells(&[0, 1, 2].map(cell), 1.0, &|v| format!("{v:.0}")), index) {
        let mut next = face.map(|v| v as f32);
        row.put(&mut next);
        if next.iter().all(|v| *v >= 0.0 && v.fract() == 0.0 && (*v as usize) < count) {
            model
                .doc
                .edit("Вершины грани", Sections::FACES, |p| p.faces[i * 3..i * 3 + 3].copy_from_slice(&next.map(|v| v as u32)));
        }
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
            wishes.push(Wish::Say(t!("Развёрнуто граней: {}", chosen.len())));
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

/// Номер текстуры с таким путём; новая дописывается в таблицу.
fn texture_number(p: &mut Pmx, path: &str) -> i32 {
    let path = path.trim();
    if path.is_empty() {
        return -1;
    }
    let same = |t: &String| t.replace('/', "\\").to_lowercase() == path.replace('/', "\\").to_lowercase();
    let found = p.textures.iter().position(same).unwrap_or_else(|| {
        p.textures.push(path.to_owned());
        p.textures.len() - 1
    });
    found as i32
}

fn shared_toon(path: &str) -> Option<u8> {
    let number = path.trim().to_lowercase().strip_prefix("toon")?.strip_suffix(".bmp")?.parse::<u8>().ok()?;
    (1..=10).contains(&number).then(|| number - 1)
}

/// Квадратик с картинкой; по нажатию — выбор из текстур модели.
fn picture(form: &mut Form<'_>, model: &OpenModel, thumbs: &mut Thumbs, name: &str, x: f32, y: f32, index: i32) -> Option<i32> {
    let rect = form.at(x, y, 22.0, 22.0);
    let response = form.c.button(rect, "", false, form.live());
    let on = form.on;
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, t!("{}: выбрать", name)));
    let shown = usize::try_from(index).ok().filter(|_| on);
    if let Some((image, _)) = shown.and_then(|i| thumbs.picture(form.c.ui.ctx(), model, i)) {
        egui::Image::new(&image).fit_to_exact_size(rect.shrink(2.0).size()).paint_at(form.c.ui, rect.shrink(2.0));
    }
    let mut picked = None;
    egui::Popup::menu(&response).show(|ui| {
        ui.set_min_width(260.0);
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            if ui.selectable_label(index < 0, "-").clicked() {
                picked = Some(-1);
            }
            for (i, path) in model.doc.pmx().textures.iter().enumerate() {
                if ui.selectable_label(index == i as i32, format!("{i} : {path}")).clicked() {
                    picked = Some(i as i32);
                }
            }
        });
        if picked.is_some() {
            ui.close();
        }
    });
    picked
}

/// Образец цвета: нажатие открывает выбор.
fn swatch(form: &mut Form<'_>, name: &str, x: f32, y: f32, color: [f32; 3]) -> Option<[f32; 3]> {
    let rect = form.at(x, y, 37.0, 19.0);
    let mut child = form.c.ui.new_child(egui::UiBuilder::new().id_salt(("образец", name)).max_rect(rect));
    child.spacing_mut().interact_size = rect.size();
    child.spacing_mut().button_padding = egui::Vec2::ZERO;
    let mut next = color;
    let response = child.add_enabled_ui(form.on, |ui| ui.color_edit_button_rgb(&mut next)).inner;
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    form.c.ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::from_gray(100)), StrokeKind::Inside);
    form.c.last = Some(response.clone());
    (response.changed() && next != color).then_some(next)
}

pub(super) fn material(
    form: &mut Form<'_>,
    model: &mut OpenModel,
    thumbs: &mut Thumbs,
    state: &mut FormState,
    index: Option<usize>,
    limited: bool,
) {
    let limit = |v: f32| if limited { v.clamp(0.0, 1.0) } else { v };
    let blank =
        Material { diffuse: [0.0; 4], ambient: [0.0; 3], edge_color: [0.0; 4], specular_power: 0.0, edge_size: 0.0, ..Material::default() };
    let m = index.and_then(|i| model.doc.pmx().materials.get(i)).cloned().unwrap_or(blank);
    let i = index.unwrap_or(0);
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
    form.label(576.0, 17.0, 60.0, &(m.index_count / 3).to_string());

    form.group(176.0, 36.0, 452.0, 88.0, t!("Цвет"));
    [(341.0, "R"), (403.0, "G"), (465.0, "B"), (593.0, "A")].iter().for_each(|(x, name)| form.bold(*x, 44.0, name));
    let sync = state.sync_ambient;
    let [r, g, b, alpha] = m.diffuse;
    let color = |form: &mut Form<'_>, doc: &mut Document, y: f32, title: &str, name: &str, value: [f32; 3], which: usize| {
        let label = ["Цвет материала", "Цвет блика", "Цвет окружения"][which];
        let picked = swatch(form, name, 247.0, y - 1.0, value);
        form.vector(181.0, y + 3.0, 62.0, title);
        // Числа рассеянного цвета закрыты, пока он общий с фоновым: его берут из образца.
        let cell = |n: usize| Cell {
            name: format!("{name} {}", ["X", "Y", "Z"][n]),
            at: ([295.0, 357.0, 419.0][n], y, 60.0),
            value: value[n],
            on: which != 0 || !sync,
        };
        let mut cells: Vec<Cell> = (0..3).map(cell).collect();
        if which == 0 {
            cells.push(Cell { name: t!("Непрозрачность").to_owned(), at: (558.0, 58.0, 62.0), value: alpha, on: true });
        }
        let typed = form.cells(&cells, 1.0, &number);
        if let Some(v) = typed.and_then(|t| t.0[3]).filter(|_| which == 0) {
            doc.edit("Непрозрачность материала", s, |p| p.materials[i].diffuse[3] = limit(v));
        }
        let next = picked.or_else(|| {
            let row = typed.filter(|t| t.0[..3].iter().any(Option::is_some))?;
            let mut next = value;
            row.put(&mut next);
            Some(next.map(limit))
        });
        let Some(next) = next else { return };
        doc.edit_merged(label, s, (which as u64 + 1) << 48 | i as u64, |p| {
            let m = &mut p.materials[i];
            match which {
                0 => m.diffuse[..3].copy_from_slice(&next),
                1 => m.specular = next,
                _ => m.ambient = next,
            }
            if sync && which == 0 {
                m.ambient = next;
            }
        });
    };
    color(form, &mut model.doc, 58.0, t!("Рассеян:"), t!("Рассеянный"), [r, g, b], 0);
    color(form, &mut model.doc, 79.0, t!("Блик:"), t!("Блик"), m.specular, 1);
    form.part(!sync, |form| color(form, &mut model.doc, 101.0, t!("Фоновый:"), t!("Фоновый"), m.ambient, 2));
    let doc = &mut model.doc;
    form.label(482.0, 61.0, 74.0, t!("Прозрачность:"));
    form.label(482.0, 82.0, 74.0, t!("Сила блика:"));
    if let Some(v) = form.num(t!("Сила блика"), 558.0, 79.0, 62.0, m.specular_power) {
        doc.edit("Степень блика", s, |p| p.materials[i].specular_power = v);
    }
    if form.check(486.0, 102.0, 138.0, t!("Фоновый-Рассеян"), state.sync_ambient) {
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
    if let Some(v) = form.combo(t!("Чем рисовать"), 332.0, 146.0, 62.0, &draws, Some(if points { 1 } else { usize::from(lines) * 2 }))
    {
        doc.edit("Отрисовка материала", s, |p| {
            p.materials[i].flags.set(MaterialFlags::POINTS, v == 1);
            p.materials[i].flags.set(MaterialFlags::LINES, v == 2);
        });
    }

    form.group(405.0, 130.0, 223.0, 68.0, t!("Контур"));
    let edge = m.edge_color;
    if let Some(v) = swatch(form, t!("Цвет контура"), 467.0, 145.0, [edge[0], edge[1], edge[2]]) {
        doc.edit_merged("Цвет контура", s, 9 << 48 | i as u64, |p| p.materials[i].edge_color[..3].copy_from_slice(&v));
    }
    let tag = form.c.last.take();
    form.label(512.0, 148.0, 58.0, t!("Толщина:"));
    if let Some(v) = form.num(t!("Толщина контура"), 572.0, 145.0, 34.0, m.edge_size) {
        doc.edit("Толщина контура", s, |p| p.materials[i].edge_size = v);
    }
    form.bold(612.0, 156.0, "A");
    form.tag = tag;
    if let Some(row) = form.row(t!("Контур"), &[415.0, 467.0, 519.0, 571.0], 170.0, 49.0, &edge, 1.0) {
        doc.edit("Цвет контура", s, |p| {
            row.put(&mut p.materials[i].edge_color);
            p.materials[i].edge_color = p.materials[i].edge_color.map(limit);
        });
    }

    form.group(176.0, 204.0, 452.0, 100.0, t!("Текстуры"));
    let both = s.union(Sections::TEXTURES);
    let path = |model: &OpenModel, t: i32| item(&model.doc.pmx().textures, t).cloned().unwrap_or_default();
    form.label(181.0, 225.0, 43.0, t!("Основ.:"));
    let old = path(model, m.texture);
    if let Some(v) = form.slow(|f| f.line(t!("Текстура"), 225.0, 222.0, 161.0, &old)) {
        model.doc.edit("Текстура материала", both, |p| p.materials[i].texture = texture_number(p, &v));
    }
    if let Some(v) = picture(form, model, thumbs, t!("Текстура"), 391.0, 221.0, m.texture) {
        model.doc.edit("Текстура материала", s, |p| p.materials[i].texture = v);
    }
    form.label(181.0, 251.0, 43.0, t!("Сфера:"));
    let old = path(model, m.sphere);
    if let Some(v) = form.slow(|f| f.line(t!("Сфера"), 225.0, 249.0, 161.0, &old)) {
        model.doc.edit("Сфера материала", both, |p| p.materials[i].sphere = texture_number(p, &v));
    }
    if let Some(v) = picture(form, model, thumbs, t!("Сфера"), 391.0, 248.0, m.sphere) {
        model.doc.edit("Сфера материала", s, |p| p.materials[i].sphere = v);
    }
    let modes = [t!("Откл. Сферу"), t!("Умножить"), t!("Добавить"), t!("Вычесть")].map(str::to_owned);
    if let Some(v) = form.combo(t!("Режим сферы"), 419.0, 248.0, 87.0, &modes, Some(m.sphere_mode.to_byte().min(3).into())) {
        model.doc.edit("Режим сферы", s, |p| p.materials[i].sphere_mode = SphereMode::from_byte(v as u8));
    }
    form.label(417.0, 225.0, 66.0, t!("Тун-шейдер:"));
    let (shared, own) = match m.toon {
        Toon::Shared(n) => (usize::from(n) + 1, -1),
        Toon::Texture(t) => (0, t),
    };
    let names: Vec<String> = std::iter::once("-".to_owned()).chain((1..=10).map(|n| format!("toon{n:02}.bmp"))).collect();
    let old = if shared > 0 { names.get(shared).cloned().unwrap_or_default() } else { path(model, own) };
    if let Some(v) = form.slow(|f| f.line("Toon", 484.0, 222.0, 107.0, &old)) {
        model.doc.edit("Toon материала", both, |p| {
            p.materials[i].toon = shared_toon(&v).map_or_else(|| Toon::Texture(texture_number(p, &v)), Toon::Shared);
        });
    }
    if let Some(v) = picture(form, model, thumbs, "Toon", 598.0, 221.0, own) {
        model.doc.edit("Toon материала", s, |p| p.materials[i].toon = Toon::Texture(v));
    }
    if let Some(v) = form.combo(t!("Обычный toon"), 512.0, 248.0, 110.0, &names, Some(shared)) {
        model.doc.edit("Toon материала", s, |p| {
            p.materials[i].toon = if v == 0 { Toon::Texture(-1) } else { Toon::Shared(v as u8 - 1) };
        });
    }
    form.label(181.0, 280.0, 43.0, t!("Прим.:"));
    let rect = form.at(225.0, 276.0, 397.0, 22.0);
    if let Some(v) = form.area(t!("Заметка"), rect, &m.memo) {
        model.doc.edit_merged("Заметка материала", s, 10 << 48 | i as u64, |p| p.materials[i].memo = v);
    }
}
