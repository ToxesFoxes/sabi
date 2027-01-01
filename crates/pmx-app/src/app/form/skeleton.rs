//! Вкладки «Кости», «Морф» и «Контроллеры».

use mmd_format::pmx::{Bone, BoneFlags, DisplayFrame, FrameItem, IkLink, Morph, MorphPanel};
use pmx_doc::morphs as offsets;
use pmx_doc::transform::{euler_matrix, matrix_euler};

use super::*;

const DEGREES: f32 = 180.0 / std::f32::consts::PI;
const S: Sections = Sections::BONES;
const NO_LIMIT: IkLimit = IkLimit { lower: [0.0; 3], upper: [0.0; 3] };

/// Ссылка нарушает порядок: `first` должна считаться раньше `second`. Сначала смотрят, какая из них
/// после физики, потом на уровень, потом на место в списке.
fn wrong(p: &Pmx, first: i32, second: i32) -> bool {
    let place = |b: i32| item(&p.bones, b).map(|bone| (bone.flags.contains(BoneFlags::AFTER_PHYSICS), bone.layer, b));
    matches!((place(first), place(second)), (Some(a), Some(b)) if a >= b)
}

/// Ряды, у которых вместо подписи признак кости, «Смещ.:» и «Лимит:»: признак, название правки и сами числа.
type Flagged = (BoneFlags, &'static str, fn(&mut Bone) -> &mut [f32; 3]);
const FLAGGED: [Flagged; 2] =
    [(BoneFlags::TAIL_IS_BONE, "Хвост кости", |b| &mut b.tail_offset), (BoneFlags::FIXED_AXIS, "Фиксированная ось", |b| &mut b.fixed_axis)];

/// Записать введённое в `n`-й из таких рядов костям `each`. Нескольким костям вставка из меню подписи раздаёт
/// и признак первой: он и есть подпись. PMX Editor числа при этом терял.
fn put_flagged(doc: &mut Document, n: usize, (row, from_menu): (Typed, bool), each: &[usize]) {
    let (flag, label, numbers) = FLAGGED[n];
    if let (true, [first, _, ..]) = (from_menu, each) {
        let on = doc.pmx().bones[*first].flags.contains(flag);
        return doc.edit("Свойства кости", S, |p| {
            for i in each {
                p.bones[*i].flags.set(flag, on);
                row.put(numbers(&mut p.bones[*i]));
            }
        });
    }
    doc.edit(label, S, |p| each.iter().for_each(|i| row.put(numbers(&mut p.bones[*i]))));
}

/// Чьи пределы: имена кости IK и кости звена.
fn limit_key(p: &Pmx, ik: usize, link: &IkLink) -> (String, String) {
    (p.bones[ik].name.clone(), item(&p.bones, link.bone).map(|b| b.name.clone()).unwrap_or_default())
}

/// Изменить пределы звеньев. Пока пределы звена выключены, файл их не хранит, и набранное помнит форма.
fn set_limits(doc: &mut Document, state: &mut FormState, i: usize, chosen: &[usize], change: impl Fn(&mut IkLimit)) {
    let (on, off): (Vec<usize>, Vec<usize>) = chosen.iter().partition(|n| doc.pmx().bones[i].ik.links[**n].limit.is_some());
    for n in off {
        let key = limit_key(doc.pmx(), i, &doc.pmx().bones[i].ik.links[n]);
        change(state.limits.entry(key).or_insert(NO_LIMIT));
    }
    if !on.is_empty() {
        doc.edit("Пределы углов звена IK", S, |p| {
            let links = &mut p.bones[i].ik.links;
            on.iter().for_each(|n| links[*n].limit.as_mut().into_iter().for_each(&change));
        });
    }
}

/// Включить или выключить пределы. Числа у каждого звена остаются свои.
fn switch_limits(doc: &mut Document, state: &mut FormState, i: usize, chosen: &[usize], on: bool) {
    let limits: Vec<Option<IkLimit>> = chosen
        .iter()
        .map(|n| {
            let link = &doc.pmx().bones[i].ik.links[*n];
            let key = limit_key(doc.pmx(), i, link);
            if let Some(own) = link.limit {
                state.limits.insert(key, own);
                return on.then_some(own);
            }
            on.then(|| state.limits.get(&key).copied().unwrap_or(NO_LIMIT))
        })
        .collect();
    doc.edit("Пределы углов звена IK", S, |p| {
        chosen.iter().zip(limits).for_each(|(n, limit)| p.bones[i].ik.links[*n].limit = limit);
    });
}

pub(super) fn bone(
    form: &mut Form<'_>,
    model: &mut OpenModel,
    state: &mut FormState,
    index: Option<usize>,
    marks: bool,
    wishes: &mut Vec<Wish>,
) {
    use super::kinds::Each;
    let chosen = model.selection.bone.all();
    // Кому достаётся набранное: всем выбранным, даже если у первого оно такое и было.
    let each = state.chosen.clone();
    let doc = &mut model.doc;
    let blank = Bone { flags: BoneFlags::empty(), local_x: [0.0; 3], local_z: [0.0; 3], ..Bone::default() };
    let b = index.and_then(|i| doc.pmx().bones.get(i)).cloned().unwrap_or(blank);
    let i = index.unwrap_or(0);
    let name = |doc: &Document, bone: i32| or_dash(item(&doc.pmx().bones, bone).map(|b| b.name.as_str())).to_owned();
    // Кнопка-переключатель признака кости.
    let flag = |form: &mut Form<'_>, doc: &mut Document, (x, y, w): (f32, f32, f32), title: &str, flag: BoneFlags| {
        let on = b.flags.contains(flag);
        if form.toggle(x, y, w, 23.0, title, on) {
            doc.edit("Свойства кости", S, |p| {
                let bone = &mut p.bones[i];
                bone.flags.set(flag, !on);
                // Ось остаётся какой была, даже нулевой, а числа IK — как у новой кости старого редактора.
                if flag == BoneFlags::IK && !on {
                    pmx_doc::ops::classic::fresh_ik(bone);
                }
            });
        }
    };

    form.label(181.0, 17.0, 54.0, t!("Имя:"));
    let english = state.english;
    if let Some(v) = form.title(237.0, 14.0, 146.0, &b.name, &b.name_en, english) {
        doc.edit("Имя кости", S, |p| {
            for i in &each {
                let bone = &mut p.bones[*i];
                rename(&mut bone.name, &mut bone.name_en, english, &v);
            }
        });
    }
    form.language(389.0, 13.0, &mut state.english);
    form.label(453.0, 16.0, 63.0, t!("Деформ.:"));
    if let Some(v) = form.int(t!("Порядок деформации"), 518.0, 13.0, 53.0, b.layer) {
        doc.edit("Слой кости", S, |p| each.iter().for_each(|i| p.bones[*i].layer = v));
    }
    flag(form, doc, (572.0, 11.0, 56.0), t!("За физ."), BoneFlags::AFTER_PHYSICS);
    form.vector(181.0, 45.0, 36.0, t!("Поз.:"));
    if let Some(row) = form.row(t!("Позиция"), &[219.0, 279.0, 339.0], 42.0, 54.0, &b.position, 1.0) {
        doc.edit("Позиция кости", S, |p| each.iter().for_each(|i| row.put(&mut p.bones[*i].position)));
    }
    form.label(399.0, 45.0, 24.0, t!("Св.:"));
    flag(form, doc, (424.0, 40.0, 45.0), t!("Вращ."), BoneFlags::ROTATABLE);
    flag(form, doc, (471.0, 40.0, 42.0), t!("Движ."), BoneFlags::MOVABLE);
    flag(form, doc, (515.0, 40.0, 32.0), t!("ИК"), BoneFlags::IK);
    flag(form, doc, (549.0, 40.0, 39.0), t!("Вид."), BoneFlags::VISIBLE);
    flag(form, doc, (590.0, 40.0, 38.0), t!("Вкл."), BoneFlags::ENABLED);
    form.label(176.0, 73.0, 60.0, t!("Род. кость:"));
    if let Some(v) = form.int(t!("Родитель"), 238.0, 70.0, 45.0, if form.on { b.parent } else { 0 }) {
        doc.edit("Родитель кости", S, |p| each.iter().for_each(|i| p.bones[*i].parent = v));
    }
    let marks = marks && form.on;
    let bad = marks && wrong(doc.pmx(), b.parent, i as i32);
    form.link_in((289.0, 73.0, 112.0), &name(doc, b.parent), Tab::Bones, b.parent, bad);

    form.group(178.0, 95.0, 226.0, 69.0, t!("Присоединить к"));
    let to_bone = b.flags.contains(BoneFlags::TAIL_IS_BONE);
    let on = form.on;
    let mut tag = None;
    for (y, title, wanted) in [(114.0, t!("Кость:"), true), (138.0, t!("Смещ.:"), false)] {
        let hit = form.radio(188.0, y, 62.0, title, on && to_bone == wanted);
        tag = form.c.last.take();
        if hit {
            doc.edit("Вид хвоста кости", S, |p| p.bones[i].flags.set(BoneFlags::TAIL_IS_BONE, wanted));
        }
    }
    if let Some(v) = form.part(!on || to_bone, |f| f.int(t!("Кость хвоста"), 252.0, 113.0, 42.0, if on { b.tail_bone } else { 0 }))
    {
        doc.edit("Хвост кости", S, |p| each.iter().for_each(|i| p.bones[*i].tail_bone = v));
    }
    let bad = marks && b.flags.contains(BoneFlags::VISIBLE) && wrong(doc.pmx(), i as i32, b.tail_bone);
    form.part(!on || to_bone, |f| f.link_in((298.0, 116.0, 74.0), &name(doc, b.tail_bone), Tab::Bones, b.tail_bone, bad));
    form.tag = tag;
    let open = !on || !to_bone;
    let row = form.row_if(open, t!("Смещение хвоста"), &[252.0, 300.0, 348.0], 137.0, 46.0, &b.tail_offset);
    if let Some(row) = row.filter(|_| open || each.len() > 1) {
        put_flagged(doc, 0, (row, form.from_menu), &each);
    }
    if form.press(374.0, 113.0, 26.0, 19.0, "<<") {
        wishes.push(Wish::BonesEach(Each::Tail));
    }

    form.label(182.0, 181.0, 36.0, t!("Доб.:"));
    flag(form, doc, (220.0, 176.0, 47.0), t!("Вращ."), BoneFlags::INHERIT_ROTATION);
    flag(form, doc, (269.0, 176.0, 47.0), t!("Движ."), BoneFlags::INHERIT_TRANSLATION);
    let idle = form.idle;
    (form.on, form.idle) = (on && b.has_inherit(), idle);
    form.label(324.0, 181.0, 46.0, t!("Темп:"));
    if let Some(v) = form.num(t!("Коэффициент"), 372.0, 178.0, 32.0, b.inherit_ratio) {
        doc.edit("Коэффициент наследования", S, |p| each.iter().for_each(|i| p.bones[*i].inherit_ratio = v));
    }
    form.label(182.0, 208.0, 44.0, t!("Родит.:"));
    flag(form, doc, (228.0, 203.0, 23.0), "L", BoneFlags::INHERIT_LOCAL);
    if let Some(v) = form.int(t!("Источник"), 256.0, 205.0, 43.0, if on { b.inherit_parent } else { 0 }) {
        doc.edit("Источник наследования", S, |p| each.iter().for_each(|i| p.bones[*i].inherit_parent = v));
    }
    let bad = marks && wrong(doc.pmx(), b.inherit_parent, i as i32);
    form.link_in((304.0, 208.0, 100.0), &name(doc, b.inherit_parent), Tab::Bones, b.inherit_parent, bad);
    form.on = on;

    flag(form, doc, (183.0, 233.0, 53.0), t!("Лимит:"), BoneFlags::FIXED_AXIS);
    let tag = form.c.last.take();
    if form.press(381.0, 235.0, 24.0, 19.0, ">") {
        wishes.push(Wish::BonesEach(Each::Axis));
    }
    form.tag = tag;
    let limited = !on || b.flags.contains(BoneFlags::FIXED_AXIS);
    let row = form.row_if(limited, t!("Ось"), &[245.0, 290.0, 335.0], 235.0, 40.0, &b.fixed_axis);
    if let Some(row) = row.filter(|_| limited || each.len() > 1) {
        put_flagged(doc, 1, (row, form.from_menu), &each);
    }
    flag(form, doc, (174.0, 261.0, 68.0), t!("Локал. ось"), BoneFlags::LOCAL_AXES);
    if form.press(217.0, 285.0, 24.0, 19.0, ">") {
        wishes.push(Wish::BonesEach(Each::Local));
    }
    form.on = on && b.flags.contains(BoneFlags::LOCAL_AXES);
    form.vector(247.0, 267.0, 18.0, "X :");
    let xs = [266.0, 314.0, 362.0];
    if let Some(row) = form.row(t!("Ось X"), &xs, 264.0, 42.0, &b.local_x, 1.0) {
        doc.edit("Локальная ось X", S, |p| each.iter().for_each(|i| row.put(&mut p.bones[*i].local_x)));
    }
    form.vector(247.0, 288.0, 18.0, "Z :");
    if let Some(row) = form.row(t!("Ось Z"), &xs, 285.0, 42.0, &b.local_z, 1.0) {
        doc.edit("Локальная ось Z", S, |p| each.iter().for_each(|i| row.put(&mut p.bones[*i].local_z)));
    }
    form.on = on;
    flag(form, doc, (426.0, 279.0, 62.0), t!("Внешний"), BoneFlags::EXTERNAL_PARENT);
    form.on = on && b.flags.contains(BoneFlags::EXTERNAL_PARENT);
    form.label(494.0, 285.0, 46.0, t!("Род. кл.:"));
    if let Some(v) = form.int(t!("Ключ внешнего родителя"), 542.0, 282.0, 61.0, b.external_key) {
        doc.edit("Ключ внешнего родителя", S, |p| each.iter().for_each(|i| p.bones[*i].external_key = v));
    }

    form.on = on;

    // У обычной кости поля IK пустые, а когда костей выбрано несколько, закрыты звенья.
    let has = b.flags.contains(BoneFlags::IK);
    form.blank = on && !has;
    form.part(!on || has, |form| ik(form, doc, state, i, &b, chosen.len() < 2));
    form.blank = false;
}

