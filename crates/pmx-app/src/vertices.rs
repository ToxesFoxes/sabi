//! Вкладка «Вершины»: выбор вершин и правка их привязки к костям.

use eframe::egui;
use mmd_format::pmx::{Pmx, Skinning};
use pmx_doc::ops::{self, mesh};
use pmx_doc::{Sections, weights};

use crate::app::{OpenModel, WARNING_COLOR};
use crate::props::{combo_row, number_row, reference_row, section, vector_row};

/// Состояние инструментов вкладки. В историю правок не входит.
/// Что кисть весов делает с вершинами под ней.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrushMode {
    /// Прибавляет вес выбранной кости.
    Add,
    /// Убавляет вес выбранной кости.
    Subtract,
    /// Доводит вес выбранной кости до значения поля «Вес».
    Blend,
    /// Сглаживает веса всех костей по соседям сетки.
    Smooth,
    /// Сразу ставит вес поля «Вес», одинаково по всему кругу.
    Fill,
    /// Привязывает к четырём заданным костям с заданными долями.
    Four,
    /// Вес плавно меняется вдоль проведённой линии.
    Line,
    /// Красит не вес, а дополнительные UV.
    Uv,
}

/// Как кисть накладывает значение на дополнительные UV.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UvBlend {
    #[default]
    Replace,
    Add,
    Multiply,
    /// Четвёртое число — непрозрачность.
    Mix,
}

const BRUSH_MODES: [(BrushMode, &str); 4] = [
    (BrushMode::Add, "прибавлять"),
    (BrushMode::Subtract, "убавлять"),
    (BrushMode::Blend, "доводить до веса"),
    (BrushMode::Smooth, "сглаживать"),
];

pub struct VertexTools {
    /// Выбирать только вершины, обращённые к камере.
    pub facing_only: bool,
    /// Кость, с весом которой работают инструменты; её веса показываются цветом.
    pub bone: i32,
    pub weight: f32,
    pub replace_with: i32,
    pub material: i32,
    pub offset: [f32; 3],
    pub edge_scale: f32,
    /// На каком расстоянии вершины считаются стоящими в одной точке.
    pub weld_distance: f32,
    /// Не сливать вершины с разными текстурными координатами и с разными нормалями.
    pub keep_seams: bool,
    pub keep_edges: bool,
    /// Откуда начата рамка выбора в 3D-виде.
    pub drag_start: Option<egui::Pos2>,
    /// Поверхность закрашена весом выбранной кости.
    pub heat: bool,
    /// Левая кнопка в 3D-виде красит веса, а не выбирает вершины.
    pub brush: bool,
    pub brush_mode: BrushMode,
    /// Радиус кисти в точках экрана.
    pub brush_radius: f32,
    /// Сила одного мазка в середине кисти.
    pub brush_strength: f32,
    /// Кисть трогает только вершины, у которых уже есть вес кости, или только выбранные.
    pub only_weighted: bool,
    pub only_chosen: bool,
    /// Закрашенное становится QDEF.
    pub qdef: bool,
    /// Кости и доли кисти «четыре кости».
    pub four: [(i32, f32); 4],
    pub only_two: bool,
    /// Вес в начале и в конце линии.
    pub range: [f32; 2],
    pub uv_channel: usize,
    pub uv_value: [f32; 4],
    pub uv_blend: UvBlend,
    pub uv_limit: bool,
    /// Средние веса выбранных вершин и то, для чего они посчитаны.
    shares: Option<((u64, u64), Shares)>,
    /// Где поставлен последний мазок и номер прохода кисти: проход — один шаг отмены.
    pub last_dab: Option<egui::Pos2>,
    pub stroke: u64,
    /// На каком расстоянии от зеркальной точки ищется парная вершина.
    pub mirror_tolerance: f32,
}

