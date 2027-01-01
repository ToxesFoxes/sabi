//! Сцена в видеопамяти: фигуры моделей и аксессуаров, их вершины в нынешней позе и рисование кадра.

use std::collections::HashMap;
use std::sync::Arc;

use rayon::prelude::*;

use crate::backdrop::Backs;
use mmd_scene::{Accessory, Asset, Id, Model, Project, Stage};
use pmx_anim::{Pose, deform_into, morphed_materials};
use pmx_render::glam::{Mat4, Vec3};
use pmx_render::{
    Actor, Backcloth, Lens, LineSet, LineVertex, MaterialDesc, MeshVertex, ModelGpu, Picture, PrepareOptions, PreparedModel, RenderTarget,
    Renderer, StageFrame, Sun, TextureKey, Wire, describe_materials, geometry, prepare, wgpu,
};

/// До такой стороны уменьшаются картинки моделей, пока сцену рисуют эффекты: крупные нужны только им.
const LIGHT: u32 = 256;

/// Меньшие куски работы дороже раздавать ядрам, чем считать.
const PIECE: usize = 2048;

/// Файл, прочитанный и подготовленный к показу: это можно делать мимо окна.
pub struct Ready {
    pub asset: Arc<Asset>,
    pub prepared: PreparedModel,
}

impl Ready {
    pub fn new(asset: Arc<Asset>, options: &PrepareOptions) -> Self {
        let mut prepared = prepare(&asset.pmx, asset.folder(), options);
        as_in_mmd(&asset, &mut prepared.materials);
        Self { prepared, asset }
    }
}

/// У аксессуаров MMD свой свет, а изнанка граней не видна.
fn as_in_mmd(asset: &Asset, materials: &mut [MaterialDesc]) {
    if asset.is_accessory() {
        materials.iter_mut().for_each(|m| (m.accessory, m.double_sided) = (true, false));
    }
}

struct Figure {
    asset: Arc<Asset>,
    gpu: ModelGpu,
    /// Картинки уменьшены: модель рисует движок эффектов, и у него они свои.
    light: bool,
    /// Описания материалов без морфов.
    plain: Vec<MaterialDesc>,
    /// Что уже лежит в видеопамяти: цвета материалов записываются, только когда изменились.
    written: Option<Look>,
    /// Вершины изменились, но в видеопамяти ещё прежние.
    fresh: bool,
    bounds: (Vec3, Vec3),
    rest: Vec<MeshVertex>,
    /// Вершины нынешней позы и номер их последней записи.
    posed: Vec<MeshVertex>,
    vertices: u64,
    paint: u64,
    wired: bool,
    /// Материалы с текстурой `screen.bmp`: на ней может быть виден сам кадр.
    screens: Vec<usize>,
    /// Они же по правилам нового вида и прежнего.
    rules: [Vec<usize>; 2],
    /// Правила сменились, а на текстурах ещё то, что было.
    stale: bool,
    /// Что на ней сейчас, если не файл.
    seen: Option<wgpu::TextureView>,
    /// Материалы, какими их записали в последний раз.
    painted: Vec<MaterialDesc>,
}

/// Всё, от чего зависят цвета материалов.
#[derive(Clone, PartialEq)]
struct Look {
    morphs: Vec<f32>,
    edge: f32,
    edge_color: [f32; 3],
    opacity: f32,
    /// Полупрозрачна, как в MMD: непрозрачность не умножается, а задана, и контура нет.
    bare: bool,
    self_shadow: bool,
}

/// Фигура, какой её видят эффекты.
pub(crate) struct Seen<'a> {
    pub asset: &'a Arc<Asset>,
    pub rest: &'a [MeshVertex],
    pub posed: &'a [MeshVertex],
    /// Номера последних записей вершин и цветов: по ним видно, что изменилось.
    pub vertices: u64,
    pub paint: u64,
    pub materials: &'a [MaterialDesc],
    pub screens: &'a [usize],
}

