//! Отчёт «Проверка состояния PMX» старого редактора: разделы, в каждом — строки
//! «что проверено: сколько | ... ○ OK» или что не так и номера виновных.

use std::collections::{HashMap, HashSet};
use std::fmt::Display;
use std::fmt::Write as _;

use mmd_format::pmx::*;

/// Перевод надписи. Места `{}` заполняет сам отчёт.
type Translate<'a> = &'a dyn Fn(&'static str) -> &'static str;

/// Каким фильтром прячется строка о беде: △ или ×.
const WARNING: usize = 1;
const ERROR: usize = 2;

struct Writer<'a> {
    tr: Translate<'a>,
    /// Нажатые кнопки фильтра: ○, △, ×.
    shown: [bool; 3],
    text: String,
    /// Строки нынешнего раздела; пустой раздел не печатается.
    lines: String,
    title: &'static str,
}

impl Writer<'_> {
    fn section(&mut self, title: &'static str) {
        self.finish();
        self.title = title;
    }

    fn finish(&mut self) {
        if !self.lines.is_empty() {
            let _ = write!(self.text, "■ {}\n{}\n", (self.tr)(self.title), self.lines);
            self.lines.clear();
        }
    }

    /// `head` — начало строки до «... », `trouble` — что сказать, если проверка не пройдена.
    fn line(&mut self, head: &str, good: bool, filter: usize, trouble: &str) {
        let (shown, text) = if good { (self.shown[0], "○ OK") } else { (self.shown[filter], trouble) };
        if shown {
            let _ = writeln!(self.lines, "{head} ... {text}");
        }
    }

    /// Строка с числом, которое должно быть нулевым.
    fn count(&mut self, name: &'static str, count: usize, filter: usize, trouble: &'static str) {
        let (head, trouble) = (self.head(name, &count), (self.tr)(trouble));
        self.line(&head, count == 0, filter, trouble);
    }

    /// То же, но за словами о беде идут номера виновных.
    fn guilty(&mut self, name: &'static str, guilty: &[usize], filter: usize, trouble: &'static str) {
        let numbers: Vec<String> = guilty.iter().map(usize::to_string).collect();
        let (head, trouble) = (self.head(name, &guilty.len()), format!("{}\n({})", (self.tr)(trouble), numbers.join(",")));
        self.line(&head, guilty.is_empty(), filter, &trouble);
    }

    fn head(&self, name: &'static str, value: &dyn Display) -> String {
        format!("{} |", (self.tr)(name).replacen("{}", &value.to_string(), 1))
    }
}

fn within(i: i32, count: usize) -> bool {
    usize::try_from(i).is_ok_and(|i| i < count)
}

fn which<T>(all: &[T], bad: impl Fn(usize, &T) -> bool) -> Vec<usize> {
    all.iter().enumerate().filter(|(i, one)| bad(*i, one)).map(|(i, _)| i).collect()
}

/// Объекты без имени и те, чьё имя уже занято объектом выше.
fn names<T>(all: &[T], name: impl Fn(&T) -> &str) -> [Vec<usize>; 2] {
    let mut seen = HashSet::new();
    let doubled = (0..all.len()).filter(|i| !seen.insert(name(&all[*i]))).collect();
    [which(all, |_, one| name(one).is_empty()), doubled]
}

/// Отчёт о модели. `exists` отвечает, есть ли файл текстуры с таким путём,
/// `shown` — какие строки печатать: ○, △, ×.
pub fn report(p: &Pmx, exists: &dyn Fn(&str) -> bool, shown: [bool; 3], tr: Translate<'_>) -> String {
    let mut w = Writer { tr, shown, text: String::new(), lines: String::new(), title: "" };
    w.section("Формат");
    let uv = p.header.additional_uv_count;
    let head = w.head("Добавочных UV: {}", &uv);
    w.line(&head, uv <= 4, ERROR, tr("× Неверное число добавочных UV."));
    w.section("Модель");
    let head = w.head("Имя: {}", &p.info.name);
    w.line(&head, !p.info.name.is_empty(), WARNING, tr("△ Пустое имя модели."));
    w.line(&format!("{} |", tr("Комменты : (*******)")), !p.info.comment.is_empty(), WARNING, tr("△ Нет комментов."));
    vertices(&mut w, p);
    faces(&mut w, p);
    materials(&mut w, p, exists);
    bones(&mut w, p);
    morphs(&mut w, p);
    frames(&mut w, p);
    physics(&mut w, p);
    soft_bodies(&mut w, p);
    w.finish();
    w.text
}

