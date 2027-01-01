//! Режим «Расширенного редактирования» прежнего вида: объекты ставят щелчками
//! в 3D-виде, сразу тянут на место и связывают друг с другом.

use pmx_doc::ops::bone_kind::{BoneKind, set_kind};
use pmx_doc::ops::{List, mesh};
use pmx_render::glam::{Vec2, Vec3};

use super::select::SelectTool;
use super::*;

/// Что делает щелчок.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Work {
    VertexFace,
    Vertex,
    Face,
    BoneSeries,
    Bone,
    BoneRelation,
    BoneType,
    BodyChain,
    Body,
    BodyToBone,
    BodyMode,
    BodyShape,
    BodyGroup,
    Joint,
    JointToBodies,
}

/// Вершины, кости, тела, соединения — номера кнопок вида объектов.
const VERTICES: usize = 0;
const BONES: usize = 2;
const BODIES: usize = 3;
const JOINTS: usize = 4;

impl Work {
    pub(super) const KINDS: [BoneKind; 10] = [
        BoneKind::Rotate,
        BoneKind::RotateMove,
        BoneKind::Ik,
        // Неизвестный вид ведёт себя как обычный поворот.
        BoneKind::Rotate,
        BoneKind::IkLink,
        BoneKind::RotateEffect,
        BoneKind::IkTarget,
        BoneKind::Hidden,
        BoneKind::Twist,
        BoneKind::RotateRatio,
    ];

    /// Какие объекты при этом выбирает мышь.
    fn kinds(self) -> [bool; 5] {
        let of = |kinds: &[usize]| std::array::from_fn(|k| kinds.contains(&k));
        match self {
            Self::VertexFace | Self::Vertex | Self::Face => of(&[VERTICES]),
            Self::BoneSeries | Self::Bone | Self::BoneRelation | Self::BoneType => of(&[BONES]),
            Self::BodyChain | Self::JointToBodies => of(&[BODIES, JOINTS]),
            Self::BodyToBone => of(&[BONES, BODIES]),
            Self::Body | Self::BodyMode | Self::BodyShape | Self::BodyGroup => of(&[BODIES]),
            Self::Joint => of(&[JOINTS]),
        }
    }

    /// Показывать ли каркасы тел.
    fn frames(self) -> bool {
        matches!(self, Self::BodyChain | Self::Body | Self::BodyMode)
    }
}

/// Каким был вид до начала работы.
struct Before {
    tool: SelectTool,
    kinds: [bool; 5],
    /// К чему вернутся грани, когда уйдут с их инструмента.
    faces: [bool; 2],
    handle: bool,
    points: bool,
    marks: bool,
    frames: bool,
    solids: bool,
}

/// Родитель, конец и признаки кости до того, как её связали.
type Links = (i32, i32, pmx::BoneFlags);

pub(super) struct Builder {
    pub on: bool,
    pub work: Work,
    /// Точка, через которую проходит плоскость курсора; сама она повёрнута к зрителю.
    pub origin: Vec3,
    pub cursor: Option<Vec3>,
    /// Углы начатой грани.
    pub vertices: Vec<usize>,
    /// Построенная цепочка и кости, какими они были до неё.
    pub bones: Vec<usize>,
    links: Vec<Links>,
    pub bodies: Vec<usize>,
    /// Что тянут или меняют.
    edit: Option<usize>,
    held: bool,
    /// Взято готовое: за мышью оно не едет.
    still: bool,
    pub strip: bool,
    pub material: usize,
    pub bone_kind: usize,
    /// Тип, форма и группа тела.
    pub body: [usize; 3],
    pub size: [f32; 3],
    /// Кость под мышью.
    pub bone: Option<usize>,
    /// Этот щелчок модель уже менял: дальнейшее дописывается в тот же шаг истории.
    edited: bool,
    before: Option<Before>,
}

impl Default for Builder {
    fn default() -> Self {
        Self {
            on: false,
            work: Work::VertexFace,
            origin: Vec3::ZERO,
            cursor: None,
            vertices: Vec::new(),
            bones: Vec::new(),
            links: Vec::new(),
            bodies: Vec::new(),
            edit: None,
            held: false,
            still: false,
            strip: true,
            material: 0,
            bone_kind: 0,
            body: [0; 3],
            size: [1.0; 3],
            bone: None,
            edited: false,
            before: None,
        }
    }
}