/// Свет, фон и тени кадра.
pub(crate) struct Light {
    pub background: [f32; 3],
    pub color: [f32; 3],
    /// Цвет тени на полу.
    pub ground: Option<[f32; 4]>,
    /// Камера карты теней.
    pub sun: Option<Sun>,
}

/// Чем кадр в окне отличается от готовой картинки.
#[derive(Clone, Copy, Debug)]
pub struct Shown {
    /// Сетка и оси.
    pub axes: bool,
    pub wireframe: bool,
    /// Полупрозрачные модели, чтобы видеть кости сквозь них.
    pub ghost: bool,
    /// Моделей не видно совсем.
    pub hidden: bool,
    /// Контуры и тени: MMD убирает их, пока правят модель.
    pub finish: bool,
    /// Пустое место остаётся прозрачным.
    pub transparent: bool,
    /// Показать в углу карту теней.
    pub map: bool,
    /// Прежний вид: каркас и полупрозрачные модели такие же, как в MMD.
    pub classic: bool,
}

impl Shown {
    /// Полупрозрачные модели MMD рисует без контуров и теней на полу.
    pub(crate) fn bare(&self) -> bool {
        self.ghost && self.classic
    }

    /// Чем рисовать рёбра граней; `None` — рисуется поверхность.
    fn wire(&self, renderer: &Renderer) -> Option<Wire> {
        self.wireframe.then(|| if self.classic && renderer.paints_wires() { Wire::Painted } else { Wire::Black })
    }
}

#[derive(Default)]
pub struct Cast {
    figures: HashMap<Id, Figure>,
    /// Сетка и чей у неё вид: прежний ли.
    grid: Option<(bool, LineSet)>,
    /// Прошлый кадр для текстур `screen.bmp`.
    screen: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// По каким правилам узнаются эти текстуры: прежнего ли вида.
    classic: bool,
}

impl Cast {
    pub fn has(&self, id: Id, asset: &Arc<Asset>) -> bool {
        self.figures.get(&id).is_some_and(|f| Arc::ptr_eq(&f.asset, asset))
    }

    /// Показать файл под этим номером. `light` — с уменьшенными картинками.
    pub fn put(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, renderer: &Renderer, id: Id, ready: &Ready, light: bool) {
        let gpu = renderer.upload_sized(device, queue, &ready.prepared, if light { LIGHT } else { u32::MAX });
        // Счёт записей идёт дальше: по нему движок эффектов узнаёт о новой позе.
        let (vertices, paint) = self.figures.get(&id).map_or((0, 0), |f| (f.vertices + 1, f.paint + 1));
        let mut plain = describe_materials(&ready.asset.pmx);
        as_in_mmd(&ready.asset, &mut plain);
        let usual: Vec<usize> = plain.iter().enumerate().filter(|(_, m)| is_screen(&ready.asset.pmx, m.texture)).map(|(i, _)| i).collect();
        let classic = if ready.asset.is_accessory() { ready.asset.screens.clone() } else { usual.clone() };
        let rules = [usual, classic];
        let figure = Figure {
            asset: ready.asset.clone(),
            gpu,
            light,
            painted: plain.clone(),
            plain,
            screens: rules[usize::from(self.classic)].clone(),
            rules,
            stale: false,
            seen: None,
            written: None,
            fresh: false,
            bounds: ready.prepared.bounds,
            rest: geometry(&ready.asset.pmx).0,
            posed: Vec::new(),
            vertices,
            paint,
            wired: false,
        };
        self.figures.insert(id, figure);
    }

    /// Забыть всё загруженное: картинки перечитаются с диска.
    pub fn clear(&mut self) {
        self.figures.clear();
    }

    /// Уменьшить картинки всех фигур: сцену рисуют эффекты.
    pub fn lighten(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, renderer: &Renderer) {
        for figure in self.figures.values_mut().filter(|f| !f.light) {
            renderer.lighten(device, queue, &mut figure.gpu, &figure.painted, LIGHT);
            (figure.light, figure.seen) = (true, None);
        }
    }