fn ik(form: &mut Form<'_>, doc: &mut Document, state: &mut FormState, i: usize, b: &Bone, single: bool) {
    let on = form.on;
    let each = state.chosen.clone();
    form.group(410.0, 66.0, 217.0, 208.0, t!("ИК - инверсная кинематика"));
    form.label(415.0, 85.0, 58.0, t!("Цель:"));
    if let Some(v) = form.int(t!("Цель IK"), 475.0, 82.0, 45.0, if on { b.ik.target } else { 0 }) {
        doc.edit("Цель IK", S, |p| each.iter().for_each(|i| p.bones[*i].ik.target = v));
    }
    let name = |doc: &Document, bone: i32| or_dash(item(&doc.pmx().bones, bone).map(|b| b.name.as_str())).to_owned();
    // У обычной кости цели нет, что бы ни помнила модель.
    let target = if on { b.ik.target } else { -1 };
    form.link((525.0, 85.0, 98.0), &name(doc, target), Tab::Bones, target);
    form.label(415.0, 109.0, 58.0, t!("Вращение:"));
    if let Some(v) = form.int(t!("Повторы IK"), 475.0, 106.0, 45.0, b.ik.loop_count) {
        doc.edit("Число повторов IK", S, |p| each.iter().for_each(|i| p.bones[*i].ik.loop_count = v));
    }
    form.label(527.0, 109.0, 34.0, t!("Угол:"));
    if let Some(v) = form.num(t!("Угол IK"), 562.0, 106.0, 57.0, b.ik.limit_angle * DEGREES) {
        doc.edit("Предельный шаг IK", S, |p| each.iter().for_each(|i| p.bones[*i].ik.limit_angle = v / DEGREES));
    }

    let links = &b.ik.links;
    state.row.truncate(links.len());
    let (chosen, main) = (state.row.all(), state.row.primary());
    let link = main.filter(|_| on).and_then(|n| links.get(n)).copied();
    // Пока звено не выбрано, поля пусты, но открыты; введённое в них пропадает.
    let idle = form.idle;
    (form.on, form.idle) = (on && single && link.is_some(), idle || on && single && link.is_none());
    form.blank |= link.is_none();
    form.label(417.0, 134.0, 32.0, t!("Соед:"));
    let bone = link.map_or(-1, |l| l.bone);
    form.link((451.0, 134.0, 172.0), &name(doc, bone), Tab::Bones, bone);
    let limited = link.is_some_and(|l| l.limit.is_some());
    let limit = link.map_or(NO_LIMIT, |l| l.limit.or_else(|| state.limits.get(&limit_key(doc.pmx(), i, &l)).copied()).unwrap_or(NO_LIMIT));
    // Пределы меняются у всех выбранных звеньев, и поля открыты, даже пока пределы выключены.
    if form.toggle(513.0, 160.0, 67.0, 23.0, t!("Лим. Угла"), limited) {
        switch_limits(doc, state, i, &chosen, !limited);
    }
    if form.press(582.0, 160.0, 36.0, 22.0, "→0") {
        set_limits(doc, state, i, &chosen, |limit| *limit = NO_LIMIT);
    }
    for (axis, letter) in ["X", "Y", "Z"].into_iter().enumerate() {
        let y = 188.0 + 25.0 * axis as f32;
        form.vector(511.0, y + 2.0, 20.0, &format!("{letter} :"));
        let cells = [
            Cell { name: t!("Предел {} от", letter), at: (531.0, y, 42.0), value: limit.lower[axis], on: true },
            Cell { name: t!("Предел {} до", letter), at: (579.0, y, 42.0), value: limit.upper[axis], on: true },
        ];
        if let Some(row) = form.several(chosen.len() > 1, |f| f.cells(&cells, DEGREES, &|v| rounded(v, 1, 2))) {
            set_limits(doc, state, i, &chosen, |limit| {
                let mut pair = [limit.lower[axis], limit.upper[axis]];
                row.put(&mut pair);
                (limit.lower[axis], limit.upper[axis]) = (pair[0], pair[1]);
            });
        }
    }
    (form.on, form.idle) = (on, idle);
    // Пока кость не выбрана, список просто пуст.
    if !on && !form.idle {
        let rect = form.at(416.0, 149.0, 91.0, 112.0);
        form.c.ui.painter().rect(rect, 0.0, Color32::WHITE, Stroke::new(1.0, Color32::from_gray(171)), StrokeKind::Inside);
        return;
    }
    // Звено без имени подписано своим местом в цепочке.
    let text = |n: usize| {
        let name = item(&doc.pmx().bones, links[n].bone).map(|b| b.name.clone()).filter(|name| !name.is_empty());
        format!("{n} : {} | {}", links[n].bone, name.unwrap_or_else(|| n.to_string()))
    };
    let rows = Rows {
        count: links.len(),
        text: &text,
        chosen: &|n| state.row.contains(n),
        main,
        reveal: false,
        marked: None,
        checks: None,
        colors: None,
        many: chosen.len() > 1,
    };
    let mut asked = state.asked.take();
    // Звенья правят только у единственной выбранной кости: у нескольких список закрыт вместе с меню.
    let open = form.idle || single;
    let copied = copied(state, &[Some(List::Bones)]).filter(|_| on);
    let mut can = able(&[], copied.is_some(), !chosen.is_empty());
    can.retain(|a| *a != RowAct::Numbers);
    let mut menu = |ui: &mut Ui| super::super::menus::of_rows(ui, super::super::menus::IK_MENU, &can, &mut asked);
    let rect = form.at(416.0, 149.0, 91.0, 112.0);
    (form.c.right, form.c.drag, form.c.bare, form.c.dim) = (Right::Keep, Drag::Range(state.row.anchor()), true, !open);
    let picked = form.c.list(t!("Звенья IK"), rect, &rows, if open { Some(&mut menu) } else { None });
    if let Some(n) = form.c.doubled.take() {
        form.jump = usize::try_from(links[n].bone).ok().map(|b| (Tab::Bones, b));
    }
    if let Some((n, modifiers)) = picked {
        pick_from(&mut state.row, form.c.dragged.take(), n, links.len(), modifiers);
    }
    if picked.is_some() || form.c.taken {
        state.focus = Focus::Rows;
    }
    match asked.filter(|a| on && open && can.contains(a)) {
        Some(RowAct::Do(action)) => {
            let order = reorder(links.len(), &state.row.all(), action);
            doc.edit("Звенья IK", S, |p| p.bones[i].ik.links = order.iter().map(|n| links[*n]).collect());
            follow(&mut state.row, &order);
        }
        Some(RowAct::All) => state.row.set_many(0..links.len(), main),
        Some(RowAct::Paste) => {
            let bones = copied.map(|(_, all)| all).unwrap_or_default();
            doc.edit("Добавить звено IK", S, |p| {
                let links = &mut p.bones[i].ik.links;
                for bone in bones.into_iter().map(|b| b as i32) {
                    if links.iter().all(|l| l.bone != bone) {
                        links.push(IkLink { bone, limit: None });
                    }
                }
                links.sort_by_key(|l| std::cmp::Reverse(l.bone));
            });
            // Номера звеньев сменились.
            state.row.set(None);
        }
        _ => {}
    }
}

