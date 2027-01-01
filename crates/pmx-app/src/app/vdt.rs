//! Параметры отображения в файлах PMX Editor: `.vdt` 3D-окна, окна «Трансформации» и «Редактора морфа», `.vdw` проигрывателя.

use super::*;
use crate::settings::{Display, OldMode};

/// Папка таких файлов рядом с настройками; в ней файлы окна «Трансформации» и двух видов «Редактора морфа».
const FOLDER: &str = "ViewSetting";
pub(super) const TRANSFORM_FILE: &str = "_TransView.vdt";
pub(super) const SCULPT_FILES: [&str; 2] = ["_MorphEditL.vdt", "_MorphEditR.vdt"];
/// Стандартные параметры главного 3D-окна в папке самого PMX Editor.
const MAIN_FILE: &str = "_PmxView.vdt";
/// Стандартные «Параметры эффекта».
const EFFECT_FILE: &str = "fx.xml";

/// Сглаживание: в одну точку на пиксель, в две, в четыре и так далее.
const SAMPLINGS: [&str; 5] = ["None", "TwoSamples", "FourSamples", "EightSamples", "SixteenSamples"];

/// Режимы показа в том порядке, в котором их нумерует PMX Editor.
const MODES: [OldMode; 9] = [
    OldMode::Solid,
    OldMode::Flat,
    OldMode::Wire,
    OldMode::EdgeWire,
    OldMode::SolidWire,
    OldMode::Weight,
    OldMode::WeightType,
    OldMode::Uv,
    OldMode::Uva,
];

/// Цвет в файле — целое число ARGB.
pub(super) fn argb(color: [f32; 3]) -> i32 {
    veiled(color, 1.0)
}

fn veiled([r, g, b]: [f32; 3], alpha: f32) -> i32 {
    i32::from_be_bytes([alpha, r, g, b].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8))
}

pub(super) fn rgb(value: i32) -> [f32; 3] {
    let [_, r, g, b] = value.to_be_bytes();
    [r, g, b].map(|v| f32::from(v) / 255.0)
}

/// Как сглаживание названо в файле.
pub(super) fn sampling(show: &Display) -> String {
    SAMPLINGS[if show.old.smooth { show.old.samples.max(1).ilog2().min(4) as usize } else { 0 }].to_owned()
}

/// Записать строки файла в том виде, в каком их писал PMX Editor.
pub(super) fn written(rows: &[(&str, String)]) -> String {
    let head = "<?xml version=\"1.0\"?>\r\n<ViewSettingData xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\">\r\n";
    let body: String = rows.iter().map(|(name, value)| format!("  <{name}>{value}</{name}>\r\n")).collect();
    format!("{head}{body}</ViewSettingData>")
}

/// Прочитанный файл; чего в нём нет, то обычное.
pub(super) struct Tags<'t>(&'t str);

impl<'t> Tags<'t> {
    /// `None` — это не файл с параметрами.
    pub fn read(text: &'t str) -> Option<Self> {
        text.contains("<ViewSettingData").then_some(Self(text))
    }

    pub fn find(&self, name: &str) -> Option<&'t str> {
        let (open, close) = (format!("<{name}>"), format!("</{name}>"));
        let from = self.0.find(&open)? + open.len();
        Some(self.0[from..].split(&close).next()?.trim())
    }

    pub fn num(&self, name: &str, usual: f32) -> f32 {
        self.find(name).and_then(|v| v.parse().ok()).filter(|v: &f32| v.is_finite()).unwrap_or(usual)
    }

    pub fn whole(&self, name: &str, usual: i32) -> i32 {
        self.find(name).and_then(|v| v.parse().ok()).unwrap_or(usual)
    }

    pub fn flag(&self, name: &str, usual: bool) -> bool {
        self.find(name).map_or(usual, |v| v == "true" || v == "1")
    }

    /// Поставить сглаживание. Чего видеокарта не держит, то его не меняет.
    pub fn smooth(&self, show: &mut Display, known: &[u32]) {
        let power = self.find("MultiSamples").map_or(Some(2), |v| SAMPLINGS.iter().position(|name| *name == v));
        if let Some(samples) = power.map(|power| 1 << power).filter(|n| known.contains(n)) {
            show.old.smooth = samples > 1;
            show.old.samples = samples.max(2);
        }
    }
}