fn vertices(w: &mut Writer<'_>, p: &Pmx) {
    let (mut normals, mut weights, mut empty, mut sdef) = (0, 0, 0, 0);
    let bone = |b: &i32| within(*b, p.bones.len());
    for v in &p.vertices {
        normals += usize::from(v.normal == [0.0; 3] || v.normal.iter().any(|x| !x.is_finite()));
        let fits = match &v.skinning {
            Skinning::Bdef1 { bone: own } => bone(own),
            Skinning::Bdef2 { bones, .. } => bones.iter().all(bone),
            Skinning::Bdef4 { bones, .. } => bones.iter().all(bone),
            Skinning::Sdef { bones, c, r0, r1, .. } => {
                empty += usize::from([c, r0, r1].iter().all(|at| **at == [0.0; 3]));
                let fits = bones.iter().all(bone);
                sdef += usize::from(!fits);
                fits
            }
            // QDEF старый редактор не проверяет.
            Skinning::Qdef { .. } => true,
        };
        weights += usize::from(!fits);
    }
    let used: HashSet<u32> = p.faces.iter().copied().collect();
    let alone = (0..p.vertices.len()).filter(|v| !used.contains(&(*v as u32))).count();
    w.section("Вершины");
    w.count("Нормалей с ошибками: {}", normals, ERROR, "× Надо исправить нормали.");
    w.count("Весов с ошибками: {}", weights, ERROR, "× Надо выполнить нормализацию веса.");
    w.count("Пустые SDEF: {}", empty, ERROR, "× Надо исправить SDEF.");
    w.count("Неверных ссылок костей SDEF: {}", sdef, ERROR, "× Надо исправить ссылки костей SDEF или BDEF2.");
    w.count("Вершин без полигонов: {}", alone, WARNING, "△ Надо исправить одиночные вершины.");
}

/// Материал каждого треугольника; лишние треугольники достаются первому.
fn material_map(p: &Pmx) -> Vec<usize> {
    let count = p.faces.len() / 3;
    let own = p.materials.iter().enumerate();
    let mut map: Vec<usize> =
        own.flat_map(|(i, m)| std::iter::repeat_n(i, (m.index_count.max(0) as usize / 3).min(count))).take(count).collect();
    map.resize(count, 0);
    map
}

fn faces(w: &mut Writer<'_>, p: &Pmx) {
    let missing = |v: &u32| *v as usize >= p.vertices.len();
    let map = material_map(p);
    // Точкам и линиям одинаковые углы разрешены.
    let thin = |t: usize| p.materials.get(map[t]).is_some_and(|m| matches!(m.flags, MaterialFlags::LINES | MaterialFlags::POINTS));
    let (mut bad, mut doubled, mut seen) = (0, 0, HashSet::new());
    for (t, corners) in p.faces.as_chunks::<3>().0.iter().enumerate() {
        let [a, b, c] = corners;
        bad += usize::from(corners.iter().any(missing) || !thin(t) && (a == b || a == c || b == c));
        doubled += usize::from(!seen.insert(corners));
    }
    w.section("Полигоны");
    w.count("Неверных ссылок: {}", p.faces.iter().filter(|v| missing(v)).count(), ERROR, "× Надо исправить ссылки на полигоны.");
    w.count("Полигонов с ошибками : {}", bad, ERROR, "× Надо исправить полигоны.");
    w.count("Дублей полигонов : {}", doubled, WARNING, "△ Надо убрать дубли полигонов.");
}