/// Скопированные номера, если они из этих списков.
fn copied(state: &FormState, lists: &[Option<List>]) -> Option<(Option<List>, Vec<usize>)> {
    state.copied.clone().filter(|(list, all)| lists.contains(list) && !all.is_empty())
}

impl FormState {
    /// Открыли другую модель: пределы были у звеньев прежней, и вид выбирали её морфу.
    pub(in crate::app) fn forget_limits(&mut self) {
        self.limits.clear();
        self.kind = None;
    }

    /// Скопированные номера костей.
    pub(super) fn copied_bones(&self) -> Vec<usize> {
        copied(self, &[Some(List::Bones)]).map(|(_, all)| all).unwrap_or_default()
    }
}

/// Что сейчас можно сделать со вторым списком; `some` — в нём что-то выбрано. `extra` и номера доступны всегда.
fn able(extra: &[ListAction], paste: bool, some: bool) -> Vec<RowAct> {
    let mut can: Vec<RowAct> = extra.iter().map(|a| RowAct::Do(*a)).collect();
    if some {
        can.extend([ListAction::Remove, ListAction::Up, ListAction::Down].map(RowAct::Do));
    }
    can.extend([RowAct::Numbers, RowAct::All]);
    if paste {
        can.push(RowAct::Paste);
    }
    can
}