impl Default for VertexTools {
    fn default() -> Self {
        Self {
            facing_only: true,
            bone: -1,
            weight: 1.0,
            replace_with: -1,
            material: -1,
            offset: [0.0; 3],
            edge_scale: 1.0,
            weld_distance: 0.0001,
            keep_seams: true,
            keep_edges: true,
            drag_start: None,
            heat: false,
            brush: false,
            brush_mode: BrushMode::Add,
            brush_radius: 40.0,
            brush_strength: 0.2,
            only_weighted: false,
            only_chosen: false,
            qdef: false,
            four: [(-1, 1.0), (-1, 0.0), (-1, 0.0), (-1, 0.0)],
            only_two: false,
            range: [0.0, 1.0],
            uv_channel: 0,
            uv_value: [1.0, 1.0, 1.0, 1.0],
            uv_blend: UvBlend::Replace,
            uv_limit: true,
            shares: None,
            last_dab: None,
            stroke: 0,
            mirror_tolerance: 0.01,
        }
    }
}

impl VertexTools {
    /// Наложить значение кисти на набор UV.
    pub fn blend_uv(&self, uv: &mut [f32; 4]) {
        let own = self.uv_value;
        for (n, place) in uv.iter_mut().enumerate() {
            *place = match self.uv_blend {
                UvBlend::Replace => own[n],
                UvBlend::Add => *place + own[n],
                UvBlend::Multiply => *place * own[n],
                UvBlend::Mix => *place + (own[n] - *place) * own[3].clamp(0.0, 1.0),
            };
            if self.uv_limit {
                *place = place.clamp(0.0, 1.0);
            }
        }
    }
}

/// Какие вершины разрешено трогать кистью.
pub(crate) fn suitable(model: &OpenModel, tools: &VertexTools) -> Vec<bool> {
    let picked = |i: usize| !tools.only_chosen || model.vertex_selection.get(i).copied().unwrap_or(false);
    let vertices = model.doc.pmx().vertices.iter().enumerate();
    vertices.map(|(i, v)| picked(i) && (!tools.only_weighted || weights::weight_of(&v.skinning, tools.bone) > 0.0)).collect()
}

/// Как новый выбор сочетается с прежним.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SelectMode {
    Replace,
    Add,
    Remove,
}

impl OpenModel {
    /// Изменить выбор вершин.
    pub fn select_vertices(&mut self, picked: impl IntoIterator<Item = usize>, mode: SelectMode) {
        if mode == SelectMode::Replace {
            self.vertex_selection.fill(false);
        }
        for i in picked {
            if let Some(slot) = self.vertex_selection.get_mut(i) {
                *slot = mode != SelectMode::Remove;
            }
        }
        self.selection_version += 1;
    }

    /// Запомнить выбор вершин, чтобы к нему можно было вернуться.
    pub fn remember_selection(&mut self) {
        self.past_selection.clone_from(&self.vertex_selection);
    }

    /// Какие вершины видны и доступны выбору: ни материал, ни маска их не прячут.
    pub fn pickable(&self) -> Vec<bool> {
        let mut visible = pickable_vertices(self.doc.pmx(), &self.hidden);
        visible.iter_mut().zip(&self.masked).for_each(|(visible, masked)| *visible &= !masked);
        visible
    }

    /// Какие грани прячет маска: те, у которых скрыта хоть одна вершина.
    pub fn masked_faces(&self) -> Vec<bool> {
        let masked = |v: &u32| self.masked.get(*v as usize).copied().unwrap_or(false);
        self.doc.pmx().faces.as_chunks::<3>().0.iter().map(|t| t.iter().any(masked)).collect()
    }

    /// Грани, которых не видно. В прежнем виде маска прячет только точки вершин
    /// и не даёт их выбрать, а сама модель видна целиком.
    pub fn hidden_faces(&self, legacy: bool) -> Vec<bool> {
        if legacy || !self.masked.contains(&true) { Vec::new() } else { self.masked_faces() }
    }

    /// Скрыть вершины, отмеченные в `masked`, и сбросить их выбор.
    pub fn set_mask(&mut self, masked: Vec<bool>) {
        self.masked = masked;
        self.mask_version += 1;
        self.selection_version += 1;
        self.vertex_selection.iter_mut().zip(&self.masked).for_each(|(chosen, masked)| *chosen &= !masked);
    }

    pub fn selected_vertices(&self) -> Vec<usize> {
        self.vertex_selection.iter().enumerate().filter(|(_, s)| **s).map(|(i, _)| i).collect()
    }
}