impl Builder {
    /// Бросить начатое.
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.bones.clear();
        self.links.clear();
        self.bodies.clear();
        (self.edit, self.held) = (None, false);
    }

    /// Бросает ли начатое Alt с правой кнопкой, пока ничего не тянут.
    fn drops(&self) -> bool {
        match self.work {
            Work::VertexFace | Work::Face | Work::BodyChain | Work::JointToBodies => true,
            Work::BodyToBone => !self.bodies.is_empty(),
            _ => false,
        }
    }

    /// Поставить курсор под мышь, которая в точке `at` вида.
    pub fn follow(&mut self, view: &PickView, at: Vec2) {
        let (origin, direction) = view.ray(at);
        let forward = view.forward();
        let depth = (self.origin - origin).dot(forward) / direction.dot(forward);
        self.cursor = Some(origin + direction * depth).filter(|p| p.is_finite());
    }

    /// Номера, которых в модели больше нет, — от отменённых шагов.
    fn trim(&mut self, p: &pmx::Pmx) {
        if self.vertices.iter().any(|v| *v >= p.vertices.len())
            || self.bones.iter().any(|b| *b >= p.bones.len())
            || self.bodies.iter().any(|b| *b >= p.rigid_bodies.len())
        {
            self.clear();
        }
        let len = match self.work {
            Work::VertexFace | Work::Vertex | Work::Face => p.vertices.len(),
            Work::BoneSeries | Work::Bone | Work::BoneRelation | Work::BoneType => p.bones.len(),
            Work::Joint | Work::JointToBodies => p.joints.len(),
            _ => p.rigid_bodies.len(),
        };
        self.edit = self.edit.filter(|e| *e < len);
    }
}

/// Вернуть кости прежние связи. Поставленная уже во время работы ни с чем связана не была.
fn unlink(p: &mut pmx::Pmx, index: usize, links: &[Links], parent_too: bool) {
    let Some(bone) = p.bones.get_mut(index) else { return };
    let (parent, tail, flags) = links.get(index).copied().unwrap_or((pmx::NONE, pmx::NONE, bone.flags));
    (bone.tail_bone, bone.flags) = (tail, flags);
    if parent_too {
        bone.parent = parent;
    }
}

pub(super) use pmx_doc::ops::classic::fresh;

fn choose(model: &mut OpenModel, kind: usize, found: impl IntoIterator<Item = usize>) {
    match kind {
        VERTICES => model.select_vertices(found, SelectMode::Replace),
        BONES => model.selection.bone.set_many(found.into_iter().collect::<Vec<_>>(), None),
        BODIES => model.selection.body.set_many(found.into_iter().collect::<Vec<_>>(), None),
        _ => model.selection.joint.set_many(found.into_iter().collect::<Vec<_>>(), None),
    }
}

impl App {
    /// «Пуск»: включить режим или вернуть вид, каким он был.
    pub(super) fn switch_builder(&mut self, on: bool) {
        if self.builder.on == on {
            return;
        }
        self.builder.on = on;
        self.builder.clear();
        if on {
            self.stop_knife();
            if self.vertex_tools.brush {
                self.switch_weigher(false);
            }
            self.old.handle.at = None;
            self.builder.before = Some(Before {
                tool: self.view.tool,
                kinds: self.view.kinds,
                faces: self.view.faces_before,
                handle: self.view.gizmo,
                points: self.settings.show().points,
                marks: *self.kind_shown(VERTICES),
                frames: self.show_bodies,
                solids: *self.kind_shown(BODIES),
            });
            self.set_old_tool(SelectTool::Point);
            self.view.gizmo = false;
            self.apply_work();
        } else if let Some(before) = self.builder.before.take() {
            self.set_old_tool(before.tool);
            self.view.faces_before = before.faces;
            for (at, on) in before.kinds.into_iter().enumerate() {
                self.set_old_kind(at, on);
            }
            self.settings.show_mut().points = before.points;
            *self.kind_shown(VERTICES) = before.marks;
            *self.kind_shown(BODIES) = before.solids;
            self.show_bodies = before.frames;
            self.view.gizmo = before.handle;
        }
        self.drop_choice();
    }

    /// Снять выбор со всего.
    fn drop_choice(&mut self) {
        if let Some(model) = &mut self.model {
            (VERTICES..=JOINTS).filter(|k| *k != 1).for_each(|kind| choose(model, kind, []));
        }
    }