fn copy_numbers(form: &Form<'_>, state: &mut FormState, list: Option<List>, numbers: Vec<i32>) {
    let all: Vec<usize> = numbers.into_iter().filter_map(|n| usize::try_from(n).ok()).collect();
    form.c.ui.ctx().copy_text(super::super::bridge::joined(&all));
    state.copied = Some((list, all));
}

/// На объекты какого списка указывают строки морфа. У вершин списка в этом смысле нет.
fn list_of(rows: &MorphOffsets) -> Option<List> {
    match rows {
        MorphOffsets::Group(_) | MorphOffsets::Flip(_) => Some(List::Morphs),
        MorphOffsets::Bone(_) => Some(List::Bones),
        MorphOffsets::Material(_) => Some(List::Materials),
        MorphOffsets::Impulse(_) => Some(List::Bodies),
        MorphOffsets::Vertex(_) | MorphOffsets::Uv { .. } => None,
    }
}

fn tab_of(list: List) -> Tab {
    match list {
        List::Morphs => Tab::Morphs,
        List::Materials => Tab::Materials,
        List::Bodies => Tab::Bodies,
        _ => Tab::Bones,
    }
}

fn targets(rows: &MorphOffsets) -> Vec<i32> {
    match rows {
        MorphOffsets::Group(v) | MorphOffsets::Flip(v) => v.iter().map(|o| o.morph).collect(),
        MorphOffsets::Bone(v) => v.iter().map(|o| o.bone).collect(),
        MorphOffsets::Material(v) => v.iter().map(|o| o.material).collect(),
        MorphOffsets::Impulse(v) => v.iter().map(|o| o.rigid_body).collect(),
        MorphOffsets::Vertex(v) => v.iter().map(|o| o.vertex as i32).collect(),
        MorphOffsets::Uv { offsets: v, .. } => v.iter().map(|o| o.vertex as i32).collect(),
    }
}

/// Новый порядок строк второго списка: какая прежняя строка стоит на каждом месте.
pub(super) fn reorder(count: usize, chosen: &[usize], action: ListAction) -> Vec<usize> {
    let mut order: Vec<usize> = (0..count).collect();
    let on = |i: &usize| chosen.contains(i);
    match action {
        ListAction::Remove => order.retain(|i| !on(i)),
        ListAction::Duplicate => order = order.iter().flat_map(|i| std::iter::repeat_n(*i, 1 + usize::from(on(i)))).collect(),
        ListAction::Top | ListAction::Bottom | ListAction::Up | ListAction::Down => {
            let (up, edge) = (matches!(action, ListAction::Top | ListAction::Up), matches!(action, ListAction::Top | ListAction::Bottom));
            order = pmx_doc::ops::block_order(count, chosen, up, edge).unwrap_or(order);
        }
        _ => {}
    }
    order
}

/// Выбор строк переезжает вместе с ними.
pub(super) fn follow(row: &mut Picked, order: &[usize]) {
    let place = |old: usize| order.iter().position(|o| *o == old);
    let primary = row.primary();
    let all: Vec<usize> = row.all().into_iter().filter_map(place).collect();
    // Удалили выбранное: выбирается то, что встало на его место.
    let next = primary.filter(|_| all.is_empty() && !order.is_empty()).map(|p| p.min(order.len() - 1));
    row.set_many(all.into_iter().chain(next), primary.and_then(place));
}

const KINDS: [&str; 11] = ["Группа", "Вершина", "Кость", "UV", "UV1", "UV2", "UV3", "UV4", "Материал", "Переключение", "Импульс"];
const PANELS: [&str; 4] = ["Брови", "Глаза", "Губы", "Другое"];