    pub fn is_light(&self) -> bool {
        self.figures.values().any(|f| f.light)
    }

    pub fn largest_picture(&self) -> u32 {
        self.figures.values().map(|f| f.gpu.largest_picture()).max().unwrap_or(0)
    }

    /// Каких фигур не хватает для показа сцены. `full` — и тех, чьи картинки уменьшены.
    pub fn missing(&self, project: &Project, full: bool) -> Vec<(Id, Arc<Asset>)> {
        let models = project.models.iter().map(|m| (m.id, &m.asset));
        let all = models.chain(project.accessories.iter().map(|a| (a.id, &a.asset)));
        let fits = |id: Id, asset| self.has(id, asset) && !(full && self.figures.get(&id).is_some_and(|f| f.light));
        all.filter(|(id, asset)| !fits(*id, asset)).map(|(id, asset)| (id, asset.clone())).collect()
    }

    /// Поставить вершины и цвета всех фигур по нынешнему состоянию сцены.
    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &Renderer,
        project: &Project,
        stage: &Stage,
        shown: Shown,
    ) {
        if std::mem::replace(&mut self.classic, shown.classic) != shown.classic {
            for figure in self.figures.values_mut() {
                let screens = figure.rules[usize::from(shown.classic)].clone();
                figure.stale |= figure.screens != screens;
                figure.screens = screens;
            }
        }
        let edge_color = project.settings.edge_color.map(|c| f32::from(c) / 255.0);
        for model in &project.models {
            let (Some(figure), Some(pose)) = (self.figures.get_mut(&model.id), stage.pose(model.id)) else { continue };
            if !model.now.show.visible {
                continue;
            }
            figure.pose(model, pose);
            let look = Look {
                morphs: pose.morph_weights.clone(),
                edge: model.edge_width,
                edge_color,
                opacity: if shown.ghost { 0.5 } else { 1.0 },
                bare: shown.bare(),
                self_shadow: model.self_shadow,
            };
            figure.paint(device, queue, renderer, look, Some(pose));
            figure.wire(device, renderer, shown.wire(renderer) == Some(Wire::Black));
        }
        for accessory in &project.accessories {
            let Some(figure) = self.figures.get_mut(&accessory.id) else { continue };
            figure.stand(stage.accessory(&accessory.now));
            let look = Look {
                morphs: Vec::new(),
                edge: 0.0,
                edge_color,
                opacity: accessory.now.opacity,
                bare: false,
                self_shadow: accessory.now.shadow,
            };
            figure.paint(device, queue, renderer, look, None);
            figure.wire(device, renderer, shown.wire(renderer) == Some(Wire::Black));
        }
    }

    /// Габариты всего видимого.
    pub fn bounds(&self, project: &Project) -> Option<(Vec3, Vec3)> {
        let models = project.models.iter().filter(|m| m.now.show.visible).map(|m| m.id);
        let all = models.chain(project.accessories.iter().filter(|a| a.now.visible).map(|a| a.id));
        let boxes = all.filter_map(|id| self.figures.get(&id)).map(|f| f.bounds);
        boxes.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }

    pub fn model_bounds(&self, id: Id) -> Option<(Vec3, Vec3)> {
        self.figures.get(&id).map(|f| f.bounds)
    }

    pub(crate) fn figure(&self, id: Id) -> Option<Seen<'_>> {
        self.figures.get(&id).map(|f| Seen {
            asset: &f.asset,
            rest: &f.rest,
            posed: if f.posed.is_empty() { &f.rest } else { &f.posed },
            vertices: f.vertices,
            paint: f.paint,
            materials: &f.painted,
            screens: &f.screens,
        })
    }

    pub(crate) fn light(project: &Project, shown: Shown, lens: &Lens) -> Light {
        let settings = &project.settings;
        let light = &project.light_now;
        let ground = if settings.ground_shadow_clear { 0.65 } else { 1.0 };
        let tint = (light.color * settings.ground_shadow_brightness).clamp(Vec3::ZERO, Vec3::ONE);
        let shadow = project.shadow_now;
        Light {
            background: if settings.black_background { [0.0; 3] } else { [1.0; 3] },
            color: (light.color * (256.0 / 255.0)).into(),
            ground: (settings.ground_shadow && shown.finish).then_some([tint.x, tint.y, tint.z, ground]),
            sun: (settings.self_shadow && shadow.mode > 0 && shown.finish)
                .then(|| Sun::mmd(light.direction, lens, shadow.mode, shadow.distance)),
        }
    }

    /// Нарисовать кадр. `whole` — кадр, который уже нарисовал движок эффектов.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &Renderer,
        encoder: &mut wgpu::CommandEncoder,
        target: &RenderTarget,
        project: &Project,
        lens: Lens,
        shown: Shown,
        backs: &Backs,
        whole: Option<&Picture>,
    ) {
        let settings = &project.settings;
        let seen = match settings.capture {
            1 | 2 => self.screen.as_ref().map(|s| s.1.clone()),
            3 => backs.film_view().cloned(),
            _ => None,
        };
        for figure in self.figures.values_mut() {
            // Кадр с эффектами рисует не этот отрисовщик, и вершины ему не нужны.
            if whole.is_none() && std::mem::take(&mut figure.fresh) {
                renderer.write_vertices(queue, &figure.gpu, &figure.posed);
            }
            figure.reflect(device, renderer, seen.as_ref());
        }
        let backcloths = &backs.cloths(settings, [target.width as f32, target.height as f32])[..];
        if self.grid.as_ref().is_none_or(|(classic, _)| *classic != shown.classic) {
            self.grid = Some((shown.classic, renderer.line_set(device, &grid(shown.classic))));
        }
        let grid: Vec<&LineSet> = self.grid.iter().filter(|_| shown.axes).map(|(_, lines)| lines).collect();
        let visible = |m: &&Model| m.now.show.visible && !shown.hidden;
        let actor = |id: Id, additive, ground_shadow, cast_shadow| {
            self.figures.get(&id).map(|f| Actor { model: &f.gpu, additive, ground_shadow, cast_shadow })
        };
        // Галочка «тень» у аксессуара — это и тень на земле, и собственная: и бросать, и принимать.
        let place = |a: &Accessory| actor(a.id, a.additive, a.now.shadow, a.now.shadow);
        let on = |a: &&Accessory| a.now.visible;
        // Столько первых аксессуаров рисуется до моделей.
        let split = settings.accessories_after.min(project.accessories.len());
        let before: Vec<Actor> = project.accessories[..split].iter().filter(on).filter_map(place).collect();
        let on_ground = settings.ground_shadow && !shown.bare();
        let models: Vec<Actor> = project.models.iter().filter(visible).filter_map(|m| actor(m.id, m.additive, on_ground, true)).collect();
        let after: Vec<Actor> = project.accessories[split..].iter().filter(on).filter_map(place).collect();

        let light = Self::light(project, shown, &lens);
        let full = whole.map(|picture| [Backcloth { picture, at: [0.0; 2], size: [target.width as f32, target.height as f32] }]);
        let ready = full.is_some();
        let frame = StageFrame {
            lens,
            background: light.background,
            transparent: shown.transparent,
            backcloths: full.as_ref().map_or(backcloths, |f| f),
            lines: if ready { &[] } else { &grid },
            before: if ready { &[] } else { &before },
            models: if ready { &[] } else { &models },
            after: if ready { &[] } else { &after },
            light_direction: project.light_now.direction,
            light_color: light.color,
            ground_shadow: light.ground.filter(|_| !ready),
            sun: light.sun.filter(|_| !ready),
            edges: shown.finish,
            wireframe: shown.wire(renderer),
        };
        renderer.render_stage(queue, encoder, target, &frame);
        if shown.map && frame.sun.is_some() {
            renderer.show_shadow_map(device, encoder, target);
        }
        if matches!(settings.capture, 1 | 2) && self.has_screens() {
            self.keep_screen(device, encoder, target, settings.capture == 2);
        }
    }

    /// Есть ли в сцене текстуры `screen.bmp`.
    pub fn has_screens(&self) -> bool {
        self.figures.values().any(|f| !f.screens.is_empty())
    }

    /// Запомнить нарисованное: в следующем кадре оно будет на текстурах `screen.bmp`.
    fn keep_screen(&mut self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, target: &RenderTarget, narrow: bool) {
        let width = if narrow { (target.height * 4 / 3).clamp(1, target.width) } else { target.width };
        let size = wgpu::Extent3d { width, height: target.height, depth_or_array_layers: 1 };
        if self.screen.as_ref().is_none_or(|(t, _)| t.size() != size) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("прошлый кадр"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: target.color.format(),
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.screen = Some((texture, view));
        }
        let Some((texture, _)) = &self.screen else { return };
        let mut from = target.color.as_image_copy();
        from.origin.x = (target.width - width) / 2;
        encoder.copy_texture_to_texture(from, texture.as_image_copy(), size);
    }
}