    pub(super) fn set_work(&mut self, work: Work) {
        if self.builder.work == work {
            return;
        }
        self.builder.work = work;
        self.builder.clear();
        if self.builder.on {
            self.apply_work();
            self.drop_choice();
        }
    }

    /// Показать и дать выбирать только то, с чем сейчас работают.
    fn apply_work(&mut self) {
        let work = self.builder.work;
        for (at, on) in work.kinds().into_iter().enumerate() {
            self.set_old_kind(at, on);
        }
        // С вершинами показываются все вершины, а не только выбранные.
        self.settings.show_mut().points = work.kinds()[VERTICES];
        *self.kind_shown(VERTICES) = work.kinds()[VERTICES];
        *self.kind_shown(BODIES) = work.kinds()[BODIES] || work == Work::Joint;
        self.show_bodies = work.frames();
    }

    /// Мышь в 3D-виде, пока режим включён. `press` — левую кнопку нажали в этом виде,
    /// `down` — держат, `right` — нажали правую.
    pub(super) fn build_mouse(&mut self, ui: &egui::Ui, view: &PickView, at: Vec2, over: bool, (press, down, right): (bool, bool, bool)) {
        if over || self.builder.held {
            self.builder.follow(view, at);
        }
        if let Some(model) = &self.model {
            self.builder.trim(model.doc.pmx());
        }
        let alt = ui.input(|i| i.modifiers.alt);
        if right && (self.builder.held || (alt && over && self.builder.drops())) {
            self.builder.clear();
            self.drop_choice();
        } else if self.builder.held && !down {
            self.finish_work();
            self.builder.held = false;
        } else if self.builder.held {
            self.move_work();
        } else if press {
            self.builder.edited = false;
            self.builder.held = true;
            self.start_work(view, at);
        } else if over && !down {
            self.hover_work(view, at);
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }

    /// Правка одного щелчка: всё до отпускания кнопки — один шаг.
    fn build_edit(&mut self, sections: Sections, edit: impl FnOnce(&mut pmx::Pmx)) {
        let Some(model) = &mut self.model else { return };
        if self.builder.edited {
            model.doc.extend("Расширенное редактирование", sections, edit);
        } else {
            let before = model.doc.revision();
            model.doc.edit("Расширенное редактирование", sections, edit);
            self.builder.edited = before != model.doc.revision();
        }
        model.reconcile();
    }

    fn choose_built(&mut self, kind: usize, found: impl IntoIterator<Item = usize>) {
        if let Some(model) = &mut self.model {
            choose(model, kind, found);
        }
    }

    /// То, что под мышью, выделено; вместе с ним — уже взятое.
    fn hover_work(&mut self, view: &PickView, at: Vec2) {
        let b = &self.builder;
        let (kind, mut taken) = match b.work {
            Work::VertexFace | Work::Vertex | Work::Face => (VERTICES, b.vertices.clone()),
            Work::BoneSeries | Work::BoneRelation => (BONES, b.bones.clone()),
            Work::Bone | Work::BoneType => (BONES, Vec::new()),
            Work::BodyChain => (BODIES, b.bodies.last().copied().into_iter().collect()),
            Work::Body | Work::BodyMode | Work::BodyShape | Work::BodyGroup => (BODIES, Vec::new()),
            Work::BodyToBone if b.bodies.is_empty() => (BODIES, Vec::new()),
            Work::BodyToBone => (BONES, Vec::new()),
            Work::Joint => (JOINTS, Vec::new()),
            Work::JointToBodies if b.edit.is_none() => (JOINTS, Vec::new()),
            Work::JointToBodies => (BODIES, b.bodies.clone()),
        };
        let found = self.old_under(kind, view, at);
        if kind == BONES {
            self.builder.bone = found;
        }
        taken.extend(found.filter(|f| !taken.contains(f)));
        let Some(model) = &self.model else { return };
        let mut now = match kind {
            VERTICES => model.selected_vertices(),
            BONES => model.selection.bone.all(),
            BODIES => model.selection.body.all(),
            _ => model.selection.joint.all(),
        };
        now.sort_unstable();
        taken.sort_unstable();
        // Одно и то же не выбирают каждый кадр: от этого перерисовывались бы списки.
        if now != taken {
            self.choose_built(kind, taken);
        }
    }

    fn start_work(&mut self, view: &PickView, at: Vec2) {
        let work = self.builder.work;
        let Some(place) = self.builder.cursor else { return };
        self.builder.still = false;
        let under = |a: &Self, kind| a.old_under(kind, view, at);
        match work {
            Work::VertexFace | Work::Vertex => match under(self, VERTICES) {
                None => self.add_vertex(place),
                Some(found) => {
                    self.builder.edit = (work == Work::VertexFace).then_some(found);
                    self.builder.still = true;
                }
            },
            Work::Face => {
                if let Some(found) = under(self, VERTICES) {
                    self.add_corner(found);
                }
                self.choose_built(VERTICES, self.builder.vertices.clone());
            }
            Work::BoneSeries | Work::Bone => match under(self, BONES) {
                None => {
                    self.add_bone(place);
                    if let Some(made) = self.builder.edit.filter(|_| work == Work::BoneSeries) {
                        self.link_bone(made);
                    }
                }
                Some(found) => {
                    (self.builder.edit, self.builder.still) = (None, true);
                    if work == Work::BoneSeries {
                        self.link_bone(found);
                    }
                }
            },
            Work::BoneRelation => {
                if let Some(found) = under(self, BONES) {
                    self.link_bone(found);
                }
            }
            Work::BoneType => {
                if let Some(found) = under(self, BONES) {
                    let kind = Work::KINDS[self.builder.bone_kind];
                    self.build_edit(Sections::BONES, |p| set_kind(p, &[found], kind, 0));
                    self.choose_built(BONES, [found]);
                }
            }
            Work::BodyChain => match under(self, BODIES) {
                None => {
                    self.add_body(place, true);
                    self.builder.bodies.extend(self.builder.edit);
                }
                Some(found) => {
                    (self.builder.edit, self.builder.still) = (None, true);
                    if self.builder.bodies.is_empty() {
                        self.builder.bodies.push(found);
                    }
                }
            },
            Work::Body => match under(self, BODIES) {
                None => self.add_body(place, false),
                Some(_) => self.builder.edit = None,
            },
            Work::BodyToBone => match self.builder.bodies.first().copied() {
                None => self.builder.bodies.extend(under(self, BODIES)),
                Some(body) => {
                    if let Some(bone) = under(self, BONES) {
                        self.build_edit(Sections::BODIES, |p| p.rigid_bodies[body].bone = bone as i32);
                        self.builder.bodies.clear();
                        self.drop_choice();
                    }
                }
            },
            Work::BodyMode | Work::BodyShape | Work::BodyGroup => {
                if let Some(found) = under(self, BODIES) {
                    let body = self.builder.body;
                    self.build_edit(Sections::BODIES, |p| change_body(&mut p.rigid_bodies[found], work, body));
                    self.choose_built(BODIES, [found]);
                }
            }
            Work::Joint => match under(self, JOINTS) {
                None => self.add_joint(place, [pmx::NONE; 2]),
                Some(_) => self.builder.edit = None,
            },
            Work::JointToBodies => match self.builder.edit {
                None => self.builder.edit = under(self, JOINTS),
                Some(joint) => {
                    let found = under(self, BODIES).filter(|b| !self.builder.bodies.contains(b));
                    self.builder.bodies.extend(found);
                    if let [a, b] = self.builder.bodies[..] {
                        self.build_edit(Sections::JOINTS, |p| {
                            (p.joints[joint].body_a, p.joints[joint].body_b) = (a as i32, b as i32);
                        });
                        self.builder.clear();
                        self.builder.held = true;
                        self.drop_choice();
                    }
                }
            },
        }
    }

    /// Поставленное едет за мышью, пока не отпустили кнопку.
    fn move_work(&mut self) {
        let (work, still) = (self.builder.work, self.builder.still);
        let (Some(i), Some(place)) = (self.builder.edit.filter(|_| !still), self.builder.cursor) else { return };
        let place: [f32; 3] = place.into();
        let Some(p) = self.document().map(|d| d.pmx()) else { return };
        let (now, sections) = match work {
            Work::VertexFace | Work::Vertex => (p.vertices[i].position, Sections::VERTICES),
            Work::BoneSeries | Work::Bone => (p.bones[i].position, Sections::BONES),
            Work::BodyChain | Work::Body => (p.rigid_bodies[i].position, Sections::BODIES),
            Work::Joint => (p.joints[i].position, Sections::JOINTS),
            _ => return,
        };
        if now == place {
            return;
        }
        // Тянут поставленное этим же щелчком, так что раздел в шаге уже сохранён.
        let Some(model) = &mut self.model else { return };
        model.doc.amend("Расширенное редактирование", sections, |p| match work {
            Work::VertexFace | Work::Vertex => p.vertices[i].position = place,
            Work::BoneSeries | Work::Bone => p.bones[i].position = place,
            Work::Joint => p.joints[i].position = place,
            _ => p.rigid_bodies[i].position = place,
        });
    }

    fn finish_work(&mut self) {
        match self.builder.work {
            Work::VertexFace => {
                if let Some(corner) = self.builder.edit.take() {
                    self.add_corner(corner);
                    self.choose_built(VERTICES, self.builder.vertices.clone());
                }
            }
            Work::BodyChain => {
                // Новое тело соединяется с предыдущим. Щелчок по готовому PMX Editor по ошибке соединял ещё раз.
                let made = self.builder.edit.take().is_some();
                if let (true, [.., a, b]) = (made, &self.builder.bodies[..]) {
                    let (a, b) = (*a, *b);
                    let of = |p: &pmx::Pmx, i: usize| Vec3::from(p.rigid_bodies[i].position);
                    let Some(middle) = self.document().map(|d| (of(d.pmx(), a) + of(d.pmx(), b)) * 0.5) else { return };
                    self.add_joint(middle, [a as i32, b as i32]);
                    self.builder.edit = None;
                }
            }
            Work::JointToBodies => {}
            _ => self.builder.edit = None,
        }
    }

    // ───────────────────────────── новые объекты ─────────────────────────────

    fn add_vertex(&mut self, place: Vec3) {
        let made = self.document().map_or(0, |d| d.pmx().vertices.len());
        // Скрытое остаётся скрытым.
        if let Some(model) = &mut self.model {
            model.masked.push(false);
            model.mask_version += 1;
        }
        self.build_edit(mesh::SECTIONS, |p| {
            p.vertices.push(pmx::Vertex { position: place.into(), normal: [0.0, 1.0, 0.0], ..pmx::Vertex::default() });
        });
        self.show_built();
        self.builder.edit = Some(made);
        self.choose_built(VERTICES, [made]);
    }

    /// Ещё один угол; третий делает грань.
    fn add_corner(&mut self, corner: usize) {
        if self.builder.vertices.contains(&corner) {
            return;
        }
        self.builder.vertices.push(corner);
        let materials = self.document().map_or(0, |d| d.pmx().materials.len());
        let [a, b, c] = self.builder.vertices[..] else { return };
        if materials == 0 {
            // Класть грань некуда.
            self.builder.vertices.pop();
            return;
        }
        let material = self.builder.material.min(materials - 1);
        self.build_edit(mesh::SECTIONS, |p| {
            let [x, y, z] = [a, b, c].map(|v| Vec3::from(p.vertices[v].position));
            let normal = (y - x).cross(z - x).normalize_or_zero();
            [a, b, c].into_iter().for_each(|v| p.vertices[v].normal = normal.into());
            pmx_doc::ops::shape::add_triangle(p, Some(material), [a, b, c].map(|v| v as u32));
        });
        if self.builder.strip {
            self.builder.vertices.remove(1);
        } else {
            self.builder.vertices.clear();
        }
    }

    fn add_bone(&mut self, place: Vec3) {
        let made = self.document().map_or(0, |d| d.pmx().bones.len());
        let kind = Work::KINDS[self.builder.bone_kind];
        self.build_edit(Sections::BONES | Sections::FRAMES, |p| {
            let name = fresh(t!("Новая кость"), p.bones.iter().map(|b| b.name.as_str()));
            p.bones.push(pmx::Bone { name, position: place.into(), parent: pmx::NONE, ..pmx::Bone::default() });
            set_kind(p, &[made], kind, 0);
        });
        self.builder.edit = Some(made);
        self.choose_built(BONES, [made]);
    }

    /// Следующая кость цепочки: прежняя показывает на неё и становится её родителем.
    fn link_bone(&mut self, bone: usize) {
        let Some(p) = self.document().map(|d| d.pmx()) else { return };
        if self.builder.bones.is_empty() {
            self.builder.links = p.bones.iter().map(|b| (b.parent, b.tail_bone, b.flags)).collect();
        }
        if self.builder.bones.last() == Some(&bone) {
            return;
        }
        let last = self.builder.bones.last().copied();
        self.builder.bones.push(bone);
        if let Some(last) = last {
            self.build_edit(Sections::BONES | Sections::FRAMES, |p| {
                p.bones[last].flags.set(pmx::BoneFlags::TAIL_IS_BONE, true);
                p.bones[last].tail_bone = bone as i32;
                p.bones[bone].parent = last as i32;
            });
        }
        self.choose_built(BONES, self.builder.bones.clone());
    }

    /// «Сброс» и «Удал.»: вернуть связи всей цепочки или её последней кости.
    pub(super) fn undo_series(&mut self, whole: bool) {
        let (bones, links) = (self.builder.bones.clone(), self.builder.links.clone());
        let Some(last) = bones.last().copied() else { return };
        self.builder.edited = false;
        self.build_edit(Sections::BONES, |p| {
            if whole {
                bones.iter().for_each(|b| unlink(p, *b, &links, true));
                return;
            }
            unlink(p, last, &links, true);
            if let [.., before, _] = bones[..] {
                unlink(p, before, &links, false);
            }
        });
        if whole {
            self.builder.bones.clear();
        } else {
            self.builder.bones.pop();
        }
    }

    fn add_body(&mut self, place: Vec3, moving: bool) {
        let made = self.document().map_or(0, |d| d.pmx().rigid_bodies.len());
        let (mut look, size) = (self.builder.body, self.builder.size);
        if moving && look[0] == 0 {
            look[0] = 1;
        }
        self.build_edit(Sections::BODIES | Sections::JOINTS, |p| {
            let name = fresh(t!("Новый каркас"), p.rigid_bodies.iter().map(|b| b.name.as_str()));
            let mut body = pmx::RigidBody { name, bone: pmx::NONE, position: place.into(), size, ..pmx::RigidBody::default() };
            [Work::BodyMode, Work::BodyShape, Work::BodyGroup].into_iter().for_each(|what| change_body(&mut body, what, look));
            p.rigid_bodies.push(body);
        });
        self.builder.edit = Some(made);
        self.choose_built(BODIES, [made]);
    }

    fn add_joint(&mut self, place: Vec3, [body_a, body_b]: [i32; 2]) {
        let made = self.document().map_or(0, |d| d.pmx().joints.len());
        let sections = if body_a == pmx::NONE { Sections::JOINTS } else { Sections::BODIES | Sections::JOINTS };
        self.build_edit(sections, |p| {
            let name = fresh(t!("Новая привязка"), p.joints.iter().map(|j| j.name.as_str()));
            p.joints.push(pmx::Joint { name, position: place.into(), body_a, body_b, ..pmx::Joint::default() });
        });
        self.builder.edit = Some(made);
        self.choose_built(JOINTS, [made]);
    }

    /// Пункты меню окна: применить выбранное в нём ко всем выбранным костям или телам.
    pub(super) fn apply_built(&mut self, work: Work) {
        let (body, kind) = (self.builder.body, Work::KINDS[self.builder.bone_kind]);
        let list = if work == Work::BoneType { List::Bones } else { List::Bodies };
        let chosen = self.selected_all(list);
        if chosen.is_empty() {
            return;
        }
        if work == Work::BoneType {
            // В PMX Editor этот пункт не доделан: типы остаются прежними. Здесь он намеренно работает.
            self.edit("Тип кости", Sections::BONES, |p| set_kind(p, &chosen, kind, 0));
        } else {
            self.edit("Изменить тело", Sections::BODIES, |p| {
                chosen.iter().for_each(|i| change_body(&mut p.rigid_bodies[*i], work, body));
            });
        }
    }
}

fn change_body(target: &mut pmx::RigidBody, what: Work, [mode, shape, group]: [usize; 3]) {
    match what {
        Work::BodyMode => target.mode = [pmx::BodyMode::Static, pmx::BodyMode::Dynamic, pmx::BodyMode::DynamicWithBone][mode],
        Work::BodyShape => target.shape = [pmx::BodyShape::Sphere, pmx::BodyShape::Box, pmx::BodyShape::Capsule][shape],
        _ => target.group = group as u8,
    }
}