impl App {
    /// Дать дочернему окну свой файл параметров в папке данных `data` и поставить записанное в нём.
    pub(super) fn take_own_look(&mut self, data: Option<&Path>, file: &'static str) {
        self.look_file = data.map(|folder| folder.join(FOLDER).join(file));
        if let Some(text) = self.look_file.as_ref().and_then(|path| std::fs::read_to_string(path).ok()) {
            self.put_look(&text);
        }
    }

    /// «Сохранить» окна параметров: у дочерних окон свои файлы, у главного — настройки программы.
    pub(super) fn keep_look(&mut self) {
        match self.look_file.clone() {
            Some(path) => {
                let text = self.look_text();
                self.write_look(&path, &text);
            }
            None => {
                self.settings.old_show = Some(self.own_show());
                self.store_settings();
            }
        }
    }

    /// Файл, с которым PMX Editor открывает главное окно, если его положили в `_data/ViewSetting` рядом с программой.
    pub(super) fn shipped_look(&self) -> Option<String> {
        std::fs::read_to_string(form::kinds::beside(FOLDER)?.join(MAIN_FILE)).ok()
    }

    /// «Сохранить» окна «Параметры эффекта»: PMX Editor держит их в файле рядом с параметрами отображения.
    pub(super) fn keep_effect(&mut self) {
        let info = self.fx_info();
        let Some(folder) = &self.data_folder else {
            self.settings.old_effect = Some(info);
            return;
        };
        self.write_look(&folder.join(FOLDER).join(EFFECT_FILE), &info.to_xml());
        // В настройках программы они лежали раньше.
        if self.settings.old_effect.take().is_some() {
            self.store_settings();
        }
    }

    /// Эти стандартные параметры: сохранённые здесь, а иначе лежащие в `_data/ViewSetting` рядом с программой.
    pub(super) fn usual_effect(&self) -> Option<FxInfo> {
        let read = |folder: PathBuf| std::fs::read_to_string(folder.join(EFFECT_FILE)).ok();
        if let Some(text) = self.data_folder.as_ref().and_then(|folder| read(folder.join(FOLDER))) {
            return FxInfo::from_xml(&text);
        }
        self.settings.old_effect.clone().or_else(|| FxInfo::from_xml(&read(form::kinds::beside(FOLDER)?)?))
    }

    /// Папка файлов с параметрами отображения, если она уже есть.
    pub(super) fn look_folder(&self) -> Option<PathBuf> {
        let own = self.look_file.as_deref().and_then(Path::parent).map(Path::to_owned);
        own.or_else(|| Some(self.data_folder.as_ref()?.join(FOLDER))).filter(|folder| folder.is_dir())
    }

    pub(super) fn write_look(&mut self, path: &Path, text: &str) {
        let folder = path.parent().map_or(Ok(()), std::fs::create_dir_all);
        if let Err(e) = folder.and_then(|()| std::fs::write(path, text)) {
            self.error = Some(format!("{}: {e}", file_name(path)));
        }
    }

