//! Шкала кадров: строки каналов, ключи, выбор мышью. Рисуется в обоих видах окна.

use std::collections::HashMap;

use eframe::egui::{self, Align2, Color32, FontId, Id, Pos2, Rect, Role, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use mmd_format::pmx::FrameItem;
use mmd_scene::{Channel, RangeKind, Studio, Target};

use crate::app::App;
use crate::i18n::{own, shown};

pub struct Timeline {
    /// Ширина кадра в новом виде.
    pub zoom: f32,
    /// Первая видимая строка и первый видимый кадр.
    pub row: f32,
    pub first: f32,
    /// Поставить этот кадр посередине.
    centre: Option<f32>,
    /// Ширина шкалы прежнего вида в точках, пока картинка стоит рядом с ней.
    pub wide: i32,
    /// Начало рамки: строка и кадр.
    from: Option<(usize, u32)>,
    /// Сдвиг выбранных ключей мышью: с какого кадра взяли и на сколько уже сдвинули.
    moving: Option<(u32, i64)>,
    /// Последняя строка под щелчком: от неё тянется выбор с Shift.
    last: Option<(usize, u32)>,
    /// Рамка прежнего вида: точка, где нажали.
    corner: Option<Pos2>,
    /// Взятые мышью ключи прежнего вида: где нажали и на сколько кадров уже сдвинули.
    grip: Option<(f32, i64)>,
    /// Последнее нажатие мыши: когда и где.
    press: Option<(f64, Pos2)>,
    /// Держат второе нажатие двойного щелчка.
    pub twice: bool,
    /// Сколько строк прокручивается: первые в прежнем виде стоят на месте.
    pub movable: usize,
    /// Поля «от» и «до».
    pub range: (Option<u32>, Option<u32>),
    /// Строка списка рядом с ними: у каждой модели своя.
    pub(crate) kinds: HashMap<Target, usize>,
    pub rows_shown: usize,
}

/// Строка шкалы.
pub struct Row {
    pub label: String,
    /// Группа: номер и раскрыта ли она.
    pub group: Option<(usize, bool)>,
    pub inside: bool,
    pub channels: Vec<Channel>,
    pub chosen: bool,
}

/// Цвета и размеры шкалы.
#[derive(Clone)]
pub struct Look {
    pub cells: [Color32; 2],
    pub cell_line: Color32,
    pub names: [Color32; 2],
    pub name_line: Color32,
    pub chosen: [Color32; 2],
    pub every: Color32,
    pub fifth: Color32,
    pub current: Color32,
    pub name: Color32,
    pub chosen_name: Color32,
    pub header: Color32,
    pub number: Color32,
    /// Выбранный ключ, обычный, свёрнутая группа, их кромка.
    pub keys: [Color32; 4],
    /// Ширина кадра и высота строки.
    pub cell: egui::Vec2,
    pub font: FontId,
    pub gothic: bool,
    /// Ключи можно таскать мышью, а у щелчка правой кнопкой есть меню.
    pub modern: bool,
}

impl Look {
    /// Где черта первого видимого кадра: в новом виде посередине клетки, в MMD — в девяти точках от края.
    fn line(&self, cells: Rect) -> f32 {
        cells.left() + if self.modern { self.cell.x * 0.5 } else { CLASSIC_LINE }
    }
}

/// Черта первого видимого кадра прежнего вида от левого края клеток.
pub const CLASSIC_LINE: f32 = 9.0;

/// Двойной щелчок Windows: не дольше стольких секунд и не дальше стольких точек.
const DOUBLE_TIME: f64 = 0.5;
const DOUBLE_DISTANCE: f32 = 2.0;

impl Default for Timeline {
    fn default() -> Self {
        Self {
            zoom: 12.0,
            row: 0.0,
            first: 0.0,
            centre: None,
            wide: 250,
            from: None,
            moving: None,
            last: None,
            corner: None,
            grip: None,
            press: None,
            twice: false,
            movable: 0,
            range: (None, None),
            kinds: HashMap::new(),
            rows_shown: 0,
        }
    }
}

impl Timeline {
    pub fn home(&mut self) {
        (self.row, self.from, self.moving, self.last) = (0.0, None, None, None);
        (self.corner, self.grip) = (None, None);
        self.kinds.remove(&Target::Stage);
    }

    /// Прокрутить так, чтобы строку было видно; первые `fixed` строк стоят на месте.
    pub fn show(&mut self, row: usize, fixed: usize) {
        let Some(row) = row.checked_sub(fixed) else { return };
        let fits = self.rows_shown.saturating_sub(fixed + 1).max(1);
        self.row = self.row.min(row as f32).max((row + 1).saturating_sub(fits) as f32);
    }

    /// Колесо в прежнем виде: каждый щелчок листает на три строки.
    pub fn wheel(&mut self, ui: &Ui) {
        let steps: f32 = ui.input(|i| {
            let step = |e: &egui::Event| if let egui::Event::MouseWheel { delta, .. } = e { delta.y } else { 0.0 };
            i.events.iter().map(step).filter(|s| *s != 0.0).map(f32::signum).sum()
        });
        if steps != 0.0 {
            self.row = (self.row - steps * 3.0).clamp(0.0, self.movable.saturating_sub(1) as f32);
            ui.ctx().request_repaint();
        }
    }

    /// Второе нажатие двойного щелчка Windows шлёт отдельно, и в MMD его понимает только полоса с номерами кадров.
    pub fn count_presses(&mut self, ui: &Ui) {
        let (pressed, now, at) = ui.input(|i| (i.pointer.primary_pressed(), i.time, i.pointer.latest_pos()));
        let Some(at) = at.filter(|_| pressed) else { return };
        let close = |was: Pos2| (at - was).abs().max_elem() <= DOUBLE_DISTANCE;
        self.twice = self.press.is_some_and(|(then, was)| now - then <= DOUBLE_TIME && close(was));
        self.press = (!self.twice).then_some((now, at));
    }

    /// Какая строка списка «range-sel» выбрана: у моделей MMD сначала «выбранные кости», у сцены — камера.
    pub fn kind(&self, target: Target) -> usize {
        self.kinds.get(&target).copied().unwrap_or(if target == Target::Stage { 0 } else { 3 })
    }

    pub fn set_kind(&mut self, target: Target, kind: usize) {
        self.kinds.insert(target, kind);
    }

    pub fn follow(&mut self, frame: f32) {
        self.centre = Some(frame);
    }

    /// Поставить первый показанный кадр, никуда больше шкалу не ведя.
    pub fn start_at(&mut self, first: f32) {
        (self.centre, self.first) = (None, first);
    }
}

/// Строки сцены. В списке рядом с «range-sel» MMD называет некоторые из них чуть иначе, чем на шкале.
fn stage_name(channel: Channel, listed: bool) -> &'static str {
    match (channel, listed) {
        (Channel::Camera, _) => t!("камера"),
        (Channel::Light, true) => t!("свет"),
        (Channel::Light, false) => own!("шкала", "свет"),
        (Channel::Shadow, _) => t!("тени"),
        (_, true) => t!("тяжесть"),
        (_, false) => own!("шкала", "тяжесть"),
    }
}