/// Какие вершины можно показывать и выбирать: все, кроме принадлежащих
/// только скрытым материалам. Вершины, не входящие ни в одну грань, видны.
pub fn pickable_vertices(pmx: &Pmx, hidden: &[bool]) -> Vec<bool> {
    let count = pmx.vertices.len();
    let (mut visible, mut used) = (vec![false; count], vec![false; count]);
    let mut start = 0usize;
    for (i, material) in pmx.materials.iter().enumerate() {
        let end = start.saturating_add(usize::try_from(material.index_count).unwrap_or(0)).min(pmx.faces.len());
        let shown = !hidden.get(i).copied().unwrap_or(false);
        for &v in &pmx.faces[start.min(end)..end] {
            if let Some(slot) = used.get_mut(v as usize) {
                *slot = true;
                visible[v as usize] |= shown;
            }
        }
        start = end;
    }
    visible.iter().zip(&used).map(|(visible, used)| *visible || !*used).collect()
}

fn skinning_text(pmx: &Pmx, skinning: &Skinning) -> String {
    let kind = match skinning {
        Skinning::Bdef1 { .. } => "BDEF1",
        Skinning::Bdef2 { .. } => "BDEF2",
        Skinning::Bdef4 { .. } => "BDEF4",
        Skinning::Sdef { .. } => "SDEF",
        Skinning::Qdef { .. } => "QDEF",
    };
    let bones: Vec<String> = weights::influences(skinning)
        .into_iter()
        .map(|(bone, weight)| {
            let name =
                usize::try_from(bone).ok().and_then(|i| pmx.bones.get(i)).map_or(t!("(нет такой кости)"), |b| b.name.as_str());
            format!("{bone}: {name} — {weight:.3}")
        })
        .collect();
    format!("{kind}\n{}", bones.join("\n"))
}

/// Нарисовать вкладку. Возвращает сообщение для строки состояния, если было действие.
/// Кости и их доли.
type Shares = Vec<(i32, f32)>;

/// Сколько костей показать полосками.
const MOST_BARS: usize = 8;

/// Какая доля выбранных вершин приходится на каждую кость, по убыванию.
fn average_weights(pmx: &Pmx, selected: &[usize]) -> Shares {
    let mut sums = std::collections::BTreeMap::<i32, f64>::new();
    for vertex in selected.iter().filter_map(|i| pmx.vertices.get(*i)) {
        for (bone, weight) in weights::influences(&vertex.skinning) {
            *sums.entry(bone).or_default() += f64::from(weight);
        }
    }
    let count = selected.len().max(1) as f64;
    let mut shares: Shares = sums.into_iter().map(|(b, w)| (b, (w / count) as f32)).filter(|(_, w)| *w > 0.0005).collect();
    shares.sort_by(|a, b| b.1.total_cmp(&a.1));
    shares
}

/// Полоска веса кости; щелчок берёт кость для кисти и правок.
fn weight_bar(ui: &mut egui::Ui, name: &str, share: f32, on: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, t!("Вес: {} — {}", name, format!("{share:.2}"))));
    let v = ui.visuals();
    let color = if on || response.hovered() { v.text_color() } else { v.weak_text_color() };
    let painter = ui.painter();
    painter.text(rect.left_top() + egui::vec2(0.0, 2.0), egui::Align2::LEFT_TOP, name, egui::FontId::proportional(12.5), color);
    let number = egui::FontId::monospace(12.0);
    painter.text(rect.right_top() + egui::vec2(0.0, 2.0), egui::Align2::RIGHT_TOP, format!("{share:.2}"), number, color);
    let track = egui::Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - 7.0), egui::pos2(rect.right(), rect.bottom() - 2.0));
    painter.rect_filled(track, 2.5, v.widgets.inactive.bg_fill);
    let [r, g, b] = crate::app::heat_color(share).map(|c| (c * 255.0) as u8);
    let filled = egui::Rect::from_min_size(track.min, egui::vec2(track.width() * share.clamp(0.0, 1.0), track.height()));
    painter.rect_filled(filled, 2.5, egui::Color32::from_rgb(r, g, b));
    response
}