    /// Параметры отображения этого окна в виде файла `.vdt`.
    pub fn look_text(&self) -> String {
        let show = self.settings.show();
        let old = &show.old;
        let mode = MODES.iter().position(|mode| *mode == old.mode).unwrap_or(0);
        let [still, moving, both, chosen] = old.body_colors.map(argb);
        let [light, full] = old.weight_ends;
        written(&[
            ("BackColor", argb(show.background.unwrap_or([1.0; 3])).to_string()),
            ("AmbientColor", argb(old.ambient).to_string()),
            ("LightColor", argb(show.light_color).to_string()),
            ("LightDirX", show.light[0].to_string()),
            ("LightDirY", show.light[1].to_string()),
            ("LightDirZ", show.light[2].to_string()),
            ("ShowBone", self.show_bones.to_string()),
            ("ShowVertex", show.points.to_string()),
            ("ShowVertexS", show.marks.to_string()),
            ("ShowBoneUV", show.hidden_bones.to_string()),
            ("ShowFaceS", old.faces.to_string()),
            ("ShowNormal", show.normals.to_string()),
            ("ShowNormalS", old.chosen_normals.to_string()),
            ("ShowBody", self.show_bodies.to_string()),
            ("ShowSolidBody", old.solids.to_string()),
            ("ShowJoint", self.show_joints.to_string()),
            ("WeightMapEnable", old.weight_colors.to_string()),
            ("WeightMapVertex", old.weighted_only.to_string()),
            ("WeightMapOutColor", argb(old.none_color).to_string()),
            ("WeightMapColorHigh", argb(full).to_string()),
            ("WeightMapColorLow", argb(light).to_string()),
            ("FrontVertex", self.vertex_tools.facing_only.to_string()),
            ("FrontVertexOnFace", old.front_by_face.to_string()),
            ("ViewSize", "1".to_owned()),
            ("ViewY", show.fov.to_string()),
            ("ZNear", old.depth[0].to_string()),
            ("ZFar", old.depth[1].to_string()),
            ("PerseOff", self.camera.is_flat().to_string()),
            ("PerseChangeZFar", old.auto_depth.to_string()),
            ("ShowAxis", self.show_grid.to_string()),
            ("BackShowGridAxis", old.grid_behind.to_string()),
            ("GridSize", old.grid_step.to_string()),
            ("SelfShadow", show.self_shadow.to_string()),
            ("FloorShadow", show.ground_shadow.to_string()),
            ("MultiSamples", sampling(show)),
            ("MaterialType", i32::from(!old.shaded).to_string()),
            ("ShowState", mode.to_string()),
            ("UVAObject", old.uva.to_string()),
            ("UVAWFix1", old.fixed_w.to_string()),
            ("PointSize", show.dot_size.to_string()),
            ("PointColor", argb(show.dot_color).to_string()),
            ("PointSColor", argb(show.mark_color).to_string()),
            ("FaceSColor", veiled(old.face_color, old.face_alpha).to_string()),
            ("NormalLength", show.normal_length.to_string()),
            ("NormalColor", argb(old.normal_color).to_string()),
            ("NormalSColor", argb(old.chosen_normal_color).to_string()),
            ("BodyColor", still.to_string()),
            ("Body2Color", moving.to_string()),
            ("Body3Color", both.to_string()),
            ("BodySColor", chosen.to_string()),
            ("BodyAxisSize", old.body_axes.to_string()),
            ("JointSColor", argb(old.joint_color).to_string()),
            ("JointSize", old.joint_size.to_string()),
            ("ToonMode", old.toon.to_string()),
            ("Sphere", old.sphere.to_string()),
            ("EdgeEnable", self.show_edges.to_string()),
            ("EdgeSize", show.edge_scale.to_string()),
            ("EdgeColor", argb([0.0; 3]).to_string()),
            ("WireColor", argb(show.wire_color).to_string()),
        ])
    }