pub fn rows(studio: &Studio) -> Vec<Row> {
    let on = |c: Channel| studio.stage_rows.contains(&c);
    let plain = |label: String, channels: Vec<Channel>, chosen| Row { label, group: None, inside: false, channels, chosen };
    let Some(m) = studio.model().filter(|_| studio.target != Target::Stage) else {
        let mut rows: Vec<Row> = [Channel::Camera, Channel::Light, Channel::Shadow, Channel::Gravity]
            .map(|channel| plain(stage_name(channel, false).into(), vec![channel], on(channel)))
            .into();
        rows.extend(studio.project.accessories.iter().map(|a| {
            let channel = Channel::Accessory(a.id);
            plain(a.name.clone(), vec![channel], on(channel))
        }));
        return rows;
    };
    let pmx = &m.asset.pmx;
    let bone_name = |b: usize| shown(&pmx.bones[b].name, &pmx.bones[b].name_en).to_owned();
    let root = pmx.display_frames.first().filter(|f| f.special).and_then(|f| {
        f.items
            .iter()
            .find_map(|i| if let FrameItem::Bone(b) = i { usize::try_from(*b).ok().filter(|b| *b < pmx.bones.len()) } else { None })
    });
    let mut rows = Vec::new();
    if let Some(root) = root.or((!pmx.bones.is_empty()).then_some(0)) {
        rows.push(plain(bone_name(root), vec![Channel::Bone(root)], m.selected[root]));
    }
    rows.push(plain(t!("показ, IK, OP").into(), vec![Channel::Show], studio.classic && m.show_row));
    for (index, group) in m.asset.groups.iter().enumerate() {
        let open = m.open.get(index).copied().unwrap_or(false);
        let label = if group.facial { t!("морфы").to_owned() } else { shown(&group.name, &group.name_en).to_owned() };
        let bones = group.bones.iter().map(|b| (Channel::Bone(*b), bone_name(*b), m.selected[*b]));
        let morphs = group.morphs.iter().map(|i| {
            let morph = &pmx.morphs[*i];
            (
                Channel::Morph(*i),
                shown(&morph.name, &morph.name_en).to_owned(),
                if studio.classic { m.morph_rows[*i] } else { m.panel_morphs.contains(&Some(*i)) },
            )
        });
        let children: Vec<_> = bones.chain(morphs).collect();
        rows.push(Row {
            label,
            group: Some((index, open)),
            inside: false,
            channels: children.iter().map(|c| c.0).collect(),
            // В MMD свёрнутая группа подсвечена, если в ней выбрано хоть что-то, а раскрытая — никогда.
            chosen: if studio.classic {
                !open && children.iter().any(|c| c.2)
            } else {
                !group.bones.is_empty() && children.iter().all(|c| c.2)
            },
        });
        if open {
            rows.extend(children.into_iter().map(|(channel, label, chosen)| Row {
                label,
                group: None,
                inside: true,
                channels: vec![channel],
                chosen,
            }));
        }
    }
    rows
}