fn materials(w: &mut Writer<'_>, p: &Pmx, exists: &dyn Fn(&str) -> bool) {
    let all = &p.materials;
    let path = |i: i32| usize::try_from(i).ok().and_then(|i| p.textures.get(i)).map_or("", String::as_str);
    let lost = |path: &str| !path.is_empty() && !exists(path);
    let standard = |path: &str| path == "toon0.bmp" || (1..=10).any(|n| path == format!("toon{n:02}.bmp"));
    let [unnamed, doubled] = names(all, |m| &m.name);
    w.section("Материал");
    w.guilty("Пустые имена : {}", &unnamed, WARNING, "△ Некоторые материалы без имени.");
    w.guilty("Одинаковых имён : {}", &doubled, ERROR, "× Надо исправить одинаковые имена материалов.");
    w.guilty("Без полигонов : {}", &which(all, |_, m| m.index_count <= 0), WARNING, "△ Некоторые материалы без полигонов.");
    w.guilty("Без текстуры : {}", &which(all, |_, m| lost(path(m.texture))), ERROR, "× Надо исправить текстуру у материалов.");
    w.guilty("Без сферы : {}", &which(all, |_, m| lost(path(m.sphere))), ERROR, "× Надо исправить сферу у материалов.");
    let off = which(all, |_, m| !path(m.sphere).is_empty() && m.sphere_mode == SphereMode::None);
    w.guilty("Без режима сферы : {}", &off, ERROR, "× Надо исправить сферу у материалов.");
    let toon = which(all, |_, m| matches!(m.toon, Toon::Texture(i) if !standard(path(i)) && lost(path(i))));
    w.guilty("Не найден Тун-шейдер : {}", &toon, ERROR, "× Надо исправить файл тун-шейдера у материалов.");
    // Старый редактор печатает сумму, но с числом полигонов её не сверяет.
    let sum = all.iter().map(|m| i64::from(m.index_count)).sum::<i64>() / 3;
    let head = w.head("Полигонов у материалов : {}", &sum);
    w.line(&head, true, ERROR, "");
}

/// Кости, чьи родители ведут по кругу к ним самим; от каждого круга — первая.
fn looped(bones: &[Bone]) -> Vec<usize> {
    let mut found: Vec<usize> = Vec::new();
    for i in 0..bones.len() {
        let mut now = i;
        for _ in 0..=bones.len() {
            let parent = bones[now].parent;
            let Some(parent) = usize::try_from(parent).ok().filter(|p| *p < bones.len() && !found.contains(p)) else { break };
            if parent == i {
                found.push(i);
                break;
            }
            now = parent;
        }
    }
    found
}

fn bones(w: &mut Writer<'_>, p: &Pmx) {
    let all = &p.bones;
    let fits = |i: i32| within(i, all.len());
    // Ссылка на другую кость, которая считается позже этой.
    let late = |i: usize, bone: &Bone, other: i32| {
        if !fits(other) || other as usize == i {
            return false;
        }
        let from = &all[other as usize];
        let turn = |b: &Bone, i: usize| (b.flags.contains(BoneFlags::AFTER_PHYSICS), b.layer, i);
        turn(from, other as usize) > turn(bone, i)
    };
    let broken = |i: usize, other: i32| other != NONE && (!fits(other) || other as usize == i);
    let giver = |b: &Bone| if b.has_inherit() { b.inherit_parent } else { NONE };
    let ik = |b: &Bone| b.flags.contains(BoneFlags::IK);
    let [unnamed, doubled] = names(all, |b| &b.name);
    w.section("Кости");
    let (head, none) = (w.head("Количество : {}", &all.len()), (w.tr)("× Кости не найдены."));
    w.line(&head, !all.is_empty(), ERROR, none);
    w.guilty("Без имени : {}", &unnamed, ERROR, "× Надо всем костям задать имя.");
    w.guilty("Одинаковых имён : {}", &doubled, ERROR, "× Надо исправить одинаковые имена костей.");
    w.guilty("Циклические ссылки : {}", &looped(all), ERROR, "× Надо исправить кости с циклической ссылкой.");
    w.guilty("Нарушений порядка : {}", &which(all, |i, b| late(i, b, b.parent)), ERROR, "× Надо исправить последовательность костей.");
    w.guilty("Без родителя : {}", &which(all, |i, b| broken(i, b.parent)), ERROR, "× Надо исправить кости без родителя.");
    let order = which(all, |i, b| late(i, b, giver(b)));
    w.guilty("Нарушений порядка присоединений : {}", &order, ERROR, "× Надо исправить порядок присоединений костей.");
    let wrong = which(all, |i, b| broken(i, giver(b)));
    w.guilty("Некорректных ссылок на родителя : {}", &wrong, ERROR, "× Надо исправить ссылки родительской кости.");
    let tail = which(all, |_, b| b.flags.contains(BoneFlags::TAIL_IS_BONE) && b.tail_bone != NONE && !fits(b.tail_bone));
    w.guilty("Пустых ссылок : {}", &tail, ERROR, "× Надо исправить пустые ссылки на кость.");
    let empty = which(all, |_, b| b.has_inherit() && !fits(b.inherit_parent));
    w.guilty("Пустые ссылки на родителя : {}", &empty, ERROR, "× Надо исправить пустые ссылки на родителя.");
    let target = which(all, |_, b| ik(b) && !fits(b.ik.target));
    w.guilty("Некорректных связей IK : {}", &target, ERROR, "× Надо исправить некорректные связи IK.");
    let links = which(all, |_, b| ik(b) && b.ik.links.iter().any(|l| !fits(l.bone)));
    w.guilty("Некорректных ссылок IK : {}", &links, ERROR, "× Надо исправить некорректные ссылки IK.");
}