fn is_screen(pmx: &mmd_format::pmx::Pmx, key: Option<TextureKey>) -> bool {
    let Some(TextureKey::File(i)) = key else { return false };
    let name = pmx.textures.get(i).and_then(|t| t.rsplit(['/', '\\']).next());
    name.is_some_and(|n| n.eq_ignore_ascii_case("screen.bmp"))
}

impl Figure {
    fn pose(&mut self, model: &Model, pose: &Pose) {
        let mut vertices = std::mem::take(&mut self.posed);
        let rest = &self.rest;
        deform_into(&model.asset.pmx, pose, &mut vertices, |i, d| MeshVertex {
            position: d.position,
            normal: d.normal,
            uv: d.uv,
            uv1: d.uv1,
            edge_scale: rest.get(i).map_or(0.0, |r| r.edge_scale),
        });
        self.place(vertices);
        self.vertices += 1;
    }

    fn stand(&mut self, place: Mat4) {
        let turn = place.inverse().transpose();
        let vertices: Vec<MeshVertex> = self
            .rest
            .iter()
            .map(|v| MeshVertex {
                position: place.transform_point3(v.position.into()).into(),
                normal: turn.transform_vector3(v.normal.into()).normalize_or_zero().into(),
                ..*v
            })
            .collect();
        self.place(vertices);
    }