/// Что стоит в списке рядом с кнопкой «range-sel»: порядок MMD.
pub fn range_kinds(studio: &Studio) -> Vec<(String, RangeKind)> {
    let one = |row: Row| {
        let channel = *row.channels.first()?;
        let own = matches!(channel, Channel::Light | Channel::Gravity).then(|| stage_name(channel, true).to_owned());
        Some((own.unwrap_or(row.label), RangeKind::One(channel)))
    };
    let rows = rows(studio);
    let Some(m) = studio.model().filter(|_| studio.target != Target::Stage) else {
        return rows.into_iter().filter_map(one).collect();
    };
    let pmx = &m.asset.pmx;
    let bone = |b: &usize| (shown(&pmx.bones[*b].name, &pmx.bones[*b].name_en).to_owned(), RangeKind::One(Channel::Bone(*b)));
    let morph = |i: &usize| (shown(&pmx.morphs[*i].name, &pmx.morphs[*i].name_en).to_owned(), RangeKind::One(Channel::Morph(*i)));
    let groups = &m.asset.groups;
    // Сразу после «всех» — главная кость: первая строка шкалы, если кости есть.
    std::iter::once((t!("все ключи").to_owned(), RangeKind::All))
        .chain(rows.into_iter().take(1).filter(|_| !pmx.bones.is_empty()).filter_map(one))
        .chain([
            (t!("показ, IK и OP").to_owned(), RangeKind::Show),
            (t!("выбранные кости").to_owned(), RangeKind::SelectedBones),
            (t!("выбранное лицо").to_owned(), RangeKind::SelectedMorphs),
            (t!("всё лицо").to_owned(), RangeKind::AllMorphs),
        ])
        .chain(groups.iter().flat_map(|g| &g.morphs).map(morph))
        .chain([(t!("все кости").to_owned(), RangeKind::AllBones)])
        .chain(groups.iter().flat_map(|g| &g.bones).map(bone))
        .collect()
}

/// Светлая кромка ключа в прежнем виде.
const YELLOW: Color32 = Color32::from_rgb(255, 255, 0);

fn diamond(centre: Pos2, size: f32, fill: Color32, line: Color32) -> Shape {
    let points = [vec2(0.0, -size), vec2(size, 0.0), vec2(0.0, size), vec2(-size, 0.0)].map(|v| centre + v).to_vec();
    Shape::convex_polygon(points, fill, Stroke::new(1.0, line))
}