fn morphs(w: &mut Writer<'_>, p: &Pmx) {
    let stray = |morph: &Morph| {
        let vertex = |v: u32| v as usize >= p.vertices.len();
        match &morph.offsets {
            MorphOffsets::Vertex(all) => all.iter().any(|o| vertex(o.vertex)),
            MorphOffsets::Uv { offsets, .. } => offsets.iter().any(|o| vertex(o.vertex)),
            MorphOffsets::Bone(all) => all.iter().any(|o| !within(o.bone, p.bones.len())),
            MorphOffsets::Impulse(all) => all.iter().any(|o| !within(o.rigid_body, p.rigid_bodies.len())),
            MorphOffsets::Material(all) => all.iter().any(|o| o.material != NONE && !within(o.material, p.materials.len())),
            MorphOffsets::Group(all) | MorphOffsets::Flip(all) => all.iter().any(|o| !within(o.morph, p.morphs.len())),
        }
    };
    let [unnamed, doubled] = names(&p.morphs, |m| &m.name);
    w.section("Морф");
    w.guilty("Без имени : {}", &unnamed, ERROR, "× Надо задать всем морфам имена.");
    w.guilty("Одинаковые имена : {}", &doubled, ERROR, "× Надо устранить одинаковые имена.");
    w.guilty("Неверных смещений : {}", &which(&p.morphs, |_, m| stray(m)), ERROR, "× Надо исправить смещение элементов морфа.");
}

fn frames(w: &mut Writer<'_>, p: &Pmx) {
    let all = &p.display_frames;
    // Кости и морфы: уже встреченные и встреченные снова.
    let (mut seen, mut again) = (HashSet::new(), [Vec::new(), Vec::new()]);
    for item in all.iter().flat_map(|f| &f.items).filter(|item| !seen.insert(**item)) {
        let (kind, i) = match item {
            FrameItem::Bone(i) => (0, *i),
            FrameItem::Morph(i) => (1, *i),
        };
        again[kind].push(i);
    }
    // У рамки смотрят только на первую неверную ссылку.
    let first = |f: &DisplayFrame| {
        f.items.iter().copied().find(|item| match item {
            FrameItem::Bone(i) => !within(*i, p.bones.len()),
            FrameItem::Morph(i) => !within(*i, p.morphs.len()),
        })
    };
    let [unnamed, doubled] = names(all, |f| &f.name);
    w.section("Контроллеры");
    w.guilty("Пустые имена : {}", &unnamed, ERROR, "× Надо указать имена.");
    w.guilty("Одинаковых имён : {}", &doubled, ERROR, "× Надо устранить одинаковые имена.");
    let free = which(&p.bones, |i, b| b.flags.contains(BoneFlags::VISIBLE) && !seen.contains(&FrameItem::Bone(i as i32)));
    w.guilty("Незарегистрированные кости : {}", &free, WARNING, "△ Некоторые кости незарегистрированы.");
    let free = which(&p.morphs, |i, _| !seen.contains(&FrameItem::Morph(i as i32)));
    w.guilty("Незарегистрированные морфы : {}", &free, WARNING, "△ Найдены незарегистрированные морфы.");
    let [bones, morphs] = again.map(|all| all.into_iter().filter_map(|i| usize::try_from(i).ok()).collect::<Vec<_>>());
    w.guilty("Одинаково зарегистрированные кости  : {}", &bones, ERROR, "× Эти кости зарегистрированы в контроллерах повторно.");
    w.guilty("Одинаково зарегистрированные морфы : {}", &morphs, ERROR, "× Эти морфы зарегистрированы в контроллерах повторно.");
    let bones = which(all, |_, f| matches!(first(f), Some(FrameItem::Bone(_))));
    w.guilty("Пустые ссылки на кости : {}", &bones, ERROR, "× Надо исправить кости в этих контроллерах.");
    let morphs = which(all, |_, f| matches!(first(f), Some(FrameItem::Morph(_))));
    w.guilty("Пустые ссылки на морфы : {}", &morphs, ERROR, "× Надо исправить морфы в этих контроллерах.");
    // Обе строки старый редактор печатает по одному и тому же признаку.
    let face = all.iter().rev().find(|f| f.special && f.name == "表情");
    let clean = face.is_none_or(|f| f.items.iter().all(|item| matches!(item, FrameItem::Morph(_))));
    let tr = w.tr;
    w.line(tr("Состояние регистрации :"), clean, ERROR, tr("× В контроллере мимики зарегистрированы кости."));
    w.line(tr("Состояние системы :"), clean, ERROR, tr("× Контроллеры Root и мимики настроены неверно."));
}