fn titles(list: &[&'static str]) -> Vec<String> {
    list.iter().map(|title| crate::i18n::tr(title).to_owned()).collect()
}

/// Строка состава морфа.
fn offset_text(p: &Pmx, offsets: &MorphOffsets, n: usize) -> String {
    match offsets {
        MorphOffsets::Group(v) | MorphOffsets::Flip(v) => {
            // Морфа с таким номером нет — строка пустая.
            let Some(m) = item(&p.morphs, v[n].morph) else { return String::new() };
            format!("{n} : {} | {} | {} [ {} ]", v[n].morph, morph_sign(m), m.name, number(v[n].ratio))
        }
        MorphOffsets::Vertex(v) => {
            let [x, y, z] = v[n].offset.map(number);
            format!("{n} : {} ({x}, {y}, {z})", v[n].vertex)
        }
        MorphOffsets::Bone(v) => format!("{n} : {} | {}", v[n].bone, item(&p.bones, v[n].bone).map_or("", |b| b.name.as_str())),
        MorphOffsets::Uv { offsets: v, channel } => {
            let count = if *channel == 0 { 2 } else { 4 };
            let values: Vec<String> = v[n].offset[..count].iter().map(|v| number(*v)).collect();
            format!("{n} : {} ({})", v[n].vertex, values.join(", "))
        }
        MorphOffsets::Material(v) => {
            let sign = if v[n].op == pmx::MaterialOp::Add { t!("Добав") } else { t!("Квад") };
            let name = if v[n].material == -1 { t!("#Все") } else { item(&p.materials, v[n].material).map_or("", |m| m.name.as_str()) };
            format!("{n} : {} | [{sign}] {name}", v[n].material)
        }
        MorphOffsets::Impulse(v) => {
            let name = item(&p.rigid_bodies, v[n].rigid_body).map_or("", |b| b.name.as_str());
            format!("{n} : {} | {}{name}", v[n].rigid_body, if v[n].local { "[L] " } else { "" })
        }
    }
}

/// Оставить в морфе строки `order` в этом порядке.
fn keep_rows(offsets: &mut MorphOffsets, order: &[usize]) {
    fn sorted<T: Clone>(rows: &mut Vec<T>, order: &[usize]) {
        *rows = order.iter().map(|n| rows[*n].clone()).collect();
    }
    match offsets {
        MorphOffsets::Group(v) | MorphOffsets::Flip(v) => sorted(v, order),
        MorphOffsets::Vertex(v) => sorted(v, order),
        MorphOffsets::Bone(v) => sorted(v, order),
        MorphOffsets::Uv { offsets: v, .. } => sorted(v, order),
        MorphOffsets::Material(v) => sorted(v, order),
        MorphOffsets::Impulse(v) => sorted(v, order),
    }
}

/// Одна строка состава морфа.
fn line_of(offsets: &MorphOffsets, n: usize) -> MorphOffsets {
    match offsets {
        MorphOffsets::Group(v) => MorphOffsets::Group(vec![v[n]]),
        MorphOffsets::Flip(v) => MorphOffsets::Flip(vec![v[n]]),
        MorphOffsets::Vertex(v) => MorphOffsets::Vertex(vec![v[n]]),
        MorphOffsets::Bone(v) => MorphOffsets::Bone(vec![v[n]]),
        MorphOffsets::Uv { channel, offsets: v } => MorphOffsets::Uv { channel: *channel, offsets: vec![v[n]] },
        MorphOffsets::Material(v) => MorphOffsets::Material(vec![v[n]]),
        MorphOffsets::Impulse(v) => MorphOffsets::Impulse(vec![v[n]]),
    }
}

pub(super) fn morph(form: &mut Form<'_>, model: &mut OpenModel, state: &mut FormState, index: Option<usize>, wishes: &mut Vec<Wish>) {
    let s = Sections::MORPHS;
    let single = model.selection.morph.len() == 1;
    let blank = Morph { name: String::new(), name_en: String::new(), panel: MorphPanel::Other, offsets: MorphOffsets::Vertex(Vec::new()) };
    let doc = &mut model.doc;
    let m = index.and_then(|i| doc.pmx().morphs.get(i)).cloned().unwrap_or(blank);
    let i = index.unwrap_or(0);
    let on = form.on;
    form.label(183.0, 17.0, 50.0, t!("Имя:"));
    let english = state.english;
    if let Some(v) = form.title(237.0, 14.0, 146.0, &m.name, &m.name_en, english) {
        let each = state.chosen.clone();
        form.shared = true;
        doc.edit("Имя морфа", s, |p| {
            for i in each {
                let morph = &mut p.morphs[i];
                rename(&mut morph.name, &mut morph.name_en, english, &v);
            }
        });
    }
    form.language(389.0, 13.0, &mut state.english);
    form.label(452.0, 17.0, 48.0, t!("Группа:"));
    let panel = usize::from(m.panel.to_byte()).checked_sub(1).filter(|p| on && *p < 4);
    form.c.tints = super::kinds::panels();
    if let Some(v) = form.combo(t!("Панель"), 502.0, 14.0, 120.0, &titles(&PANELS), panel) {
        form.shared = true;
        doc.edit("Панель морфа", s, |p| p.morphs[i].panel = MorphPanel::from_byte(v as u8 + 1));
    }
    form.label(183.0, 48.0, 44.0, t!("Тип:"));
    let kind = usize::from(m.offsets.kind_byte());
    let caption = if on { t!("{} Морф", crate::i18n::tr(KINDS[kind])) } else { "-".to_owned() };
    form.name(230.0, 48.0, 150.0, &caption);
    // Превращаются друг в друга только морфы вершин и UV.
    let others: Vec<(u8, &str)> = [(1, "V:Вершина"), (3, "UV:UV"), (4, "U1:UV1"), (5, "U2:UV2"), (6, "U3:UV3"), (7, "U4:UV4")]
        .into_iter()
        .filter(|(k, _)| usize::from(*k) != kind)
        .collect();
    let names: Vec<String> = others.iter().map(|(_, title)| crate::i18n::tr(title).to_owned()).collect();
    // Пока вид не выбран, кнопка ничего не делает. Из нескольких выбранных меняется только первый.
    let now = others.iter().position(|(k, _)| Some(*k) == state.kind);
    form.part(!on || matches!(kind, 1 | 3..=7), |form| {
        if let Some(v) = form.combo(t!("Новый вид морфа"), 457.0, 47.0, 123.0, &names, now) {
            state.kind = Some(others[v].0);
        }
        if let (true, Some(now)) = (form.press(389.0, 45.0, 63.0, 23.0, t!("<< Изм.")), now) {
            doc.edit("Вид морфа", s, |p| offsets::convert_kind(p, i, others[now].0));
            state.kind = None;
            state.offsets_seen = false;
        }
    });

    let count = m.offsets.len();
    state.row.truncate(count);
    if !std::mem::replace(&mut state.offsets_seen, true) && state.row.primary().is_none() {
        state.offset = None;
        state.row.set((count > 0).then_some(0));
    }
    let main = state.row.primary();
    if let Some(n) = main {
        state.offset = Some(line_of(&m.offsets, n));
    }
    form.part(!on || single, |form| {
        form.several(state.row.len() > 1, |form| offset_fields(form, doc, state, i, &m.offsets, wishes));
    });
    form.label(180.0, 80.0, 60.0, t!("Номер:"));
    let text = |n: usize| offset_text(doc.pmx(), &m.offsets, n);
    let rows = Rows {
        count,
        text: &text,
        chosen: &|n| state.row.contains(n),
        main,
        reveal: false,
        marked: None,
        checks: None,
        colors: None,
        many: state.row.len() > 1,
    };
    let places = (form.at(182.0, 95.0, 54.0, 20.0), form.at(274.0, 102.0, 100.0, 12.0), form.at(182.0, 118.0, 192.0, 170.0 + form.low));
    let mut asked = state.asked.take();
    let list = list_of(&m.offsets);
    let mut copied = copied(state, &[list]);
    if list.is_none() {
        // Строка с вершиной, которой в модели нет, испортила бы файл.
        let count = doc.pmx().vertices.len();
        copied.iter_mut().for_each(|(_, all)| all.retain(|v| *v < count));
        copied = copied.filter(|(_, all)| !all.is_empty());
    }
    let can = able(&[ListAction::Add, ListAction::Duplicate], copied.is_some(), state.row.len() > 0);
    let mut menu = |ui: &mut Ui| super::super::menus::of_rows(ui, super::super::menus::OFFSET_MENU, &can, &mut asked);
    (form.c.right, form.c.drag) = (Right::Alone, Drag::Line);
    let (picked, mut action) = form.list(t!("Смещения"), places, &rows, (on, on), Some(&mut menu));
    if let Some(n) = form.c.doubled.take() {
        let target = targets(&m.offsets)[n];
        if matches!(m.offsets, MorphOffsets::Material(_)) {
            wishes.push(Wish::EditMorph);
        } else {
            let tab = list.map_or(Tab::Vertices, tab_of);
            form.jump = usize::try_from(target).ok().map(|t| (tab, t));
        }
    }
    if let Some((n, modifiers)) = picked {
        pick_from(&mut state.row, form.c.dragged.take(), n, count, modifiers);
    }
    if picked.is_some() || form.c.taken {
        state.focus = Focus::Rows;
    }
    match asked.filter(|a| on && can.contains(a)) {
        // Копировать нечего.
        Some(RowAct::Do(ListAction::Duplicate) | RowAct::Numbers) if state.row.len() == 0 => {}
        Some(RowAct::Do(what)) => action = Some(what),
        Some(RowAct::All) => state.row.set_many(0..count, main),
        Some(RowAct::Numbers) => {
            let all = targets(&m.offsets);
            let chosen = state.row.all().into_iter().map(|n| all[n]).collect();
            copy_numbers(form, state, list, chosen);
        }
        Some(RowAct::Paste) => {
            let all = copied.map(|(_, all)| all).unwrap_or_default();
            doc.edit("Добавить строку морфа", s, |p| super::super::classic::add_targets(p, i, &all));
            // Список заполнен заново, и в нём ничего не выбрано.
            state.row.set(None);
        }
        None => {}
    }
    match action {
        Some(ListAction::Add) => {
            let row = doc.edit("Добавить строку морфа", s, |p| pmx_doc::ops::classic::add_offset(p, i));
            state.row.set(row);
        }
        Some(action) => {
            let order = reorder(count, &state.row.all(), action);
            doc.edit("Строки морфа", s, |p| keep_rows(&mut p.morphs[i].offsets, &order));
            match action {
                // После копирования выбрана только первая строка.
                ListAction::Duplicate => state.row.set(state.row.first()),
                _ => follow(&mut state.row, &order),
            }
        }
        None => {}
    }
}

/// Поля выбранной строки морфа. Введённое получают все выбранные строки.
fn offset_fields(form: &mut Form<'_>, doc: &mut Document, state: &FormState, i: usize, rows: &MorphOffsets, wishes: &mut Vec<Wish>) {
    let s = Sections::MORPHS;
    let (chosen, main) = (state.row.all(), state.row.primary().filter(|n| *n < rows.len()));
    let on = form.on && main.is_some();
    // Без морфа открыто всё, а у морфа без строк — то, что подходит его виду. Введённое пропадает и там, и там.
    let (none, idle) = (form.idle, form.idle || form.on && main.is_none());
    let (mut target, mut name) = (if none { 0 } else { -1 }, String::from("-"));
    // Первый и второй ряд чисел и сколько в них чисел.
    let (mut first, mut second) = ([0.0; 4], [0.0; 3]);
    let counts = match rows {
        MorphOffsets::Vertex(_) => [3, 0],
        MorphOffsets::Bone(_) | MorphOffsets::Impulse(_) => [3, 3],
        MorphOffsets::Uv { channel, .. } => [if *channel == 0 { 2 } else { 4 }, 0],
        MorphOffsets::Group(_) | MorphOffsets::Flip(_) | MorphOffsets::Material(_) => [0, 0],
    };
    let (mut ratio, mut local) = (0.0, false);
    let named = |name: Option<&str>| or_dash(name).to_owned();
    let p = doc.pmx();
    // Выбор со строки сняли: в полях остаются её числа, но правка уже никуда не пишется.
    let (shown, line) = match (main, &state.offset) {
        (None, Some(last)) if !none => (last, Some(0)),
        _ => (rows, main),
    };
    if let Some(n) = line {
        match shown {
            MorphOffsets::Group(v) | MorphOffsets::Flip(v) => {
                target = v[n].morph;
                name = named(item(&p.morphs, target).map(|m| m.name.as_str()));
                ratio = v[n].ratio;
            }
            MorphOffsets::Vertex(v) => {
                target = v[n].vertex as i32;
                first[..3].copy_from_slice(&v[n].offset);
            }
            MorphOffsets::Bone(v) => {
                target = v[n].bone;
                name = named(item(&p.bones, target).map(|b| b.name.as_str()));
                first[..3].copy_from_slice(&v[n].translation);
                // В файле поворот хранится кватернионом, показывается углами.
                let turn = Quat::from_array(v[n].rotation);
                let turn = if turn.is_finite() && turn.length_squared() > 1e-12 { turn.normalize() } else { Quat::IDENTITY };
                second = matrix_euler(pmx_render::glam::Mat3::from_quat(turn)).map(|a| a * DEGREES);
            }
            MorphOffsets::Uv { offsets: v, .. } => {
                target = v[n].vertex as i32;
                first = v[n].offset;
            }
            MorphOffsets::Material(v) => {
                target = v[n].material;
                name = if target == -1 {
                    t!("Все материалы").to_owned()
                } else {
                    named(item(&p.materials, target).map(|m| m.name.as_str()))
                };
            }
            MorphOffsets::Impulse(v) => {
                target = v[n].rigid_body;
                name = named(item(&p.rigid_bodies, target).map(|b| b.name.as_str()));
                first[..3].copy_from_slice(&v[n].velocity);
                second = v[n].torque;
                local = v[n].local;
            }
        }
    }
    (form.on, form.idle) = (on, idle);
    form.label(404.0, 98.0, 48.0, t!("Цель:"));
    if let Some(v) = form.int(t!("Цель смещения"), 455.0, 95.0, 64.0, target) {
        let vertex = u32::try_from(v).ok().filter(|v| (*v as usize) < doc.pmx().vertices.len());
        doc.edit("Строки морфа", s, |p| {
            for &n in &chosen {
                match (&mut p.morphs[i].offsets, vertex) {
                    (MorphOffsets::Group(rows) | MorphOffsets::Flip(rows), _) => rows[n].morph = v,
                    (MorphOffsets::Bone(rows), _) => rows[n].bone = v,
                    (MorphOffsets::Material(rows), _) => rows[n].material = v,
                    (MorphOffsets::Impulse(rows), _) => rows[n].rigid_body = v,
                    (MorphOffsets::Vertex(rows), Some(vertex)) => rows[n].vertex = vertex,
                    (MorphOffsets::Uv { offsets: rows, .. }, Some(vertex)) => rows[n].vertex = vertex,
                    _ => {}
                }
            }
        });
    }
    match list_of(rows) {
        Some(list) => form.link((524.0, 98.0, 104.0), &name, tab_of(list), target),
        None => form.name(524.0, 98.0, 104.0, &name),
    }

    form.group(389.0, 133.0, 238.0, 165.0, t!("Смещение"));
    let xs = [404.0, 456.0, 508.0, 560.0];
    for (row, y) in [(0, 171.0), (1, 213.0)] {
        form.part(none || counts[row] > 0, |f| f.vector(402.0, y - 15.0, 60.0, "X Y Z:"));
        let old: Vec<f32> = if row == 0 { first.to_vec() } else { second.to_vec() };
        let title = if row == 0 { t!("Смещение") } else { t!("Поворот") };
        let cell = |axis: usize| Cell {
            name: format!("{title} {}", ["X", "Y", "Z", "W"][axis]),
            at: (xs[axis], y, 49.0),
            value: old[axis],
            on: none || axis < counts[row],
        };
        let cells: Vec<Cell> = (0..old.len()).map(cell).collect();
        let Some(typed) = form.cells(&cells, 1.0, &number) else { continue };
        doc.edit("Смещение в морфе", s, |p| {
            for n in &chosen {
                match &mut p.morphs[i].offsets {
                    MorphOffsets::Vertex(rows) => typed.put(&mut rows[*n].offset),
                    MorphOffsets::Uv { offsets: rows, .. } => typed.put(&mut rows[*n].offset),
                    MorphOffsets::Bone(rows) if row == 0 => typed.put(&mut rows[*n].translation),
                    MorphOffsets::Bone(rows) => {
                        let mut turn = second;
                        typed.put(&mut turn);
                        rows[*n].rotation = Quat::from_mat3(&euler_matrix(turn.map(|a| a / DEGREES))).to_array();
                    }
                    MorphOffsets::Impulse(rows) if row == 0 => typed.put(&mut rows[*n].velocity),
                    MorphOffsets::Impulse(rows) => typed.put(&mut rows[*n].torque),
                    _ => {}
                }
            }
        });
    }
    let fits = |form: &mut Form<'_>, kind: bool| (form.on, form.idle) = (on && kind, none || idle && kind);
    fits(form, matches!(rows, MorphOffsets::Impulse(_)));
    if form.check(563.0, 215.0, 61.0, t!("Локал."), local) {
        doc.edit("Строки морфа", s, |p| {
            if let MorphOffsets::Impulse(rows) = &mut p.morphs[i].offsets {
                chosen.iter().for_each(|n| rows[*n].local = !local);
            }
        });
    }
    fits(form, matches!(rows, MorphOffsets::Group(_) | MorphOffsets::Flip(_)));
    form.label(464.0, 244.0, 76.0, t!("Воздействие:"));
    if let Some(v) = form.num(t!("Воздействие"), 544.0, 241.0, 49.0, ratio) {
        doc.edit("Доля морфа в группе", s, |p| {
            if let MorphOffsets::Group(rows) | MorphOffsets::Flip(rows) = &mut p.morphs[i].offsets {
                chosen.iter().for_each(|n| rows[*n].ratio = v);
            }
        });
    }
    fits(form, matches!(rows, MorphOffsets::Material(_)));
    form.label(402.0, 274.0, 66.0, t!("Материал:"));
    if form.press(470.0, 269.0, 49.0, 23.0, t!("Изм.")) {
        wishes.push(Wish::EditMorph);
    }
    form.idle = none;
}

/// Граница двух списков рамок. Пока её ведут, видно, куда она встанет, а списки меняются, когда мышь отпустят.
/// Возвращает ширину левой половины.
fn divider(form: &mut Form<'_>, state: &mut FormState) -> f32 {
    let (left, whole) = (form.left_half(state.split), HALVES + form.dx);
    let place = |form: &Form<'_>, x: f32| form.c.at(x, 0.0, DIVIDER, PAGE.y - 3.0 + form.dy);
    let (rect, id) = (place(form, left), form.c.ui.scope_id().with("граница списков"));
    let response = form.c.ui.interact(rect, id, egui::Sense::drag());
    let response = response.on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal);
    let from = response.ctx.input(|i| i.pointer.press_origin());
    if let (true, Some(from), Some(at)) = (response.dragged(), from, response.interact_pointer_pos()) {
        let to = form.left_half(Some((left + at.x - from.x) / whole));
        let ghost = response.ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, id));
        ghost.rect_filled(place(form, to), 0.0, Color32::from_black_alpha(110));
        state.split_to = Some(to);
    } else if let Some(to) = state.split_to.take().filter(|to| *to != left) {
        state.split = Some(to / whole);
    }
    form.left_half(state.split)
}