/// Нарисовать шкалу. `header` — полоса с номерами кадров, `names` — имена строк, `cells` — клетки.
/// Возвращает, сколько строк всего.
pub fn show(app: &mut App, ui: &mut Ui, header: Rect, names: Rect, cells: Rect, look: &Look) -> usize {
    let rows = rows(&app.studio);
    // Главная кость, а у сцены камера, свет, тени и тяжесть при прокрутке в MMD не уезжают.
    let frozen = match app.studio.target {
        _ if look.modern => 0,
        Target::Stage => 4,
        Target::Model(_) => 1,
    };
    let frozen = rows.len().min(frozen);
    let size = look.cell;
    let columns = cells.width() / size.x;
    let fits = (cells.height() / size.y).floor() as usize;
    let time = &mut app.timeline;
    time.rows_shown = fits;
    if let Some(frame) = time.centre.take() {
        let half = if look.modern { (columns * 0.5).floor() } else { ((cells.width() + 32.0) / 26.0).floor() };
        time.first = (frame - half).max(0.0);
    }
    time.movable = rows.len() - frozen;
    let most = if look.modern { rows.len().saturating_sub(fits) } else { time.movable.saturating_sub(1) } as f32;
    time.row = time.row.round().clamp(0.0, most);

    let all = names.union(cells).union(header);
    let hovered = ui.rect_contains_pointer(all);
    if hovered && look.modern {
        let (wheel, along, zooming) = ui.input(|i| {
            let wheel: egui::Vec2 = i
                .events
                .iter()
                .map(|e| if let egui::Event::MouseWheel { delta, .. } = e { *delta } else { vec2(0.0, 0.0) })
                .fold(vec2(0.0, 0.0), |a, b| a + b);
            (wheel, i.modifiers.shift, i.modifiers.command)
        });
        if zooming {
            // Колесо с Ctrl в новом виде меняет ширину кадра.
        } else if along {
            time.first = (time.first - (wheel.y + wheel.x) * 5.0).max(0.0);
        } else {
            time.row = (time.row - wheel.y * 3.0).clamp(0.0, most);
            time.first = (time.first - wheel.x * 5.0).max(0.0);
        }
    }
    let (first, top) = (time.first.floor(), time.row as usize);
    let now = app.studio.frame();
    let column = |frame: f32| look.line(cells) + (frame - first) * size.x;
    // Какая строка стоит на этом месте шкалы и где стоит эта строка.
    let index_of = |place: usize| if place < frozen { place } else { place + top };
    let line_of = |row: usize| cells.top() + (row as f32 - if row < frozen { 0.0 } else { top as f32 }) * size.y;
    let frame_at = |x: f32| (first + (x - cells.left()) / size.x).floor().max(0.0) as u32;
    let row_at = |y: f32| index_of(((y - cells.top()) / size.y).floor().max(0.0) as usize);

    // ─── фон ───
    let whole = Stroke::NONE;
    let painter = ui.painter_at(all.expand(1.0));
    painter.rect(header, 0.0, look.header, whole, StrokeKind::Inside);
    for i in 0..(cells.height() / size.y).ceil() as usize {
        let (y, row) = (cells.top() + i as f32 * size.y, rows.get(index_of(i)));
        let chosen = row.is_some_and(|r| r.chosen);
        // В новом виде полосы при прокрутке едут вместе со строками, а в MMD стоят на месте.
        let odd = if look.modern { (top + i) % 2 } else { i % 2 };
        let strip = |r: Rect| Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), size.y)).intersect(r);
        painter.rect_filled(strip(cells), 0.0, if chosen { look.chosen[1 - odd] } else { look.cells[1 - odd] });
        painter.rect_filled(strip(names), 0.0, if chosen && look.modern { look.chosen[1 - odd] } else { look.names[1 - odd] });
        painter.hline(names.x_range(), y - 0.5, Stroke::new(1.0, look.name_line));
        painter.hline(cells.x_range(), y - 0.5, Stroke::new(1.0, look.cell_line));
        let Some(row) = row else { continue };
        let color = if row.chosen { look.chosen_name } else { look.name };
        let x = names.left()
            + match (look.modern, row.inside) {
                (true, true) => 24.0,
                (true, false) => 16.0,
                (false, true) => 14.0,
                (false, false) => 11.0,
            };
        if let Some((_, open)) = row.group {
            let (at, sign) = (pos2(names.left(), y + size.y * 0.5), if open { "-" } else { "+" });
            if look.gothic {
                // Знак в MMD чёрный при любых цветах.
                crate::theme::bold(&painter, at, Align2::LEFT_CENTER, sign, look.font.size, Color32::BLACK);
            } else {
                painter.text(at + vec2(1.0, 0.0), Align2::LEFT_CENTER, sign, look.font.clone(), color);
            }
        }
        let clip = painter.with_clip_rect(names.intersect(painter.clip_rect()));
        let at = pos2(x, y + size.y * 0.5);
        if look.gothic {
            crate::theme::bold(&clip, at, Align2::LEFT_CENTER, &row.label, look.font.size, color);
        } else {
            clip.text(at, Align2::LEFT_CENTER, &row.label, look.font.clone(), color);
        }
    }
    let grid = painter.with_clip_rect(cells);
    // Подписи не должны налезать друг на друга, а частые линии — сливаться.
    let steps = [5, 10, 30, 60, 150, 300, 600];
    let step = if look.gothic { 5 } else { steps.into_iter().find(|s| *s as f32 * size.x >= 38.0).unwrap_or(600) };
    let dense = size.x < 6.0;
    for i in 0..=columns.ceil() as u32 {
        let frame = first as u32 + i;
        let x = column(frame as f32).round() + 0.5;
        if x > cells.right() {
            break;
        }
        let fifth = frame.is_multiple_of(step);
        let current = frame == now.floor() as u32;
        if dense && !fifth && !current {
            continue;
        }
        grid.vline(x, cells.y_range(), Stroke::new(1.0, if fifth { look.fifth } else { look.every }));
        if fifth || current {
            // В прежнем виде числа пишутся все подряд, пусть и налезая друг на друга.
            let near = !look.gothic && !current && (frame as f32 - now.floor()).abs() < 24.0 / size.x;
            if !near {
                let color = if current { look.current } else { look.number };
                let at = pos2(x, header.center().y);
                if look.gothic {
                    let at = pos2(x - 3.5, at.y);
                    crate::theme::bold(&painter, at, Align2::LEFT_CENTER, &frame.to_string(), look.font.size, color);
                } else {
                    if current {
                        painter.rect_filled(Rect::from_center_size(at, vec2(30.0, 15.0)), 4.0, look.current);
                    }
                    let color = if current { Color32::WHITE } else { color };
                    painter.text(at, Align2::CENTER_CENTER, frame.to_string(), look.font.clone(), color);
                }
            }
        }
    }
    let x = column(now).round() + 0.5;
    if x >= cells.left() && x <= cells.right() {
        grid.vline(x, cells.y_range(), Stroke::new(1.0, look.current));
    }

    // ─── ключи ───
    let last = first as u32 + columns.ceil() as u32;
    let mut marks = Vec::new();
    for (i, row) in (0..=fits).map(index_of).filter_map(|i| Some((i, rows.get(i)?))) {
        if !look.modern && row.group.is_some_and(|(_, open)| open) {
            continue;
        }
        let mut found: std::collections::BTreeMap<u32, bool> = Default::default();
        for lane in row.channels.iter().filter_map(|c| app.studio.lane(*c)) {
            let mut frame = Some(first as u32).filter(|f| lane.has(*f).is_some()).or_else(|| lane.next(first as u32));
            while let Some(f) = frame.filter(|f| *f <= last) {
                *found.entry(f).or_default() |= lane.has(f).unwrap_or(false);
                frame = lane.next(f);
            }
        }
        let grouped = row.group.is_some();
        for (frame, selected) in found {
            let fill = match (selected, grouped) {
                (true, true) if !look.modern => Color32::from_rgb(128, 0, 0),
                (true, _) => look.keys[0],
                (_, true) => look.keys[2],
                _ => look.keys[1],
            };
            let at = pos2(column(frame as f32).round() + 0.5, line_of(i) + size.y * 0.5 - 0.5);
            // Ключ кости, которую ведёт физика, — крестик.
            let physical = app.studio.model().is_some_and(|m| {
                row.channels.iter().any(|c| match c {
                    Channel::Bone(b) => m.asset.physical[*b] && m.bones[*b].get(frame).is_some_and(|k| !k.value.physics_off),
                    _ => false,
                })
            });
            if physical && look.gothic {
                // Как и у ромба, левая верхняя кромка светится жёлтым.
                for (shift, color) in [(vec2(-1.0, 0.0), YELLOW), (egui::Vec2::ZERO, fill)] {
                    for d in [vec2(4.0, 4.0), vec2(4.0, -4.0)] {
                        marks.push(Shape::line_segment([at + shift - d, at + shift + d], Stroke::new(1.8, color)));
                    }
                }
                continue;
            }
            marks.push(diamond(at, (size.x.min(size.y) * 0.5 - 1.0).clamp(3.0, 6.0), fill, look.keys[3]));
            if look.gothic {
                let r = (size.x.min(size.y) * 0.5 - 1.0).clamp(3.0, 6.0);
                marks.push(Shape::line_segment([at - vec2(r, 0.0), at - vec2(0.0, r)], Stroke::new(1.0, YELLOW)));
            }
        }
    }
    grid.extend(marks);

    // ─── мышь ───
    let id = Id::unique("шкала");
    if !look.modern {
        let place = Place { header, names, cells, size, first, line: look.line(cells) };
        classic_mouse(app, ui, id, &rows, &place, &row_at, &grid);
        return rows.len();
    }
    let response = ui.interact(cells, id, Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::labeled(Role::Unknown, true, t!("шкала кадров")));
    let (add, stretch) = ui.input(|i| (i.modifiers.command || i.modifiers.shift, i.modifiers.shift));
    let channels = |from: usize, to: usize| -> Vec<Channel> {
        rows.iter()
            .skip(from.min(to))
            .take(from.abs_diff(to) + 1)
            .filter(|r| r.group.is_none_or(|(_, open)| !open))
            .flat_map(|r| r.channels.clone())
            .collect()
    };
    if response.drag_started_by(egui::PointerButton::Primary)
        && let Some(at) = ui.input(|i| i.pointer.press_origin())
    {
        let (row, frame) = (row_at(at.y), frame_at(at.x));
        // Взяли невыбранный ключ — едет он один; взяли выбранный — едут все выбранные.
        let under = rows.get(row).and_then(|r| {
            let found = r.channels.iter().filter_map(|c| app.studio.lane(*c)?.has(frame)).reduce(|a, b| a || b)?;
            Some((r, found))
        });
        if let Some((row, selected)) = under {
            app.studio.checkpoint();
            if !selected {
                app.studio.select_key(&row.channels, frame, add);
            }
            app.timeline.moving = Some((frame, 0));
        } else {
            app.timeline.from = Some((row, frame));
        }
    }
    let pointer = response.interact_pointer_pos().or_else(|| ui.input(|i| i.pointer.latest_pos()));
    if let (Some((from, done)), Some(at)) = (app.timeline.moving, pointer) {
        let wanted = i64::from(frame_at(at.x)) - i64::from(from);
        if wanted != done {
            app.studio.shift_selected_keys(wanted - done);
            app.timeline.moving = Some((from, wanted));
        }
        if response.drag_stopped() {
            app.timeline.moving = None;
        }
    }
    if let (Some((row, frame)), Some(at)) = (app.timeline.from, pointer) {
        let (to_row, to_frame) = (row_at(at.y).min(rows.len().saturating_sub(1)), frame_at(at.x.min(cells.right() - 1.0)));
        let y = (line_of(row.min(to_row)), line_of(row.max(to_row) + 1));
        let x = (column(frame.min(to_frame) as f32) - size.x * 0.5, column(frame.max(to_frame) as f32) + size.x * 0.5);
        let zone = Rect::from_min_max(pos2(x.0, y.0), pos2(x.1, y.1));
        grid.rect(
            zone,
            0.0,
            Color32::from_rgba_unmultiplied(120, 180, 255, 50),
            Stroke::new(1.0, Color32::from_rgb(120, 180, 255)),
            StrokeKind::Inside,
        );
        // За краем шкала едет сама.
        if at.x > cells.right() {
            app.timeline.first += 1.0;
            ui.ctx().request_repaint();
        } else if at.x < cells.left() {
            app.timeline.first = (app.timeline.first - 1.0).max(0.0);
            ui.ctx().request_repaint();
        }
        if response.drag_stopped() {
            app.timeline.from = None;
            if !add {
                app.studio.clear_key_selection();
            }
            let (a, b) = (frame.min(to_frame), frame.max(to_frame));
            let wanted = channels(row, to_row);
            app.studio
                .lanes_mut()
                .into_iter()
                .filter(|(c, _)| wanted.contains(c))
                .for_each(|(_, l)| l.set_selected(true, &|f| (a..=b).contains(&f)));
        }
    }
    if response.clicked()
        && let Some(at) = response.interact_pointer_pos()
    {
        let (index, frame) = (row_at(at.y), frame_at(at.x));
        if let Some(row) = rows.get(index) {
            match app.timeline.last.filter(|_| stretch) {
                Some((row, from)) => {
                    let (a, b) = (from.min(frame), from.max(frame));
                    let wanted = channels(row, index);
                    app.studio
                        .lanes_mut()
                        .into_iter()
                        .filter(|(c, _)| wanted.contains(c))
                        .for_each(|(_, l)| l.set_selected(true, &|f| (a..=b).contains(&f)));
                }
                None => app.studio.select_key(&row.channels, frame, add),
            }
            app.timeline.last = Some((index, frame));
            choose(app, row, add);
        }
        // Переход на кадр не должен двигать шкалу под рукой.
        let first = app.timeline.first;
        app.go(frame as f32);
        app.timeline.start_at(first);
    }
    response.context_menu(|ui| {
        use crate::command::Command as C;
        for command in [C::CopyKeys, C::PasteKeys, C::PasteReversed, C::DeleteKeys] {
            if ui.add_enabled(app.enabled(command), egui::Button::new(command.label())).clicked() {
                app.run(command, &ui.ctx().clone());
            }
        }
    });
    let response = ui.interact(header, id.with("кадры"), Sense::click_and_drag());
    if (response.clicked() || response.dragged())
        && let Some(at) = response.interact_pointer_pos()
    {
        let first = app.timeline.first;
        app.go(frame_at(at.x.min(cells.right() - 1.0).max(cells.left())) as f32);
        (app.timeline.centre, app.timeline.first) = (None, first);
    }
    let response = ui.interact(names, id.with("имена"), Sense::click());
    if response.clicked()
        && let Some(at) = response.interact_pointer_pos()
        && let Some(row) = rows.get(row_at(at.y))
    {
        match row.group {
            Some((group, _)) if at.x < names.left() + 12.0 || row.channels.is_empty() => toggle(app, group),
            _ => choose(app, row, add),
        }
    }
    if response.double_clicked()
        && let Some(at) = response.interact_pointer_pos()
        && let Some(Row { group: Some((group, _)), .. }) = rows.get(row_at(at.y))
    {
        toggle(app, *group);
    }
    rows.len()
}