fn physics(w: &mut Writer<'_>, p: &Pmx) {
    let bodies = &p.rigid_bodies;
    let [unnamed, doubled] = names(bodies, |b| &b.name);
    w.section("Каркасы");
    w.guilty("Пустые имена : {}", &unnamed, WARNING, "△ Некоторые каркасы без имени.");
    w.guilty("Одинаковые имена : {}", &doubled, ERROR, "× Надо исправить одинаковые имена каркасов.");
    let lost = which(bodies, |_, b| b.bone != NONE && !within(b.bone, p.bones.len()));
    w.guilty("Некорректных ссылок костей : {}", &lost, ERROR, "× Надо исправить кости у каркасов.");
    let [unnamed, doubled] = names(&p.joints, |j| &j.name);
    w.section("Привязки");
    w.guilty("Пустые имена : {}", &unnamed, WARNING, "△ Некоторые привязки без имени.");
    w.guilty("Одинаковые имена : {}", &doubled, ERROR, "× Надо исправить одинаковые имена привязок.");
    let end = |pick: fn(&Joint) -> i32| which(&p.joints, |_, j| !within(pick(j), bodies.len()));
    // Буква в обеих строках одна: так подписано в старом редакторе.
    let name = "Некорректных ссылок каркаса А : {}";
    w.guilty(name, &end(|j| j.body_a), ERROR, "× Надо исправить каркас А у привязок.");
    w.guilty(name, &end(|j| j.body_b), ERROR, "× Надо исправить каркас Б у привязок.");
}