pub(super) fn frame(form: &mut Form<'_>, model: &mut OpenModel, state: &mut FormState, index: Option<usize>, wishes: &mut Vec<Wish>) {
    let s = Sections::FRAMES;
    let doc = &mut model.doc;
    let f = index.and_then(|i| doc.pmx().display_frames.get(i)).cloned().unwrap_or(DisplayFrame::default());
    let i = index.unwrap_or(0);
    // Лишняя ширина делится между двумя списками: их половины держат свою долю, а границу двигают мышью.
    let dx = form.dx;
    let left = divider(form, state);
    let shift = left - LEFT_HALF;
    let half = dx - shift;
    form.dx = shift;
    let clip = form.clip_to(0.0, left);
    // Над обоими списками свои подписи; у второго от неё осталось одно двоеточие.
    form.write(form.c.at(10.0, 15.0, 65.0, 12.0), t!("Всего:"), Align2::LEFT_CENTER, 11.5);
    form.c.ui.set_clip_rect(clip);
    form.clip_to(left + DIVIDER, HALVES + dx - left - DIVIDER);
    form.label(204.0, 15.0, 53.0, " :");
    form.label(210.0, 43.0, 38.0, t!("Имя:"));
    let english = state.english;
    if let Some(v) = form.part(!f.special, |form| form.title(251.0, 40.0, (118.0 + half).max(1.0), &f.name, &f.name_en, english)) {
        let each = state.chosen.clone();
        form.shared = true;
        doc.edit("Имя рамки", s, |p| {
            for i in each {
                let frame = &mut p.display_frames[i];
                // Имена системных рамок особые: их не трогают.
                if !frame.special {
                    rename(&mut frame.name, &mut frame.name_en, english, &v);
                }
            }
        });
    }
    form.language(319.0 + half, 17.0, &mut state.english);
    // В рамке «表情» только морфы.
    let faces_only = f.special && f.name == "表情";
    let count = f.items.len();
    state.row.truncate(count);
    let text = |n: usize| {
        let p = doc.pmx();
        let (sign, index, name) = match f.items[n] {
            FrameItem::Bone(b) => ("B", b, item(&p.bones, b).map(|b| b.name.as_str())),
            FrameItem::Morph(m) => ("M", m, item(&p.morphs, m).map(|m| m.name.as_str())),
        };
        format!("{n} : {sign}{index} | {}", name.unwrap_or(""))
    };
    let kinds = pmx_doc::ops::bone_kind::kinds(doc.pmx());
    let rows = Rows {
        count,
        text: &text,
        chosen: &|n| state.row.contains(n),
        main: state.row.primary(),
        reveal: false,
        marked: None,
        checks: None,
        colors: Some(&|n| super::kinds::of_item(doc.pmx(), &kinds, f.items[n])),
        many: state.row.len() > 1,
    };
    let places = (
        form.at(206.0, 68.0, 54.0, 20.0),
        form.at(269.0 + half, 75.0, 100.0, 12.0),
        form.at(206.0, 90.0, (163.0 + half).max(1.0), 198.0 + form.dy),
    );
    let on = form.on;
    let mut asked = state.asked.take();
    let copied = copied(state, &[Some(List::Bones), Some(List::Morphs)]);
    let copied = copied.filter(|(list, _)| *list == Some(List::Morphs) || !faces_only);
    let can = able(&[], copied.is_some(), state.row.len() > 0);
    let mut menu = |ui: &mut Ui| super::super::menus::of_rows(ui, super::super::menus::FRAME_MENU, &can, &mut asked);
    form.c.drag = Drag::Range(state.row.anchor());
    let (picked, mut action) = form.list(t!("Состав рамки"), places, &rows, (on, false), Some(&mut menu));
    if let Some(n) = form.c.doubled.take() {
        let (tab, target) = match f.items[n] {
            FrameItem::Bone(b) => (Tab::Bones, b),
            FrameItem::Morph(m) => (Tab::Morphs, m),
        };
        form.jump = usize::try_from(target).ok().map(|t| (tab, t));
    }
    if let Some((n, modifiers)) = picked {
        pick_from(&mut state.row, form.c.dragged.take(), n, count, modifiers);
    }
    if picked.is_some() || form.c.taken {
        state.focus = Focus::Rows;
    }
    let mut pasted = None;
    match asked.filter(|a| on && can.contains(a)) {
        Some(RowAct::Do(what)) => action = Some(what),
        Some(RowAct::All) => state.row.set_many(0..count, state.row.primary()),
        Some(RowAct::Numbers) if state.row.len() == 0 => {}
        Some(RowAct::Numbers) => {
            // Кости и морфы — разные списки: копируются номера тех, кого выбрано больше, а поровну — костей.
            let chosen: Vec<FrameItem> = state.row.all().into_iter().map(|n| f.items[n]).collect();
            let of_morphs = chosen.iter().filter(|i| matches!(i, FrameItem::Morph(_))).count() * 2 > chosen.len();
            let number = |item: &FrameItem| match *item {
                FrameItem::Morph(m) if of_morphs => Some(m),
                FrameItem::Bone(b) if !of_morphs => Some(b),
                _ => None,
            };
            let numbers = chosen.iter().filter_map(number).collect();
            copy_numbers(form, state, Some(if of_morphs { List::Morphs } else { List::Bones }), numbers);
        }
        Some(RowAct::Paste) => pasted = copied,
        None => {}
    }
    form.dx = dx;
    form.c.ui.set_clip_rect(clip);

    // В списках только то, чего ещё нет ни в одной рамке.
    let p = doc.pmx();
    let (mut bones, mut morphs) = (vec![false; p.bones.len()], vec![false; p.morphs.len()]);
    for item in p.display_frames.iter().flat_map(|f| &f.items) {
        let (list, index) = match *item {
            FrameItem::Bone(b) => (&mut bones, b),
            FrameItem::Morph(m) => (&mut morphs, m),
        };
        if let Some(used) = usize::try_from(index).ok().and_then(|i| list.get_mut(i)) {
            *used = true;
        }
    }
    // Отбирает только отмеченная маска, в которой уже что-то выбрано.
    let ([kind_on, panel_on], [kind, panel]) = (state.masks, state.masked);
    let kind_fits = |m: &Morph| !kind_on || kind.is_none_or(|k| usize::from(m.offsets.kind_byte()) == k);
    let panel_fits = |m: &Morph| !panel_on || panel.is_none_or(|k| usize::from(m.panel.to_byte()) == k + 1);
    let free_morphs: Vec<usize> =
        (0..morphs.len()).filter(|i| !morphs[*i] && kind_fits(&p.morphs[*i]) && panel_fits(&p.morphs[*i])).collect();
    let shows = |b: &Bone| {
        (state.with_hidden || b.flags.contains(BoneFlags::VISIBLE)) && (state.with_disabled || b.flags.contains(BoneFlags::ENABLED))
    };
    let free_bones: Vec<usize> = (0..bones.len()).filter(|i| !bones[*i] && shows(&p.bones[*i])).collect();
    let morph_names: Vec<String> = free_morphs.iter().map(|i| format!("{i} : {}", p.morphs[*i].name)).collect();
    let bone_names: Vec<String> = free_bones.iter().map(|i| format!("{i} : {}", p.bones[*i].name)).collect();

    // И скопированное вставляется так же: то, что уже стоит в какой-нибудь рамке, пропускается.
    let mut add: Vec<FrameItem> = match pasted {
        Some((Some(List::Morphs), all)) => {
            all.iter().filter(|n| morphs.get(**n) == Some(&false)).map(|n| FrameItem::Morph(*n as i32)).collect()
        }
        Some((_, all)) => all.iter().filter(|n| bones.get(**n) == Some(&false)).map(|n| FrameItem::Bone(*n as i32)).collect(),
        None => Vec::new(),
    };
    let all = form.c.ui.input(|i| i.modifiers.command);
    form.label(393.0, 41.0, 46.0, t!("Морф:"));
    // Сначала ничего не выбрано, а после добавления в списке стоит следующий.
    let mut push = |hit: bool, free: &[FrameItem], now: Option<usize>| match (hit, now) {
        (true, Some(_)) if all => wishes.push(Wish::FillFrame(free.to_vec())),
        (true, Some(n)) => add = vec![free[n]],
        _ => {}
    };
    let free: Vec<FrameItem> = free_morphs.iter().map(|m| FrameItem::Morph(*m as i32)).collect();
    state.add_morph = state.add_morph.filter(|n| *n < free.len());
    if let Some(v) = form.combo(t!("Морф в рамку"), 441.0, 38.0, 127.0, &morph_names, state.add_morph) {
        state.add_morph = Some(v);
    }
    let hit = form.press(577.0, 38.0, 55.0, 23.0, t!("Добав."));
    push(hit, &free, state.add_morph);
    form.on = on;
    form.group(393.0, 67.0, 240.0, 82.0, t!("Морф - выбор по маске"));
    // Списки открыты и без галочки, а выбранное в них помнится. Видов после UV4 в этой маске не было.
    for (n, (y, title, list)) in [(88.0, t!("Тип:"), titles(&KINDS[..8])), (117.0, t!("Группа:"), titles(&PANELS))].into_iter().enumerate()
    {
        if form.check(409.0, y + 2.0, 76.0, title, state.masks[n]) {
            state.masks[n] ^= true;
        }
        if let Some(v) = form.combo(&t!("Маска: {}", title), 490.0, y, 137.0, &list, state.masked[n]) {
            state.masked[n] = Some(v);
        }
    }
    // У системной рамки с морфами костей не бывает.
    form.on = on && !faces_only;
    form.label(395.0, 173.0, 44.0, t!("Кость:"));
    let free: Vec<FrameItem> = free_bones.iter().map(|b| FrameItem::Bone(*b as i32)).collect();
    state.add_bone = state.add_bone.filter(|n| *n < free.len());
    if let Some(v) = form.combo(t!("Кость в рамку"), 441.0, 170.0, 127.0, &bone_names, state.add_bone) {
        state.add_bone = Some(v);
    }
    let hit = form.press(577.0, 170.0, 55.0, 23.0, t!("Добав."));
    push(hit, &free, state.add_bone);
    form.group(397.0, 196.0, 177.0, 50.0, t!("Кости - выбор по маске"));
    if form.check(414.0, 218.0, 70.0, t!("Скрытая"), state.with_hidden) {
        state.with_hidden ^= true;
    }
    if form.check(480.0, 218.0, 82.0, t!("Отключена"), state.with_disabled) {
        state.with_disabled ^= true;
    }
    form.on = on;
    if let Some(action) = action {
        let order = reorder(count, &state.row.all(), action);
        doc.edit("Состав рамки", s, |p| p.display_frames[i].items = order.iter().map(|n| f.items[*n]).collect());
        follow(&mut state.row, &order);
    }
    if !add.is_empty() {
        doc.edit("Добавить в рамку", s, |p| p.display_frames[i].items.extend(add));
        state.row.set(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_order_mark_looks_at_physics_then_at_the_layer_then_at_the_place() {
        let bone = |layer, late| {
            let mut bone = Bone { layer, ..Bone::default() };
            bone.flags.set(BoneFlags::AFTER_PHYSICS, late);
            bone
        };
        let p = Pmx { bones: vec![bone(5, false), bone(0, true), bone(0, false)], ..Pmx::default() };
        assert!(!wrong(&p, 0, 1) && wrong(&p, 1, 0), "после физики — позже любого уровня");
        assert!(wrong(&p, 0, 2) && !wrong(&p, 2, 0));
        assert!(wrong(&p, 2, 2), "сама себе родитель");
        assert!(!wrong(&p, -1, 0) && !wrong(&p, 0, 9), "сравнивать не с чем");
    }
}