/// Где стоит шкала прежнего вида.
struct Place {
    header: Rect,
    names: Rect,
    cells: Rect,
    size: egui::Vec2,
    first: f32,
    /// Где черта первого видимого кадра.
    line: f32,
}

/// Мышь на шкале, как в MMD: всё решает нажатие, а не щелчок, и важен только Shift.
fn classic_mouse(app: &mut App, ui: &Ui, id: Id, rows: &[Row], place: &Place, row_at: &dyn Fn(f32) -> usize, grid: &egui::Painter) {
    let Place { header, names, cells, size, first, line } = *place;
    // Щелчки MMD ловит на точку левее и выше клеток.
    let response = ui.interact(cells.with_min_x(cells.left() - 1.0).with_min_y(cells.top() - 1.0), id, Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::labeled(Role::Unknown, true, t!("шкала кадров")));
    let (shift, ctrl, pressed, down, pointer) = ui
        .input(|i| (i.modifiers.shift, i.modifiers.command, i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.latest_pos()));
    let (once, playing) = (!app.timeline.twice, app.play.is_some());
    let hit = |response: &egui::Response| pointer.filter(|_| pressed && response.contains_pointer());
    let frame_at = |x: f32| first as u32 + ((x.floor() - line + 6.0) / size.x).max(0.0) as u32;
    // Пока сцена играет, клетки и номера кадров на мышь не отвечают.
    if let Some(at) = hit(&response).filter(|_| once && !playing) {
        let frame = frame_at(at.x);
        let under = rows.get(row_at(at.y + 1.0)).filter(|r| r.group.is_none_or(|(_, open)| !open)).and_then(|r| {
            let found = r.channels.iter().filter_map(|c| app.studio.lane(*c)?.has(frame)).reduce(|a, b| a || b)?;
            Some((&r.channels, found))
        });
        match under {
            Some((_, true)) if !shift => {
                // Выбранный ключ: дальше едут все выбранные.
                app.studio.checkpoint();
                app.timeline.grip = Some((at.x.floor(), 0));
            }
            Some((channels, selected)) => {
                if !shift {
                    app.studio.clear_key_selection();
                }
                for (_, lane) in app.studio.lanes_mut().into_iter().filter(|(c, _)| channels.contains(c)) {
                    lane.set_selected(!selected, &|f| f == frame);
                }
            }
            None if !shift => app.studio.clear_key_selection(),
            None => {}
        }
        // Рамка тянется от любого нажатия, кроме того, что взяло ключи.
        app.timeline.corner = app.timeline.grip.is_none().then_some(at);
    }
    if let (Some((from, done)), Some(at)) = (app.timeline.grip, pointer) {
        // Сдвиг считается от места нажатия, а не по клеткам.
        let wanted = ((at.x.floor() - from) / size.x) as i64;
        if wanted != done && down {
            app.studio.drag_selected_keys(wanted);
            app.timeline.grip = Some((from, wanted));
        }
    }
    if let (Some(corner), Some(at)) = (app.timeline.corner, pointer) {
        let zone = Rect::from_two_pos(corner, at.min(cells.max - vec2(1.0, 1.0)).max(response.rect.min));
        if zone.size() != egui::Vec2::ZERO {
            if !shift {
                app.studio.clear_key_selection();
            }
            // Клетки рамки сдвинуты от клеток щелчка на точку, как в MMD.
            let cell = |x: f32| ((x.floor() - line + 5.0) / size.x).floor();
            let (a, b) = (first + cell(zone.left()).max(0.0), first + cell(zone.right()));
            let wanted: Vec<Channel> = (row_at(zone.top())..=row_at(zone.bottom()))
                .filter_map(|i| rows.get(i))
                .filter(|r| r.group.is_none_or(|(_, open)| !open))
                .flat_map(|r| r.channels.clone())
                .collect();
            for (_, lane) in app.studio.lanes_mut().into_iter().filter(|(c, _)| wanted.contains(c)) {
                lane.set_selected(!ctrl, &|f| (a..=b).contains(&(f as f32)));
            }
            grid.rect_stroke(zone, 0.0, Stroke::new(1.0, Color32::from_gray(150)), StrokeKind::Middle);
        }
    }
    if !down {
        (app.timeline.grip, app.timeline.corner) = (None, None);
    }
    let response = ui.interact(header, id.with("кадры"), Sense::click());
    if let Some(at) = hit(&response).filter(|_| !playing) {
        app.go(frame_at(at.x) as f32);
    }
    let response = ui.interact(names, id.with("имена"), Sense::click());
    if let Some(at) = hit(&response).filter(|_| once) {
        let row = rows.get(row_at(at.y + 1.0));
        // Узкая полоса слева только раскрывает группы, а щелчок ниже всех строк снимает выбор.
        if at.x < names.left() + 13.0 {
            if let Some((group, _)) = row.and_then(|r| r.group) {
                toggle(app, group);
            }
        } else if let Some(row) = row {
            mark(app, row, shift);
        } else if !shift {
            match app.studio.target {
                Target::Stage => app.studio.stage_rows.clear(),
                Target::Model(_) => app.studio.select_morphs(&[], false),
            }
        }
    }
}