    fn place(&mut self, vertices: Vec<MeshVertex>) {
        let points = vertices.par_iter().with_min_len(PIECE).map(|v| Vec3::from(v.position)).filter(|p| p.is_finite());
        self.bounds = points.map(|p| (p, p)).reduce_with(|(a, b), (c, d)| (a.min(c), b.max(d))).unwrap_or(self.bounds);
        (self.posed, self.fresh) = (vertices, true);
    }

    fn paint(&mut self, _device: &wgpu::Device, queue: &wgpu::Queue, renderer: &Renderer, look: Look, pose: Option<&Pose>) {
        if self.written.as_ref() == Some(&look) {
            return;
        }
        let mut materials = self.plain.clone();
        if let Some(pose) = pose {
            for (desc, (material, tints)) in materials.iter_mut().zip(morphed_materials(&self.asset.pmx, pose)) {
                desc.diffuse = material.diffuse;
                desc.specular = material.specular;
                desc.specular_power = material.specular_power;
                desc.ambient = material.ambient;
                desc.edge_color = material.edge_color;
                desc.edge_size = material.edge_size;
                let ([a, b], [c, d], [e, f]) = (tints.texture, tints.sphere, tints.toon);
                desc.tints = [a, b, c, d, e, f];
            }
        }
        for desc in &mut materials {
            desc.diffuse[3] = if look.bare { look.opacity } else { desc.diffuse[3] * look.opacity };
            // Моделям с нулевой толщиной контура MMD его не рисует вовсе.
            desc.edge &= look.edge > 0.0 && !look.bare;
            desc.edge_size *= look.edge;
            desc.edge_color[3] *= look.opacity;
            // Цвет контура из меню прибавляется к цвету материала: у чёрного он его и задаёт.
            for (own, add) in desc.edge_color.iter_mut().zip(look.edge_color) {
                *own = (*own + add).min(1.0);
            }
            desc.shaded = look.self_shadow;
        }
        renderer.write_material_colors(queue, &self.gpu, &materials);
        self.written = Some(look);
        self.painted = materials;
        self.paint += 1;
    }