pub fn panel(ui: &mut egui::Ui, model: &mut OpenModel, tools: &mut VertexTools) -> Option<String> {
    let mut notice = None;
    let selected = model.selected_vertices();
    let total = model.doc.pmx().vertices.len();
    let bone_names: Vec<String> = model.doc.pmx().bones.iter().map(|b| b.name.clone()).collect();
    let bone_names: Vec<&str> = bone_names.iter().map(String::as_str).collect();
    let material_names: Vec<String> = model.doc.pmx().materials.iter().map(|m| m.name.clone()).collect();
    let material_names: Vec<&str> = material_names.iter().map(String::as_str).collect();
    let has_selection = !selected.is_empty();
    let has_bone = usize::try_from(tools.bone).is_ok_and(|b| b < bone_names.len());

    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.label(t!("Выбрано вершин: {} из {}", selected.len(), total));
        ui.weak(t!("В 3D-виде: рамка или щелчок левой кнопкой; Shift добавляет, Ctrl убирает."));
        ui.horizontal_wrapped(|ui| {
            if ui.small_button(t!("Выбрать все")).clicked() {
                model.select_vertices(0..total, SelectMode::Replace);
            }
            if ui.add_enabled(has_selection, egui::Button::new(t!("Снять выбор")).small()).clicked() {
                model.select_vertices([], SelectMode::Replace);
            }
            if ui.small_button(t!("Обратить выбор")).clicked() {
                let inverted: Vec<usize> = (0..total).filter(|i| !model.vertex_selection[*i]).collect();
                model.select_vertices(inverted, SelectMode::Replace);
            }
        });
        ui.checkbox(&mut tools.facing_only, t!("Только обращённые к камере"));

        section(ui, t!("Кость"));
        egui::Grid::new("кость вершин").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            if let Some(bone) = reference_row(ui, t!("Кость"), t!("кость вершин"), tools.bone, &bone_names) {
                tools.bone = bone;
            }
        });
        ui.weak(t!("Веса этой кости показаны цветом точек: от синего (мало) до красного (вся вершина)."));
        ui.checkbox(&mut tools.heat, t!("Закрасить поверхность весом"));
        if ui.add_enabled(has_bone, egui::Button::new(t!("Выбрать вершины кости"))).clicked() {
            let pmx = model.doc.pmx();
            let on_bone: Vec<usize> = (0..total).filter(|i| weights::weight_of(&pmx.vertices[*i].skinning, tools.bone) > 0.0).collect();
            notice = Some(t!("Вершин на кости: {}", on_bone.len()));
            model.select_vertices(on_bone, SelectMode::Replace);
        }

        section(ui, t!("Веса выбранных вершин"));
        if has_selection {
            let key = (model.doc.revision(), model.selection_version);
            if tools.shares.as_ref().is_none_or(|(have, _)| *have != key) {
                tools.shares = Some((key, average_weights(model.doc.pmx(), &selected)));
            }
            let shares = tools.shares.as_ref().map_or(&[][..], |(_, shares)| shares);
            for &(bone, share) in shares.iter().take(MOST_BARS) {
                let name = usize::try_from(bone).ok().and_then(|b| bone_names.get(b)).copied().unwrap_or("—");
                if weight_bar(ui, name, share, bone == tools.bone).clicked() {
                    tools.bone = bone;
                }
            }
            if shares.len() > MOST_BARS {
                ui.weak(t!("и ещё {}", shares.len() - MOST_BARS));
            }
            ui.add_space(4.0);
        }
        // Каждая правка весов — одна операция над всеми выбранными вершинами.
        let reweigh = |model: &mut OpenModel, label: &str, change: &dyn Fn(&Skinning) -> Skinning| {
            model.doc.edit(label, Sections::VERTICES, |p| {
                for &i in &selected {
                    p.vertices[i].skinning = change(&p.vertices[i].skinning);
                }
            });
        };
        let (bone, weight) = (tools.bone, tools.weight);
        let ready = has_selection && has_bone;
        egui::Grid::new("вес вершин").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            let label = ui.label(t!("Вес"));
            ui.add(egui::Slider::new(&mut tools.weight, 0.0..=1.0)).labelled_by(label.id);
            ui.end_row();
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(ready, egui::Button::new(t!("Задать вес")))
                .on_hover_text(t!("Вес кости станет таким; остальные кости поделят остаток"))
                .clicked()
            {
                reweigh(model, t!("Задать вес кости"), &|s| weights::set_weight(s, bone, weight));
            }
            if ui.add_enabled(ready, egui::Button::new(t!("Прибавить"))).clicked() {
                reweigh(model, t!("Прибавить вес кости"), &|s| weights::add_weight(s, bone, weight));
            }
            if ui.add_enabled(ready, egui::Button::new(t!("Убавить"))).clicked() {
                reweigh(model, t!("Убавить вес кости"), &|s| weights::add_weight(s, bone, -weight));
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(ready, egui::Button::new(t!("Целиком на кость")))
                .on_hover_text(t!("Привязать выбранные вершины только к этой кости"))
                .clicked()
            {
                reweigh(model, t!("Привязать вершины к кости"), &|_| Skinning::Bdef1 { bone });
            }
            if ui
                .add_enabled(ready, egui::Button::new(t!("Убрать кость")))
                .on_hover_text(t!("Вес кости перейдёт остальным костям вершины"))
                .clicked()
            {
                reweigh(model, t!("Убрать кость из привязки"), &|s| weights::set_weight(s, bone, 0.0));
            }
            if ui
                .add_enabled(has_selection, egui::Button::new(t!("Нормализовать веса")))
                .on_hover_text(t!("Привести сумму весов к единице, убрать повторы костей"))
                .clicked()
            {
                reweigh(model, t!("Нормализовать веса"), &weights::normalize);
            }
        });
        egui::Grid::new("замена кости").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            if let Some(bone) = reference_row(ui, t!("Заменить на"), t!("замена кости"), tools.replace_with, &bone_names)
            {
                tools.replace_with = bone;
            }
        });
        let can_replace = ready && usize::try_from(tools.replace_with).is_ok_and(|b| b < bone_names.len());
        if ui
            .add_enabled(can_replace, egui::Button::new(t!("Заменить кость")))
            .on_hover_text(t!("Вес выбранной кости перейдёт кости «Заменить на»"))
            .clicked()
        {
            let to = tools.replace_with;
            reweigh(model, t!("Заменить кость в привязке"), &|s| weights::replace_bone(s, bone, to));
        }

        section(ui, t!("Кисть и перенос весов"));
        ui.checkbox(&mut tools.brush, t!("Кисть весов")).on_hover_text(t!(
            "Левая кнопка в 3D-виде не выбирает вершины, а красит вес выбранной кости. Один проход кисти — один шаг отмены."
        ));
        if tools.brush {
            egui::Grid::new("кисть весов").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                let titles: Vec<String> = BRUSH_MODES.iter().map(|(_, title)| crate::i18n::tr(title).to_owned()).collect();
                let current = BRUSH_MODES.iter().position(|(mode, _)| *mode == tools.brush_mode).unwrap_or(0);
                if let Some(pick) = combo_row(ui, t!("Действие"), t!("действие кисти"), current, &titles) {
                    tools.brush_mode = BRUSH_MODES[pick].0;
                }
                let label = ui.label(t!("Радиус, точек"));
                ui.add(egui::Slider::new(&mut tools.brush_radius, 4.0..=300.0).fixed_decimals(0)).labelled_by(label.id);
                ui.end_row();
                let label = ui.label(t!("Сила"));
                ui.add(egui::Slider::new(&mut tools.brush_strength, 0.01..=1.0)).labelled_by(label.id);
                ui.end_row();
            });
            match tools.brush_mode {
                BrushMode::Smooth => ui.weak(t!("Сглаживаются веса всех костей: вершина сдвигается к среднему своих соседей по сетке.")),
                _ if !has_bone && tools.brush_mode != BrushMode::Uv => {
                    ui.colored_label(WARNING_COLOR, t!("Выберите кость выше: кисть красит её вес."))
                }
                BrushMode::Blend => ui.weak(t!("Вес доводится до значения поля «Вес» выше.")),
                _ => ui.weak(t!("К краю кисти сила спадает до нуля.")),
            };
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(has_selection, egui::Button::new(t!("Сгладить веса")))
                .on_hover_text(t!("Веса выбранных вершин сдвигаются наполовину к среднему их соседей по сетке"))
                .clicked()
            {
                let touched: Vec<(usize, f32)> = selected.iter().map(|&i| (i, 0.5)).collect();
                let changed = model.doc.edit("Сгладить веса", Sections::VERTICES, |p| weights::smooth(p, &touched));
                notice = Some(t!("Сглажено вершин: {}", changed));
            }
            if ui
                .add_enabled(has_selection, egui::Button::new(t!("Перенести с другой стороны")))
                .on_hover_text(t!(
                    "Выбранные вершины получают веса вершин, зеркальных им по X; кости заменяются парными (左 ↔ 右, _L ↔ _R)"
                ))
                .clicked()
            {
                let tolerance = tools.mirror_tolerance;
                let report = model.doc.edit("Зеркальный перенос весов", Sections::VERTICES, |p| {
                    weights::mirror(p, &selected, tolerance)
                });
                notice = Some(t!("Перенесено вершин: {}, без пары: {}", report.copied, report.unmatched));
            }
        });
        egui::Grid::new("допуск зеркала").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            if let Some(v) = number_row(ui, t!("Допуск зеркала"), tools.mirror_tolerance, 0.001, 0.0001..=10.0) {
                tools.mirror_tolerance = v;
            }
        });

        section(ui, t!("Материал"));
        egui::Grid::new("материал вершин").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            if let Some(material) = reference_row(ui, t!("Материал"), t!("материал вершин"), tools.material, &material_names)
            {
                tools.material = material;
            }
        });
        let has_material = usize::try_from(tools.material).is_ok_and(|m| m < material_names.len());
        if ui.add_enabled(has_material, egui::Button::new(t!("Выбрать вершины материала"))).clicked() {
            let pmx = model.doc.pmx();
            let start: usize = pmx.materials[..tools.material as usize].iter().map(|m| m.index_count.max(0) as usize).sum();
            let end = (start + pmx.materials[tools.material as usize].index_count.max(0) as usize).min(pmx.faces.len());
            let vertices: Vec<usize> = pmx.faces[start.min(end)..end].iter().map(|v| *v as usize).collect();
            model.select_vertices(vertices, SelectMode::Replace);
        }

        section(ui, t!("Сетка"));
        egui::Grid::new("слияние вершин").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            if let Some(distance) = number_row(ui, t!("Расстояние"), tools.weld_distance, 0.0001, 0.0..=10.0) {
                tools.weld_distance = distance;
            }
        });
        ui.checkbox(&mut tools.keep_seams, t!("Не сливать через шов развёртки"))
            .on_hover_text(t!("Сливаются только вершины с одинаковыми текстурными координатами: иначе по шву текстура поедет"));
        ui.checkbox(&mut tools.keep_edges, t!("Не сливать жёсткие рёбра"))
            .on_hover_text(t!("Сливаются только вершины с одинаковыми нормалями: иначе жёсткое ребро станет сглаженным"));
        ui.horizontal_wrapped(|ui| {
            let distance = tools.weld_distance;
            let matching = mesh::WeldMatch { uv: tools.keep_seams, normal: tools.keep_edges };
            let weld = egui::Button::new(t!("Слить ближние"));
            if ui
                .add_enabled(selected.len() > 1, weld)
                .on_hover_text(t!("Выбранные вершины, стоящие не дальше заданного расстояния друг от друга, становятся одной"))
                .clicked()
            {
                let (_, removal) =
                    model.doc.edit("Слить вершины", mesh::SECTIONS, |p| mesh::weld(p, &selected, distance, matching));
                notice = Some(t!("Слито вершин: {}, пропало треугольников: {}", removal.vertices, removal.triangles));
            }
            let mirror = egui::Button::new(t!("Зеркальная копия"));
            if ui
                .add_enabled(has_selection, mirror)
                .on_hover_text(t!("Копия выбранных вершин и их граней по другую сторону от плоскости X = 0, с привязкой к парным костям"))
                .clicked()
            {
                let made = model.doc.edit("Зеркальная копия", mesh::SECTIONS, |p| mesh::mirror(p, &selected));
                // Выбранной остаётся копия: её обычно сразу двигают или сшивают с оригиналом.
                model.vertex_selection = vec![false; model.doc.pmx().vertices.len()];
                model.select_vertices(made.first_vertex..made.first_vertex + made.vertices, SelectMode::Replace);
                notice = Some(t!("Скопировано вершин: {}, граней: {}", made.vertices, made.triangles));
            }
        });
        ui.horizontal_wrapped(|ui| {
            let distance = tools.weld_distance;
            let rebuild = egui::Button::new(t!("Пересчитать нормали"));
            if ui.add_enabled(has_selection, rebuild).on_hover_text(t!("По граням, в которые входит вершина")).clicked()
            {
                let changed =
                    model.doc.edit("Пересчитать нормали", Sections::VERTICES, |p| mesh::recompute_normals(p, &selected));
                notice = Some(t!("Изменено нормалей: {}", changed));
            }
            if ui.add_enabled(has_selection, egui::Button::new(t!("Развернуть нормали"))).clicked() {
                let changed =
                    model.doc.edit("Развернуть нормали", Sections::VERTICES, |p| mesh::flip_normals(p, &selected));
                notice = Some(t!("Развёрнуто нормалей: {}", changed));
            }
            let smooth = egui::Button::new(t!("Сгладить нормали на швах"));
            if ui
                .add_enabled(selected.len() > 1, smooth)
                .on_hover_text(t!("Вершины, стоящие в одной точке, получают общую нормаль; сами вершины остаются раздельными"))
                .clicked()
            {
                let changed = model.doc.edit("Сгладить нормали на швах", Sections::VERTICES, |p| {
                    mesh::smooth_normals(p, &selected, distance)
                });
                notice = Some(t!("Изменено нормалей: {}", changed));
            }
        });

        section(ui, t!("Положение и контур"));
        egui::Grid::new("сдвиг вершин").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            if let Some(offset) = vector_row(ui, t!("Сдвиг"), tools.offset, 0.01, 1.0) {
                tools.offset = offset;
            }
            if let Some(scale) = number_row(ui, t!("Контур"), tools.edge_scale, 0.01, 0.0..=100.0) {
                tools.edge_scale = scale;
            }
        });
        ui.horizontal_wrapped(|ui| {
            let offset = tools.offset;
            if ui.add_enabled(has_selection && offset != [0.0; 3], egui::Button::new(t!("Сдвинуть"))).clicked() {
                model.doc.edit("Сдвинуть вершины", Sections::VERTICES, |p| {
                    for &i in &selected {
                        for (value, delta) in p.vertices[i].position.iter_mut().zip(offset) {
                            *value += delta;
                        }
                    }
                });
            }
            let scale = tools.edge_scale;
            if ui
                .add_enabled(has_selection, egui::Button::new(t!("Задать контур")))
                .on_hover_text(t!("Множитель толщины контура у выбранных вершин"))
                .clicked()
            {
                model.doc.edit("Контур вершин", Sections::VERTICES, |p| {
                    for &i in &selected {
                        p.vertices[i].edge_scale = scale;
                    }
                });
            }
            if ui
                .add_enabled(has_selection, egui::Button::new(t!("Удалить вершины")))
                .on_hover_text(t!("Вместе с треугольниками, в которые они входят"))
                .clicked()
            {
                let (_, removal) =
                    model.doc.edit("Удалить вершины", ops::VERTEX_REMOVAL_SECTIONS, |p| ops::remove_vertices(p, &selected));
                notice = Some(t!("Удалено вершин: {}, треугольников: {}", removal.vertices, removal.triangles));
            }
        });

        // Подробности — когда выбрана ровно одна вершина.
        if let [index] = selected[..] {
            let Some(vertex) = model.doc.pmx().vertices.get(index).cloned() else { return };
            section(ui, &t!("Вершина №{}", index));
            egui::Grid::new("одна вершина").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                if let Some(position) = vector_row(ui, t!("Позиция"), vertex.position, 0.01, 1.0) {
                    model.doc.edit_merged("Позиция вершины", Sections::VERTICES, 9 << 56 | index as u64, |p| {
                        p.vertices[index].position = position
                    });
                }
                ui.weak(t!("Нормаль"));
                ui.label(format!("{:.3}  {:.3}  {:.3}", vertex.normal[0], vertex.normal[1], vertex.normal[2]));
                ui.end_row();
                ui.weak("UV");
                ui.label(format!("{:.4}  {:.4}", vertex.uv[0], vertex.uv[1]));
                ui.end_row();
                ui.weak(t!("Привязка"));
                ui.label(skinning_text(model.doc.pmx(), &vertex.skinning));
                ui.end_row();
            });
        }
    });
    notice
}