/// Подсветить строку, как в MMD: с Shift — вдобавок к прежним, а подсвеченную — погасить. У группы с Shift
/// каждая кость и каждый морф меняются сами по себе. Активную кость и морф панели меняет только их собственная строка.
fn mark(app: &mut App, row: &Row, shift: bool) {
    let bones: Vec<usize> = row.channels.iter().filter_map(|c| if let Channel::Bone(b) = c { Some(*b) } else { None }).collect();
    let morphs: Vec<usize> = row.channels.iter().filter_map(|c| if let Channel::Morph(m) = c { Some(*m) } else { None }).collect();
    let studio = &mut app.studio;
    if studio.target == Target::Stage {
        let [channel] = row.channels[..] else { return };
        match studio.stage_rows.iter().position(|c| *c == channel) {
            Some(at) if shift => {
                studio.stage_rows.remove(at);
                return;
            }
            None if shift => studio.stage_rows.push(channel),
            _ => studio.stage_rows = vec![channel],
        }
        if let Channel::Accessory(id) = channel {
            studio.accessory = Some(id);
        }
        return;
    }
    if (shift || row.group.is_some())
        && let Some(m) = studio.model_mut()
    {
        if !shift {
            m.selected.fill(false);
            m.morph_rows.fill(false);
            m.show_row = false;
        }
        bones.iter().for_each(|b| m.selected[*b] ^= true);
        morphs.iter().for_each(|i| m.morph_rows[*i] ^= true);
        match row.channels[..] {
            _ if row.group.is_some() => {}
            [Channel::Show] => m.show_row ^= true,
            [Channel::Bone(bone)] if m.selected[bone] => m.active = bone,
            [Channel::Morph(morph)] if m.morph_rows[morph] => {
                if let Some(panel) = m.asset.panels.iter().position(|p| p.contains(&morph)) {
                    m.panel_morphs[panel] = Some(morph);
                }
            }
            _ => {}
        }
        return;
    }
    if row.channels[..] == [Channel::Show] {
        studio.select_morphs(&[], false);
        if let Some(m) = studio.model_mut() {
            m.show_row = true;
        }
    } else if let [bone] = bones[..] {
        studio.select_bone(bone, false);
    } else {
        studio.select_morphs(&morphs, false);
    }
}