    /// Поставить параметры из файла `.vdt`. `false` — это не тот файл.
    pub fn put_look(&mut self, text: &str) -> bool {
        let Some(tags) = Tags::read(text) else { return false };
        let usual = Display::classic();
        let color = |name: &str, usual: [f32; 3]| rgb(tags.whole(name, argb(usual)));
        let known = self.sample_counts();
        let (flat, auto) = (tags.flag("PerseOff", false), tags.flag("PerseChangeZFar", true));
        let show = self.settings.show_mut();
        show.background = Some(color("BackColor", [1.0; 3]));
        show.light_color = color("LightColor", usual.light_color);
        show.light = [tags.num("LightDirX", -0.5), tags.num("LightDirY", -1.0), tags.num("LightDirZ", 0.5)];
        show.fov = Some(tags.num("ViewY", usual.fov)).filter(|v| *v > 0.0).unwrap_or(usual.fov);
        (show.points, show.marks) = (tags.flag("ShowVertex", false), tags.flag("ShowVertexS", true));
        show.hidden_bones = tags.flag("ShowBoneUV", false);
        show.normals = tags.flag("ShowNormal", false);
        show.dot_size = tags.num("PointSize", usual.dot_size);
        show.mark_size = show.dot_size;
        show.dot_color = color("PointColor", usual.dot_color);
        show.mark_color = color("PointSColor", usual.mark_color);
        show.normal_length = tags.num("NormalLength", usual.normal_length);
        show.wire_color = color("WireColor", usual.wire_color);
        show.edge_scale = tags.num("EdgeSize", 1.0);
        (show.self_shadow, show.ground_shadow) = (tags.flag("SelfShadow", false), tags.flag("FloorShadow", true));
        tags.smooth(show, &known);
        let (old, usual) = (&mut show.old, usual.old);
        old.ambient = color("AmbientColor", usual.ambient);
        old.faces = tags.flag("ShowFaceS", false);
        old.chosen_normals = tags.flag("ShowNormalS", false);
        old.solids = tags.flag("ShowSolidBody", false);
        old.weight_colors = tags.flag("WeightMapEnable", false);
        old.weighted_only = tags.flag("WeightMapVertex", false);
        old.none_color = color("WeightMapOutColor", usual.none_color);
        old.weight_ends = [("WeightMapColorLow", 0), ("WeightMapColorHigh", 1)].map(|(name, at)| color(name, usual.weight_ends[at]));
        old.front_by_face = tags.flag("FrontVertexOnFace", true);
        let far = tags.num("ZFar", 100_000.0) * if flat && auto { 100.0 } else { 1.0 };
        (old.depth, old.auto_depth) = ([tags.num("ZNear", 1.0), far], auto);
        old.grid_behind = tags.flag("BackShowGridAxis", false);
        old.grid_step = Some(tags.num("GridSize", usual.grid_step)).filter(|v| *v >= 0.5).unwrap_or(old.grid_step);
        old.shaded = tags.whole("MaterialType", 0) == 0;
        old.mode = usize::try_from(tags.whole("ShowState", 0)).ok().and_then(|at| MODES.get(at)).copied().unwrap_or_default();
        old.uva = tags.whole("UVAObject", 0).clamp(0, 3) as usize;
        old.fixed_w = tags.flag("UVAWFix1", false);
        let veil = veiled(usual.face_color, usual.face_alpha);
        let face = tags.whole("FaceSColor", veil);
        (old.face_color, old.face_alpha) = (rgb(face), f32::from(face.to_be_bytes()[0]) / 255.0);
        old.normal_color = color("NormalColor", usual.normal_color);
        old.chosen_normal_color = color("NormalSColor", usual.chosen_normal_color);
        for (at, name) in ["BodyColor", "Body2Color", "Body3Color", "BodySColor"].into_iter().enumerate() {
            old.body_colors[at] = color(name, usual.body_colors[at]);
        }
        old.body_axes = tags.num("BodyAxisSize", usual.body_axes);
        // `JointSColor` PMX Editor в файл пишет, а обратно не читает: цвет остаётся, каким был.
        old.joint_size = tags.num("JointSize", usual.joint_size);
        old.toon = tags.whole("ToonMode", 1).clamp(0, 2) as u8;
        old.sphere = tags.flag("Sphere", true);
        self.old.side_depth = None;
        self.show_bones = tags.flag("ShowBone", true);
        (self.show_bodies, self.show_joints) = (tags.flag("ShowBody", false), tags.flag("ShowJoint", false));
        (self.show_grid, self.show_edges) = (tags.flag("ShowAxis", true), tags.flag("EdgeEnable", true));
        self.vertex_tools.facing_only = tags.flag("FrontVertex", false);
        // Перспектива сменилась — с ней и дальняя граница, ещё раз: так это делал PMX Editor.
        self.set_old_flat(flat);
        true
    }
}