fn soft_bodies(w: &mut Writer<'_>, p: &Pmx) {
    let all = &p.soft_bodies;
    let map = material_map(p);
    let mut reached: HashMap<i32, HashSet<u32>> = HashMap::new();
    for (corners, material) in p.faces.as_chunks::<3>().0.iter().zip(&map) {
        reached.entry(*material as i32).or_default().extend(corners);
    }
    // Номер тела повторяется столько раз, сколько в нём таких ошибок.
    let [mut body, mut vertex, mut twice, mut outside] = [const { Vec::<usize>::new() }; 4];
    for (n, soft) in all.iter().enumerate() {
        let held: HashSet<u32> = soft.anchors.iter().map(|a| a.vertex).collect();
        let own = reached.get(&soft.material);
        let stray = |v: &u32| soft.material != NONE && own.is_none_or(|own| !own.contains(v));
        let missing = |v: &u32| *v as usize >= p.vertices.len();
        let anchors = || soft.anchors.iter().map(|a| &a.vertex);
        body.extend(soft.anchors.iter().filter(|a| !within(a.rigid_body, p.rigid_bodies.len())).map(|_| n));
        twice.extend(soft.pins.iter().filter(|v| held.contains(v)).map(|_| n));
        let (strays, lost) = (anchors().filter(|v| stray(v)).count(), anchors().filter(|v| missing(v)).count());
        outside.extend(std::iter::repeat_n(n, if strays == 0 { usize::from(soft.pins.iter().any(stray)) } else { strays }));
        let pins = if lost == 0 { soft.pins.iter().filter(|v| missing(v)).count() } else { 0 };
        vertex.extend(std::iter::repeat_n(n, lost + pins));
    }
    let [unnamed, doubled] = names(all, |s| &s.name);
    w.section("Мягкие тела");
    // Знак △, а прячет строку кнопка ×.
    w.guilty("Пустые имена : {}", &unnamed, ERROR, "△ Некоторые мягкие тела без имени.");
    w.guilty("Одинаковые имена : {}", &doubled, ERROR, "× Надо исправить одинаковые имена мягких тел.");
    let material = which(all, |_, s| s.material != NONE && !within(s.material, p.materials.len()));
    w.guilty("Неверных ссылок на материал : {}", &material, ERROR, "× Надо исправить материал у мягких тел.");
    w.guilty("Неверных ссылок на каркас : {}", &body, ERROR, "× Надо исправить каркасы у мягких тел.");
    w.guilty("Неверных ссылок на вершину : {}", &vertex, ERROR, "× Надо исправить вершины у мягких тел.");
    w.guilty("Одинаковых ссылок на вершину : {}", &twice, ERROR, "× У этих мягких тел одна вершина и закреплена, и привязана к каркасу.");
    w.guilty("Материал вне исходной вершины : {}", &outside, ERROR, "× У этих мягких тел есть вершины не из их материала.");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &'static str) -> &'static str {
        text
    }

    #[test]
    fn a_clean_model_is_reported_by_sections() {
        let text = report(&crate::merge::blank(), &|_| true, [true; 3], &plain);
        for title in
            ["Формат", "Модель", "Вершины", "Полигоны", "Материал", "Кости", "Морф", "Контроллеры", "Каркасы", "Привязки", "Мягкие тела"]
        {
            assert!(text.contains(&format!("■ {title}\n")), "{title}: {text}");
        }
        assert!(text.starts_with("■ Формат\nДобавочных UV: 0 | ... ○ OK\n\n■ Модель\n"), "{text}");
        assert!(text.contains("\nНормалей с ошибками: 0 | ... ○ OK\n"), "{text}");
        assert!(text.contains("\nСостояние регистрации : ... ○ OK\nСостояние системы : ... ○ OK\n\n■ Каркасы\n"), "{text}");
        assert_eq!(report(&crate::merge::blank(), &|_| true, [false; 3], &plain), "");
    }

    #[test]
    fn troubles_name_their_objects_and_hide_by_filter() {
        let bone = |name: &str, parent| Bone { name: name.into(), parent, ..Bone::default() };
        let mut p = Pmx { bones: vec![bone("a", 2), bone("a", -1), bone("", 0), bone("b", 9)], ..Pmx::default() };
        p.vertices = vec![Vertex { normal: [0.0; 3], ..Vertex::default() }; 4];
        p.vertices[1].skinning = Skinning::Bdef2 { bones: [0, -1], weight: 1.0 };
        p.faces = vec![0, 1, 2, 0, 1, 2, 0, 0, 1, 0, 1, 7];
        p.textures = vec!["нет.png".into(), "toon03.bmp".into()];
        let material = Material { name: "m".into(), index_count: 6, texture: 0, sphere: 0, toon: Toon::Texture(1), ..Material::default() };
        p.materials = vec![material.clone(), material];
        let text = report(&p, &|_| false, [false, true, true], &plain);
        for line in [
            "Нормалей с ошибками: 4 | ... × Надо исправить нормали.\n",
            "Весов с ошибками: 1 | ... × ",
            "Вершин без полигонов: 1 | ... △ ",
            "Неверных ссылок: 1 | ... × ",
            "Полигонов с ошибками : 2 | ... × ",
            "Дублей полигонов : 1 | ... △ ",
            "Одинаковых имён : 1 | ... × Надо исправить одинаковые имена материалов.\n(1)\n",
            "Без текстуры : 2 | ... × Надо исправить текстуру у материалов.\n(0,1)\n",
            "Без режима сферы : 2 | ... × ",
            "Одинаковых имён : 1 | ... × Надо исправить одинаковые имена костей.\n(1)\n",
            "Циклические ссылки : 1 | ... × Надо исправить кости с циклической ссылкой.\n(0)\n",
            "Нарушений порядка : 1 | ... × Надо исправить последовательность костей.\n(0)\n",
            "Без родителя : 1 | ... × Надо исправить кости без родителя.\n(3)\n",
            "Незарегистрированные кости : 4 | ... △ Некоторые кости незарегистрированы.\n(0,1,2,3)\n",
        ] {
            assert!(text.contains(line), "{line}\n{text}");
        }
        assert!(!text.contains("○") && !text.contains("■ Формат") && !text.contains("Тун-шейдер"), "{text}");
        let text = report(&p, &|_| false, [false, false, true], &plain);
        assert!(!text.contains("△") && text.contains("×"), "{text}");
    }
}