fn toggle(app: &mut App, group: usize) {
    if let Some(open) = app.studio.model_mut().and_then(|m| m.open.get_mut(group)) {
        *open = !*open;
    }
}

/// Выбрать то, что стоит в строке: кости, морф панели или аксессуар.
pub fn choose(app: &mut App, row: &Row, add: bool) {
    if app.studio.target == Target::Stage {
        app.studio.stage_rows = row.channels.clone();
        if let [Channel::Accessory(id)] = row.channels[..] {
            app.studio.accessory = Some(id);
        }
        return;
    }
    let bones: Vec<usize> = row.channels.iter().filter_map(|c| if let Channel::Bone(b) = c { Some(*b) } else { None }).collect();
    match (bones.as_slice(), row.channels.as_slice()) {
        ([bone], _) => app.studio.select_bone(*bone, add),
        ([_, ..], _) => app.studio.select_bones(|b| bones.contains(&b), add),
        (_, [Channel::Morph(morph)]) => {
            if let Some(m) = app.studio.model_mut()
                && let Some(panel) = m.asset.panels.iter().position(|p| p.contains(morph))
            {
                m.panel_morphs[panel] = Some(*morph);
            }
        }
        _ => {}
    }
}

/// Волна звука над шкалой: сверху левый канал, снизу правый.
/// `line` — где черта первого видимого кадра.
pub fn wave(app: &App, ui: &Ui, rect: Rect, cells: Rect, line: f32, cell: f32, color: Color32) {
    let Some(player) = &app.player else { return };
    let painter = ui.painter_at(rect);
    let half = rect.height() * 0.25;
    let mut x = cells.left().max(rect.left()).round();
    while x < rect.right().min(cells.right()) {
        let frame = app.timeline.first.floor() + (x - line) / cell;
        let [left, right] = player.wave.peak(frame, frame + 1.0 / cell);
        for (value, middle) in [(left, rect.top() + half), (right, rect.bottom() - half)] {
            let h = (value * half).max(0.5);
            painter.vline(x + 0.5, (middle - h)..=(middle + h), Stroke::new(1.0, color));
        }
        x += 1.0;
    }
}