    /// Показать на текстурах `screen.bmp` эту картинку, а без неё — сам файл.
    fn reflect(&mut self, device: &wgpu::Device, renderer: &Renderer, view: Option<&wgpu::TextureView>) {
        if !std::mem::take(&mut self.stale) && (self.screens.is_empty() || self.seen.as_ref() == view) {
            return;
        }
        let mut materials = self.painted.clone();
        if view.is_some() {
            self.screens.iter().for_each(|i| materials[*i].texture = Some(TextureKey::Given(0)));
        }
        renderer.give_view(&mut self.gpu, 0, view.cloned());
        renderer.set_materials(device, &mut self.gpu, &materials);
        self.seen = view.cloned();
    }

    fn wire(&mut self, device: &wgpu::Device, renderer: &Renderer, wanted: bool) {
        if wanted && !self.wired {
            let mut edges: Vec<[u32; 2]> = self
                .asset
                .pmx
                .faces
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|&[a, b, c]| [[a, b], [b, c], [c, a]])
                .map(|[a, b]| [a.min(b), a.max(b)])
                .collect();
            edges.sort_unstable();
            edges.dedup();
            renderer.set_wire(device, &mut self.gpu, &edges);
        }
        self.wired |= wanted;
    }
}

/// Объектив по камере сцены.
pub fn lens(stage: &Stage, project: &Project, aspect: f32) -> Lens {
    let camera = &project.camera_now;
    Lens::new(stage.camera_target(project), stage.camera_turn(project), -camera.distance, camera.fov, camera.flat, aspect)
}

/// Сетка MMD: серые линии через 5 единиц, ось X красная, Y зелёная, Z синяя. В прежнем виде, как там,
/// всё чуть приподнято над полом, а оси длиннее сетки.
pub(crate) fn grid(classic: bool) -> Vec<LineVertex> {
    let (y, long, grey) = if classic { (0.1, 65.0, [180.0 / 255.0; 3]) } else { (0.0, 50.0, [0.72; 3]) };
    let mut lines = Vec::new();
    let mut line = |a: [f32; 3], b: [f32; 3], [r, g, b_]: [f32; 3]| {
        for position in [a, b] {
            lines.push(LineVertex { position, color: [r, g, b_, 1.0] });
        }
    };
    for i in -10..=10 {
        let p = i as f32 * 5.0;
        // Там, где идут оси, серой линии нет.
        let (from, to) = if i == 0 { (-50.0, 0.0) } else { (-50.0, 50.0) };
        line([from, y, p], [to, y, p], grey);
        line([p, y, if i == 0 { 0.0 } else { from }], [p, y, 50.0], grey);
    }
    let centre = [0.0, y, 0.0];
    line(centre, [long, y, 0.0], [1.0, 0.0, 0.0]);
    line(centre, [0.0, long, 0.0], [0.0, 1.0, 0.0]);
    line(centre, [0.0, y, -long], [0.0, 0.0, 1.0]);
    lines
}

#[cfg(test)]
mod grid_tests {
    #[test]
    fn the_legacy_axes_are_longer_than_the_grid() {
        let far = |classic| super::grid(classic).iter().flat_map(|v| v.position).fold(0.0_f32, |far, v| far.max(v.abs()));
        assert_eq!((far(true), far(false)), (65.0, 50.0));
        let low = |classic| super::grid(classic).iter().map(|v| v.position[1]).fold(f32::MAX, f32::min);
        assert_eq!((low(true), low(false)), (0.1, 0.0));
    }
}
