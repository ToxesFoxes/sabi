//! Сцена: выборка по ключам, правка шкалы, отмена, привязки, физика, проекты и движения MMD.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use glam::{Mat4, Quat, Vec3};
use mmd_format::pmm::Pmm;
use mmd_format::pmx::{BodyMode, Bone, BoneFlags, DisplayFrame, FrameItem, Joint, Morph, MorphPanel, Pmx, RigidBody};
use mmd_format::vmd::Vmd;
use mmd_scene::*;

const PLAIN: u16 = 0x1A;
const MOVABLE: u16 = 0x1E;

fn bone(name: &str, parent: i32, position: [f32; 3], flags: u16) -> Bone {
    Bone { name: name.into(), parent, position, flags: BoneFlags(flags), ..Bone::default() }
}

fn asset() -> Arc<Asset> {
    let mut pmx = Pmx {
        bones: vec![
            bone("センター", -1, [0.0, 8.0, 0.0], MOVABLE),
            bone("左腕", 0, [2.0, 12.0, 0.0], PLAIN),
            bone("右腕", 0, [-2.0, 12.0, 0.0], PLAIN),
            bone("髪", 0, [0.0, 16.0, 0.0], PLAIN),
        ],
        display_frames: vec![
            DisplayFrame { name: "Root".into(), special: true, items: vec![FrameItem::Bone(0)], ..Default::default() },
            DisplayFrame { name: "表情".into(), special: true, items: vec![FrameItem::Morph(0)], ..Default::default() },
            DisplayFrame { name: "腕".into(), items: vec![FrameItem::Bone(1), FrameItem::Bone(2)], ..Default::default() },
        ],
        rigid_bodies: vec![RigidBody {
            bone: 3,
            position: [0.0, 17.0, 0.0],
            size: [0.5; 3],
            mass: 1.0,
            mode: BodyMode::Dynamic,
            ..Default::default()
        }],
        ..Pmx::default()
    };
    pmx.info.name = "проба".into();
    let mut blink = Morph { name: "まばたき".into(), ..pmx.morphs.pop().unwrap_or_else(new_morph) };
    blink.panel = MorphPanel::Eye;
    pmx.morphs = vec![blink];
    Asset::new(PathBuf::from("C:/нет/проба.pmx"), pmx)
}

fn new_morph() -> Morph {
    Morph {
        name: String::new(),
        name_en: String::new(),
        panel: MorphPanel::Eye,
        offsets: mmd_format::pmx::MorphOffsets::Vertex(Vec::new()),
    }
}

fn studio() -> Studio {
    let mut studio = Studio::new();
    studio.add_model(asset());
    studio
}

/// Поставить ключ кости: повёрнута вокруг Z на столько градусов.
fn turn(studio: &mut Studio, bone: usize, frame: u32, degrees: f32) {
    studio.seek(frame as f32);
    studio.select_bone(bone, false);
    studio.change_bones(|b| b.rotation = Quat::from_rotation_z(degrees.to_radians()));
    studio.register_bones(None);
}

fn degrees(studio: &Studio, bone: usize) -> f32 {
    studio.model().unwrap().now.bones[bone].rotation.to_scaled_axis().z.to_degrees()
}

#[test]
fn unregistered_changes_are_lost_and_registered_are_blended() {
    let mut s = studio();
    turn(&mut s, 1, 10, 60.0);
    s.seek(5.0);
    assert!((degrees(&s, 1) - 30.0).abs() < 0.01, "середина прямой кривой");
    s.change_bones(|b| b.rotation = Quat::IDENTITY);
    assert!(s.model().unwrap().now.changed[1]);
    s.seek(5.0);
    assert!((degrees(&s, 1) - 30.0).abs() < 0.01, "незаписанное пропадает");
    assert_eq!((s.previous_key(), s.next_key()), (Some(0), Some(10)));
}

#[test]
fn undo_brings_back_keys_and_even_a_deleted_model() {
    let mut s = studio();
    let id = s.model().unwrap().id;
    s.edit(|s| turn(s, 1, 10, 60.0));
    s.remove_model(id);
    assert!(s.project.models.is_empty() && s.target == Target::Stage);
    s.undo();
    assert_eq!(s.model().unwrap().bones[1].len(), 2);
    s.undo();
    assert_eq!(s.model().unwrap().bones[1].len(), 1);
    s.redo();
    assert_eq!(s.model().unwrap().bones[1].len(), 2);
}

#[test]
fn keys_are_copied_pasted_and_mirrored() {
    let mut s = studio();
    turn(&mut s, 1, 10, 60.0);
    turn(&mut s, 1, 12, 30.0);
    s.select_range(RangeKind::All, 10, 12, false);
    assert!(s.copy_keys());
    s.seek(100.0);
    s.paste_keys(true);
    let m = s.model().unwrap();
    assert_eq!(m.bones[2].keys().map(|(f, _)| f).collect::<Vec<_>>(), [0, 100, 102], "ключи левой руки встали на правую");
    assert!((degrees(&s, 2) + 60.0).abs() < 0.01, "и отразились");
    s.delete_selected_keys();
    assert_eq!(s.model().unwrap().bones[2].len(), 1, "вставленные ключи остаются выбранными, и удаляются именно они");
}

#[test]
fn frames_are_inserted_removed_and_stretched() {
    let mut s = studio();
    turn(&mut s, 1, 10, 60.0);
    turn(&mut s, 1, 20, 0.0);
    let frames = |s: &Studio| s.model().unwrap().bones[1].keys().map(|(f, _)| f).collect::<Vec<_>>();
    s.seek(10.0);
    s.shift_frames(RangeKind::AllBones, 1);
    assert_eq!(frames(&s), [0, 11, 21]);
    s.shift_frames(RangeKind::AllBones, -1);
    assert_eq!(frames(&s), [0, 10, 20]);
    s.stretch(0, 10, 2.0, true, false, false);
    assert_eq!(frames(&s), [0, 20, 30]);
    s.stretch(0, 20, 1e-6, true, false, false);
    assert_eq!(frames(&s), [0, 20, 30], "отрезок в точку не сходится");
    turn(&mut s, 1, 25, 0.0);
    turn(&mut s, 1, 40, 0.0);
    assert_eq!(s.delete_unused_keys(), 2, "между одинаковыми ключами и после них лишние не нужны");
    assert_eq!(frames(&s), [0, 20, 25]);
}

/// Множитель в MMD ничем не ограничен; номера кадров при этом остаются такими, какие понимает файл.
#[test]
fn a_huge_stretch_stays_within_the_frames_of_a_file() {
    let mut s = studio();
    turn(&mut s, 1, 10, 60.0);
    turn(&mut s, 1, 20, 0.0);
    s.stretch(0, 10, 250.0, true, false, false);
    assert_eq!(s.project.last_frame(), 2510);
    s.stretch(0, 2500, 1e9, true, false, false);
    assert_eq!(s.project.last_frame(), i32::MAX as u32);
}

#[test]
fn curves_belong_to_the_segment_under_the_frame() {
    let mut s = studio();
    turn(&mut s, 1, 10, 60.0);
    s.seek(5.0);
    assert_eq!(s.curve_frame(Channel::Bone(1)), Some(10));
    s.set_curves(&[None, None, None, Some([0, 127, 0, 127])]);
    s.refresh();
    assert!(degrees(&s, 1) > 50.0, "кривая сразу действует: {}", degrees(&s, 1));
    s.seek(0.0);
    assert_eq!(s.curves(), None, "у первого ключа отрезка нет");
    s.seek(20.0);
    assert_eq!(s.curves(), None, "и после последнего тоже");
}

#[test]
fn bones_turn_in_scene_axes_and_in_their_own() {
    let mut s = studio();
    s.select_bone(0, false);
    s.change_bones(|b| b.rotation = Quat::from_rotation_y(90f32.to_radians()));
    let mut stage = Stage::new();
    stage.update(&s.project, PhysicsMode::Never, Staging::Jump);
    let id = s.model().unwrap().id;
    let pose = stage.pose(id).unwrap();
    s.select_bone(1, false);
    s.turn_bones(pose, Quat::from_rotation_x(0.5), false);
    stage.update(&s.project, PhysicsMode::Never, Staging::Jump);
    let global = stage.pose(id).unwrap().global[1].to_scale_rotation_translation().1;
    let wanted = Quat::from_rotation_x(0.5) * Quat::from_rotation_y(90f32.to_radians());
    assert!(global.angle_between(wanted) < 1e-3, "поворот шёл вокруг оси сцены, хотя родитель повёрнут");
}

#[test]
fn a_model_follows_the_bone_it_is_attached_to() {
    let mut s = studio();
    let first = s.model().unwrap().id;
    let second = s.add_model(asset());
    let mut stage = Stage::new();
    s.target = Target::Model(first);
    s.select_bone(1, false);
    s.change_bones(|b| b.rotation = Quat::from_rotation_z(1.0));
    stage.update(&s.project, PhysicsMode::Never, Staging::Jump);
    let hand = BoneRef { model: first, bone: 1 };
    s.target = Target::Model(second);
    let own = stage.pose(second).unwrap().clone();
    s.attach(0, Outer::Bone(hand), &stage.places());
    stage.update(&s.project, PhysicsMode::Never, Staging::Jump);
    let same = |a: Mat4, b: Mat4| a.abs_diff_eq(b, 1e-3);
    assert!(same(stage.pose(second).unwrap().global[0], own.global[0]), "при привязке кость остаётся на месте");
    s.target = Target::Model(first);
    s.select_bone(0, false);
    s.change_bones(|b| b.position = Vec3::new(5.0, 0.0, 0.0));
    stage.update(&s.project, PhysicsMode::Never, Staging::Jump);
    let moved = stage.pose(second).unwrap().global[0].w_axis.truncate() - own.global[0].w_axis.truncate();
    assert!((moved - Vec3::new(5.0, 0.0, 0.0)).length() < 1e-3, "а дальше едет за чужой: {moved}");
    s.remove_model(first);
    assert_eq!(s.project.model(second).unwrap().now.show.parents, [Outer::Own], "с моделью уходят и привязки к ней");
}

/// Рука раньше головы, к которой её привязывают, и ещё одна кость без родителя.
fn limbs() -> Pmx {
    let bones = vec![
        bone("全ての親", -1, [0.0; 3], MOVABLE),
        bone("右手ＩＫ", 0, [-4.0, 12.0, 0.0], MOVABLE),
        bone("頭", 0, [0.0, 16.0, 0.0], PLAIN),
        bone("別", -1, [5.0, 1.0, 0.0], MOVABLE),
    ];
    Pmx { bones, rigid_bodies: Vec::new(), display_frames: Vec::new(), ..asset().pmx.clone() }
}

fn spot(s: &Studio, model: Id, bone: usize) -> Vec3 {
    let mut stage = Stage::new();
    stage.update(&s.project, PhysicsMode::Never, Staging::Jump);
    stage.pose(model).unwrap().global[bone].w_axis.truncate()
}

fn close(a: Vec3, b: Vec3) -> bool {
    a.abs_diff_eq(b, 1e-3)
}

/// «Земля» держит кость на месте в мире и, как «root», не теряется в проекте MMD.
#[test]
fn a_bone_left_on_the_ground_stays_and_is_kept_in_the_project() {
    let folder = std::env::temp_dir().join(format!("sabi-ground-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("земля.pmx");
    std::fs::write(&path, limbs().to_bytes().unwrap()).unwrap();
    let mut s = Studio::new();
    let other = s.add_model(Asset::load(&path).unwrap());
    let id = s.add_model(Asset::load(&path).unwrap());
    let m = s.model_mut().unwrap();
    m.now.show.parents[1] = Outer::World;
    m.now.show.root = Outer::Bone(BoneRef { model: other, bone: 2 });
    m.show.set(0, m.now.show.clone());
    m.now.bones[1].position = Vec3::X;
    m.now.bones[0].position = Vec3::new(0.0, 0.0, 7.0);
    assert!(close(spot(&s, id, 1), Vec3::new(-3.0, 12.0, 0.0)), "сдвиг отсчитан от места покоя, а родитель не везёт");

    let pmm = Pmm::from_bytes(&s.project.to_pmm(0, s.target).to_bytes()).unwrap();
    let saved = &pmm.models[1];
    let (root, ground) = ([0, 2], [-2, 0]);
    assert_eq!(saved.parentable, [-1, 0, 1, 3]);
    assert_eq!(saved.parents_now.iter().map(|p| [p.model, p.bone]).collect::<Vec<_>>(), [root, [-1, 0], ground, [-1, 0]]);
    assert_eq!(saved.show_keys.chains()[0][0].1.parents, [root, [-1, 0], ground, [-1, 0]]);
    let opened = Project::from_pmm(&pmm, None, &mut |_| Resolution::Cancel).ok().unwrap().project;
    let m = &opened.models[1];
    let wanted = [Outer::Own, Outer::World, Outer::Own];
    assert_eq!((&m.now.show.parents[..], &m.show.get(0).unwrap().value.parents[..]), (&wanted[..], &wanted[..]));
    assert_eq!(m.now.show.root, Outer::Bone(BoneRef { model: opened.models[0].id, bone: 2 }));

    // MMD подписывает модель без английского имени «Null_00»: этим словом её не зовут.
    let mut foreign = pmm;
    foreign.models[0].name_en = mmd_format::pmm::ShortText::new("Null_00");
    let opened = Project::from_pmm(&foreign, None, &mut |_| Resolution::Cancel).ok().unwrap().project;
    assert_eq!(opened.models[0].name_en, opened.models[1].name_en);
    std::fs::remove_dir_all(folder).unwrap();
}

/// Отрезок нынешней привязки MMD отмеряет по ключам, которые её меняют: прочие не в счёт.
#[test]
fn a_project_tells_how_long_an_outside_parent_holds() {
    let mut s = Studio::new();
    s.add_model(Asset::new("C:/нет/а.pmx".into(), limbs()));
    let m = s.model_mut().unwrap();
    for (frame, held) in [(0, Outer::Own), (20, Outer::World), (51, Outer::World), (54, Outer::Own)] {
        let mut show = m.now.show.clone();
        show.parents[1] = held;
        m.show.set(frame, show);
    }
    let spans = |frame| s.project.to_pmm(frame, s.target).models[0].parents_now.iter().map(|p| [p.from, p.to]).collect::<Vec<_>>();
    assert_eq!(spans(7), [[0, 0], [0, 0], [0, 20], [0, 0]]);
    assert_eq!(spans(23)[2], [20, 54]);
    assert_eq!(spans(54)[2], [54, 0]);
}

/// Строка «root» везёт всю модель: кости без родителя встают в кость-цель со своим исходным местом.
#[test]
fn a_model_held_by_its_root_row_follows_the_bone() {
    let mut s = Studio::new();
    let other = s.add_model(Asset::new("C:/нет/а.pmx".into(), limbs()));
    let id = s.add_model(Asset::new("C:/нет/б.pmx".into(), limbs()));
    s.project.model_mut(other).unwrap().now.bones[0].position = Vec3::Z * 3.0;
    let head = Vec3::new(0.0, 16.0, 3.0);
    s.model_mut().unwrap().now.show.root = Outer::Bone(BoneRef { model: other, bone: 2 });
    assert!(close(spot(&s, id, 0), head) && close(spot(&s, id, 3), head + Vec3::new(5.0, 1.0, 0.0)));
    assert!(close(spot(&s, id, 1), head + Vec3::new(-4.0, 12.0, 0.0)), "остальные едут за своим родителем");
    // Своя привязка сильнее, а «земля» у самой строки — то же, что «нет».
    s.model_mut().unwrap().now.show.parents[2] = Outer::World;
    assert!(close(spot(&s, id, 3), Vec3::new(5.0, 1.0, 0.0)) && close(spot(&s, id, 0), head));
    s.model_mut().unwrap().now.show.root = Outer::World;
    assert!(close(spot(&s, id, 0), Vec3::ZERO));
    let m = s.model_mut().unwrap();
    m.now.show.root = Outer::Bone(BoneRef { model: other, bone: 2 });
    m.show.set(0, m.now.show.clone());
    s.remove_model(other);
    let m = s.project.model(id).unwrap();
    assert_eq!((m.now.show.root, m.show.get(0).unwrap().value.root), (Outer::Own, Outer::Own));
}

/// Модель, привязанная к той, что считается позже, на стоящем кадре не отстаёт: MMD пересчитывает позы всё время.
#[test]
fn a_model_held_by_a_later_one_stands_right_at_once() {
    let mut s = Studio::new();
    let ids = ["а", "б", "в"].map(|name| s.add_model(Asset::new(format!("C:/нет/{name}.pmx").into(), limbs())));
    for pair in ids.windows(2) {
        s.project.model_mut(pair[0]).unwrap().now.show.root = Outer::Bone(BoneRef { model: pair[1], bone: 2 });
    }
    let mut stage = Stage::new();
    for z in [3.0, 8.0] {
        s.project.model_mut(ids[2]).unwrap().now.bones[0].position = Vec3::Z * z;
        stage.update(&s.project, PhysicsMode::Never, if z == 3.0 { Staging::Jump } else { Staging::Hold });
        let root = stage.pose(ids[0]).unwrap().global[0].w_axis.truncate();
        assert!(close(root, Vec3::new(0.0, 32.0, z)), "{root}");
    }
    // На ходу порядок расчёта остаётся за тем, кто его выбрал.
    s.project.model_mut(ids[2]).unwrap().now.bones[0].position = Vec3::ZERO;
    stage.update(&s.project, PhysicsMode::Never, Staging::Advance(1.0 / 30.0));
    assert!(close(stage.pose(ids[0]).unwrap().global[0].w_axis.truncate(), Vec3::new(0.0, 32.0, 8.0)));
}

/// Две модели привязаны друг к другу: в MMD они разлетаются, а здесь такой круг не действует.
#[test]
fn models_held_by_each_other_stay_where_they_are() {
    let mut s = Studio::new();
    let ids = ["а", "б"].map(|name| s.add_model(Asset::new(format!("C:/нет/{name}.pmx").into(), limbs())));
    s.project.model_mut(ids[0]).unwrap().now.show.root = Outer::Bone(BoneRef { model: ids[1], bone: 2 });
    s.project.model_mut(ids[1]).unwrap().now.show.parents[2] = Outer::Bone(BoneRef { model: ids[0], bone: 1 });
    s.project.model_mut(ids[1]).unwrap().now.show.root = Outer::Bone(BoneRef { model: ids[0], bone: 1 });
    let mut stage = Stage::new();
    for _ in 0..5 {
        stage.update(&s.project, PhysicsMode::Never, Staging::Hold);
        for id in ids {
            assert!(close(stage.pose(id).unwrap().global[0].w_axis.truncate(), Vec3::ZERO));
        }
    }
}

/// Рука идёт за головой той же модели без отставания, хотя голова считается позже; круг не действует.
#[test]
fn a_bone_follows_another_bone_of_its_model() {
    let mut s = Studio::new();
    let id = s.add_model(Asset::new("C:/нет/а.pmx".into(), limbs()));
    let to = |bone| Outer::Bone(BoneRef { model: id, bone });
    let rest = spot(&s, id, 1);
    let mut stage = Stage::new();
    stage.update(&s.project, PhysicsMode::Never, Staging::Jump);
    s.attach(1, to(2), &stage.places());
    assert!(close(spot(&s, id, 1), rest), "при привязке рука остаётся на месте");
    s.model_mut().unwrap().now.bones[2].rotation = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let turned = Vec3::new(4.0, 12.0, 0.0);
    stage.update(&s.project, PhysicsMode::Never, Staging::Hold);
    assert!(close(stage.pose(id).unwrap().global[1].w_axis.truncate(), turned));
    assert!(close(spot(&s, id, 1), turned));
    // Кость, привязанная к себе или к той, что идёт за ней, осталась бы без опоры.
    let m = s.model_mut().unwrap();
    m.now.bones[1].position = Vec3::ZERO;
    m.now.bones[0].position = Vec3::X;
    for circle in [to(0), to(1), to(2)] {
        s.model_mut().unwrap().now.show.parents[0] = circle;
        for _ in 0..3 {
            stage.update(&s.project, PhysicsMode::Never, Staging::Hold);
        }
        assert!(close(stage.pose(id).unwrap().global[0].w_axis.truncate(), Vec3::X), "{circle:?}");
    }
}

/// Кость, привязанная к волосам той же модели, падает вместе с ними.
#[test]
fn a_bone_follows_hair_led_by_physics() {
    let mut pmx = asset().pmx.clone();
    pmx.bones.push(bone("飾り", 0, [0.0, 16.0, 0.0], MOVABLE));
    let mut s = Studio::new();
    let id = s.add_model(Asset::new("C:/нет/а.pmx".into(), pmx));
    s.model_mut().unwrap().now.show.parents[1] = Outer::Bone(BoneRef { model: id, bone: 3 });
    let mut stage = Stage::new();
    stage.update(&s.project, PhysicsMode::OnOff, Staging::Jump);
    for _ in 0..30 {
        stage.update(&s.project, PhysicsMode::OnOff, Staging::Advance(1.0 / 60.0));
    }
    let [hair, held] = [3, 4].map(|b| stage.pose(id).unwrap().global[b].w_axis.y);
    // Тела двигаются после костей, поэтому за ними идут с отставанием на шаг, как и в MMD.
    assert!(hair < 2.0 && (held - hair).abs() < 1.0, "{hair} {held}");
}

/// Место кости относительно выбранного родителя записывается, а сам родитель остаётся прежним.
#[test]
fn a_seat_is_registered_without_its_parent() {
    let mut s = Studio::new();
    let id = s.add_model(Asset::new("C:/нет/а.pmx".into(), limbs()));
    s.model_mut().unwrap().now.bones[0].position = Vec3::Y * 2.0;
    let mut stage = Stage::new();
    stage.update(&s.project, PhysicsMode::Never, Staging::Jump);
    let places = stage.places();
    let mut show = s.model().unwrap().now.show.clone();
    show.parents[1] = Outer::World;
    s.register_seat(1, &show, &places, None);
    let m = s.model().unwrap();
    assert_eq!(m.bones[1].get(0).unwrap().value.position, Vec3::Y * 2.0);
    assert_eq!((m.now.show.parents[1], &m.selected[..]), (Outer::Own, &[false, true, false, false][..]));
    let before = Vec3::new(-4.0, 14.0, 0.0);
    s.register_outer(&show);
    assert_eq!(s.model().unwrap().show.get(0).unwrap().value.parents[1], Outer::World);
    assert!(close(spot(&s, id, 1), before), "вместе они оставляют кость на месте");
}

#[test]
fn physics_can_be_switched_off_by_a_key() {
    let mut s = studio();
    let id = s.model().unwrap().id;
    let fall = |s: &Studio| {
        let mut stage = Stage::new();
        stage.update(&s.project, s.project.settings.physics, Staging::Jump);
        for _ in 0..30 {
            stage.update(&s.project, s.project.settings.physics, Staging::Advance(1.0 / 60.0));
        }
        stage.pose(id).unwrap().global[3].w_axis.y
    };
    assert!(fall(&s) < 12.0, "волосы без соединений падают");
    s.select_bone(3, false);
    s.change_bones(|b| b.physics_off = true);
    assert!((fall(&s) - 16.0).abs() < 0.1, "с выключенной физикой висят на кости");
}

/// Кадры выбранных ключей строки.
fn chosen(s: &Studio, channel: Channel) -> Vec<u32> {
    s.lane(channel).unwrap().frames().filter(|(_, on)| *on).map(|(f, _)| f).collect()
}

/// Ключи двух костей, морфа и «показа» на кадрах 0, 5 и 10; ничего не выбрано.
fn with_keys() -> Studio {
    let mut s = studio();
    s.classic = true;
    for frame in [5, 10] {
        turn(&mut s, 0, frame, 10.0);
        turn(&mut s, 1, frame, 20.0);
        s.register_morph(0);
        s.register_show();
    }
    s.clear_key_selection();
    s
}

#[test]
fn a_column_takes_every_key_of_the_chosen_frames() {
    let mut s = with_keys();
    s.select_key(&[Channel::Bone(0)], 5, false);
    s.select_columns();
    for channel in [Channel::Bone(0), Channel::Bone(1), Channel::Morph(0), Channel::Show] {
        assert_eq!(chosen(&s, channel), [5], "{channel:?}");
    }
    s.clear_key_selection();
    s.select_columns();
    assert!(!s.has_selected_keys(), "без выбранных ключей выбирать нечего");
}

#[test]
fn a_range_of_mmd_clears_only_its_own_rows() {
    let mut s = with_keys();
    s.select_range(RangeKind::AllMorphs, 5, 5, false);
    s.select_range(RangeKind::AllBones, 5, 5, false);
    s.select_range(RangeKind::AllBones, 10, 10, false);
    assert_eq!((chosen(&s, Channel::Bone(1)), chosen(&s, Channel::Morph(0))), (vec![10], vec![5]));
    // Выбранные кости и отдельные строки лишь добавляются.
    s.select_bone(0, false);
    s.select_range(RangeKind::SelectedBones, 5, 5, false);
    s.select_range(RangeKind::One(Channel::Bone(1)), 0, 0, false);
    s.select_range(RangeKind::Show, 5, 5, false);
    s.select_range(RangeKind::Show, 10, 10, false);
    assert_eq!((chosen(&s, Channel::Bone(0)), chosen(&s, Channel::Bone(1))), (vec![5, 10], vec![0, 10]));
    assert_eq!(chosen(&s, Channel::Show), [5, 10]);
    s.select_range(RangeKind::All, 0, 0, false);
    assert_eq!((chosen(&s, Channel::Bone(0)), chosen(&s, Channel::Show)), (vec![0], vec![0]));
    // В новом виде прежний выбор снимается весь.
    s.classic = false;
    s.select_range(RangeKind::Show, 5, 5, false);
    assert_eq!((chosen(&s, Channel::Bone(0)), chosen(&s, Channel::Show)), (vec![], vec![5]));
}

#[test]
fn revers_of_mmd_pastes_only_bones() {
    let mut s = with_keys();
    s.select_range(RangeKind::AllMorphs, 5, 5, false);
    assert!(s.copy_keys() && !s.can_paste_reversed());
    s.seek(20.0);
    s.paste_keys(true);
    assert_eq!((chosen(&s, Channel::Morph(0)), s.model().unwrap().morphs[0].get(20).is_some()), (vec![5], false));
    s.select_range(RangeKind::All, 5, 5, false);
    assert!(s.copy_keys() && s.can_paste_reversed());
    s.paste_keys(true);
    let m = s.model().unwrap();
    assert!(m.bones[2].get(20).is_some(), "левая рука легла на правую");
    assert!(m.morphs[0].get(20).is_none() && m.show.get(20).is_none());
    s.set_target(Target::Stage);
    s.select_range(RangeKind::All, 0, 0, false);
    assert!(s.copy_keys() && !s.can_paste_reversed());
    s.paste_keys(true);
    assert!(s.project.camera.get(20).is_none() && chosen(&s, Channel::Camera) == [0]);
}

#[test]
fn copying_nothing_forgets_the_copied_keys_in_mmd() {
    let mut s = with_keys();
    s.select_range(RangeKind::All, 5, 5, false);
    assert!(s.copy_keys());
    s.clear_key_selection();
    s.classic = false;
    assert!(!s.copy_keys() && s.clipboard().is_some(), "в новом виде скопированное остаётся");
    s.classic = true;
    // У сцены скопированное своё.
    s.set_target(Target::Stage);
    s.clear_key_selection();
    s.copy_keys();
    s.set_target(Target::Model(s.project.models[0].id));
    assert!(s.clipboard().is_some());
    assert!(!s.copy_keys() && s.clipboard().is_none());
}

#[test]
fn touching_a_control_lights_its_row_in_mmd() {
    let mut s = Studio::new();
    s.touch_row(Channel::Light);
    assert_eq!(s.stage_rows, [Channel::Camera], "в новом виде строки не трогаются");
    s.classic = true;
    s.touch_row(Channel::Light);
    assert_eq!(s.stage_rows, [Channel::Light]);
    s.stage_rows = vec![Channel::Camera, Channel::Light];
    s.touch_row(Channel::Light);
    assert_eq!(s.stage_rows, [Channel::Camera, Channel::Light], "уже подсвеченная строка остаётся среди прочих");
}

#[test]
fn recording_and_deleting_light_rows_as_mmd_does() {
    let mut s = Studio::new();
    let both = vec![Channel::Camera, Channel::Light];
    s.stage_rows = both.clone();
    s.register_light();
    assert_eq!(s.stage_rows, [Channel::Light], "в новом виде остаётся одна записанная");
    s.classic = true;
    s.stage_rows = both.clone();
    s.register_light();
    assert_eq!(s.stage_rows, both);
    s.register_shadow();
    assert_eq!(s.stage_rows, [Channel::Shadow]);

    for classic in [false, true] {
        s.classic = classic;
        let id = s.project.add_accessory(asset());
        s.stage_rows = vec![Channel::Light, Channel::Accessory(id)];
        s.remove_accessory(id);
        assert_eq!(s.stage_rows, [if classic { Channel::Camera } else { Channel::Light }]);
    }
}

#[test]
fn a_motion_goes_out_and_comes_back() {
    let mut s = studio();
    turn(&mut s, 1, 10, 60.0);
    s.set_curves(&[None, None, None, Some([1, 2, 3, 4])]);
    s.model_mut().unwrap().now.morphs[0] = 0.5;
    s.register_all_morphs();
    s.select_range(RangeKind::All, 0, 100, false);
    let vmd = model_vmd(s.model().unwrap()).unwrap();
    let vmd = Vmd::from_bytes(&vmd.to_bytes()).unwrap();
    let mut t = studio();
    t.seek(100.0);
    assert_eq!(t.load_vmd(&vmd), (4, 1));
    let m = t.model().unwrap();
    assert_eq!(m.bones[1].get(110).unwrap().value.curves[3], [1, 2, 3, 4]);
    assert_eq!(m.morphs[0].get(110).unwrap().value, 0.5);
}

#[test]
fn camera_motion_goes_out_and_comes_back() {
    let mut s = Studio::new();
    s.seek(30.0);
    s.project.camera_now.target = Vec3::new(1.0, 2.0, 3.0);
    s.project.camera_now.set_angles([20.0, 30.0, 10.0]);
    s.register_camera(Some([[1, 2, 3, 4]; 6]));
    s.select_range(RangeKind::One(Channel::Camera), 0, 100, false);
    let vmd = Vmd::from_bytes(&camera_vmd(&s.project).unwrap().to_bytes()).unwrap();
    assert!(vmd.is_camera_motion());
    let mut t = Studio::new();
    t.load_vmd(&vmd);
    let (a, b) = (s.project.camera.get(30).unwrap(), t.project.camera.get(30).unwrap());
    assert_eq!(a.value, b.value);
}

/// Угол обзора в ключе MMD — целое число.
#[test]
fn a_camera_key_of_mmd_has_a_whole_view_angle() {
    for (classic, wanted) in [(true, 37.0), (false, 37.5)] {
        let mut s = Studio::new();
        s.classic = classic;
        for (frame, fov) in [(0, 30.0), (10, 45.0)] {
            s.project.camera.set(frame, CameraValue { fov, ..CameraValue::default() });
        }
        s.seek(5.0);
        assert_eq!(s.project.camera_now.fov, 37.5);
        s.register_camera(None);
        assert_eq!(s.project.camera.get(5).unwrap().value.fov, wanted);
    }
}

/// В движении камеры аксессуаров нет, и MMD оставляет их там, куда их передвинули.
#[test]
fn a_camera_motion_leaves_accessories_where_they_are() {
    let vmd = {
        let mut s = Studio::new();
        s.project.camera_now.distance = -70.0;
        s.register_camera(None);
        s.select_range(RangeKind::One(Channel::Camera), 0, 0, false);
        camera_vmd(&s.project).unwrap()
    };
    for (classic, wanted) in [(true, 5.0), (false, 0.0)] {
        let mut s = Studio::new();
        s.classic = classic;
        let id = s.project.add_accessory(asset());
        s.project.accessory_mut(id).unwrap().now.position.x = 5.0;
        s.project.light_now.color = Vec3::ONE;
        s.project.gravity_now.noise = 77;
        s.load_vmd(&vmd);
        assert_eq!(s.project.accessories[0].now.position.x, wanted);
        assert_eq!(s.project.camera_now.distance, -70.0);
        assert_eq!((s.project.light_now, s.project.gravity_now), (LightValue::default(), GravityValue::default()));
    }
}

/// Камера MMD: числа сняты с картинки оригинала (расстояние 50, точка 1;12;2, углы 20;30;10, обзор 35).
#[test]
fn the_camera_turns_like_in_mmd() {
    let mut camera = CameraValue { target: Vec3::new(1.0, 12.0, 2.0), distance: -50.0, fov: 35.0, ..Default::default() };
    camera.set_angles([20.0, 30.0, 10.0]);
    assert!((camera.rotation - Vec3::new(-20.0, 30.0, 10.0) * (std::f32::consts::PI / 180.0)).length() < 1e-5);
    let turn = camera.turn();
    // Картинка оригинала: 1142 × 630, середина в точке (1021, 438).
    let project = |p: Vec3| {
        let local = turn.inverse() * (p - camera.target) - Vec3::new(0.0, 0.0, camera.distance);
        let scale = 315.0 / 17.5f32.to_radians().tan() / local.z;
        (1021.0 + local.x * scale, 438.0 - local.y * scale)
    };
    let (x, y) = project(Vec3::ZERO);
    assert!((x - 1026.0).abs() < 2.0 && (y - 661.0).abs() < 2.0, "начало координат в {x}, {y}");
    // Зелёная ось уходит вверх через (922, 123), красная — вправо через (1592, 737).
    let slope = |p: Vec3| {
        let (px, py) = project(p);
        (px - x) / (py - y)
    };
    assert!((slope(Vec3::Y * 10.0) - (922.0 - 1026.0) / (123.0 - 661.0)).abs() < 0.01, "ось Y");
    assert!((1.0 / slope(Vec3::X * 10.0) - (737.0 - 661.0) / (1592.0 - 1026.0)).abs() < 0.01, "ось X");
}

/// Углы кости, как их показал оригинал для поворота Y 40° · X 25° · Z −60°.
#[test]
fn bone_angles_are_shown_like_in_mmd() {
    let q =
        Quat::from_rotation_y(40f32.to_radians()) * Quat::from_rotation_x(25f32.to_radians()) * Quat::from_rotation_z(-60f32.to_radians());
    let angles = rotation_to_angles(q);
    assert!(angles.iter().zip([25.0, -40.0, 60.0]).all(|(a, b)| (a - b).abs() < 0.01), "{angles:?}");
    assert!(angles_to_rotation(angles).angle_between(q) < 1e-3);
}

/// Проект, сохранённый MMD 9.31 на настоящей модели. Файлы лежат вне репозитория: без них проверка пропускается.
#[test]
fn a_real_project_opens_and_is_written_back_the_same() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../порт MMD/снимки/exp.pmm");
    let Ok(bytes) = std::fs::read(&file) else { return };
    let pmm = Pmm::from_bytes(&bytes).unwrap();
    let opened = Project::from_pmm(&pmm, Some(&file), &mut |_| Resolution::Cancel);
    let Ok(opened) = opened else { return };
    assert!(opened.notes.is_empty(), "{:?}", opened.notes);
    assert_eq!((opened.frame, opened.target), (30, Target::Stage));
    let back = opened.project.to_pmm(opened.frame, opened.target);
    let (a, b) = (&pmm.models[0], &back.models[0]);
    assert_eq!((&a.bones, &a.morphs, &a.ik, &a.parentable), (&b.bones, &b.morphs, &b.ik, &b.parentable));
    assert_eq!(a.bone_keys.chains(), b.bone_keys.chains());
    assert_eq!(a.morph_keys.chains(), b.morph_keys.chains());
    assert_eq!(a.show_keys.chains(), b.show_keys.chains());
    assert_eq!((&a.bones_now, &a.morphs_now, &a.parents_now), (&b.bones_now, &b.morphs_now, &b.parents_now));
    assert_eq!((a.top_rows, &a.open_rows, a.selected_morphs), (b.top_rows, &b.open_rows, b.selected_morphs));
    assert_eq!(pmm.camera_keys, back.camera_keys);
    assert_eq!((&pmm.camera_now, &pmm.light_now), (&back.camera_now, &back.light_now));
    assert_eq!((&pmm.light_keys, &pmm.shadow_keys, &pmm.gravity_keys), (&back.light_keys, &back.shadow_keys, &back.gravity_keys));
    // Сравнивается написанное: после пустых путей MMD оставляет случайные байты.
    let text = |p: &Pmm| format!("{:?} {:?} {:?}", p.playback, p.tail, p.trailing);
    assert_eq!(text(&pmm), text(&back));
    assert_eq!(bytes.len(), back.to_bytes().len());
}

/// Проекты прежнего вида лежат рядом с репозиторием, в папке с настоящим MMD: без них проверка пропускается.
#[test]
fn old_projects_open_with_their_models() {
    fn walk(folder: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for path in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()) {
            if path.is_dir() {
                if path.file_name().is_none_or(|n| n != "target" && n != ".git" && n != "scratchpad") {
                    walk(&path, out);
                }
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pmm")) {
                out.push(path);
            }
        }
    }
    let mut found = Vec::new();
    walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."), &mut found);
    for path in found {
        let data = std::fs::read(&path).unwrap();
        if !Pmm::is_old(&data) {
            continue;
        }
        let mut lost = Vec::new();
        let opened = Project::open(&data, Some(&path), &mut |m| {
            lost.push(m.path.clone());
            Resolution::Skip
        });
        if !lost.is_empty() {
            println!("{}: нет файлов: {lost:?}", path.display());
            continue;
        }
        let project = opened.unwrap_or_else(|e| panic!("{}: {e}", path.display())).project;
        let keys: usize = project.models.iter().flat_map(|m| &m.bones).map(|t| t.len()).sum();
        println!("{}: моделей {}, аксессуаров {}, ключей {keys}", path.display(), project.models.len(), project.accessories.len());
        assert!(project.models.len() >= 3 && project.accessories.len() >= 28 && keys > 3000);
        assert!(project.camera.len() >= 5 && project.light.len() >= 19 && project.models.iter().all(|m| m.edge_width == 1.0));
        assert!((project.gravity_now.acceleration - 9.8).abs() < 1e-4);
        assert_eq!((project.settings.from, project.settings.to), (0, 733));
    }
}

/// Записанный ключ остаётся выбранным, прежний выбор снимается, и панель кривой правит именно его.
#[test]
fn a_written_key_is_selected_and_takes_the_curve() {
    let mut s = studio();
    turn(&mut s, 1, 10, 60.0);
    turn(&mut s, 1, 20, 0.0);
    let chosen: Vec<_> = s.model().unwrap().bones[1].selected().map(|(f, _)| f).collect();
    assert_eq!(chosen, [20]);
    assert_eq!(s.selected_curves(), [vec![mmd_scene::LINEAR; 4]]);
    s.set_selected_curves(&[None, None, None, Some([1, 2, 3, 4])]);
    let bone = &s.model().unwrap().bones[1];
    assert_eq!(bone.get(20).unwrap().value.curves[3], [1, 2, 3, 4]);
    assert_eq!(bone.get(10).unwrap().value.curves[3], mmd_scene::LINEAR);
    s.clear_key_selection();
    assert!(s.selected_curves().is_empty());
}

/// Камера, которая следит за костью: сдвиг отсчитывается в её собственных осях, а третье число — расстояние.
#[test]
fn a_following_camera_is_shifted_in_its_own_axes() {
    let mut s = studio();
    let id = s.project.models[0].id;
    let mut stage = mmd_scene::Stage::default();
    stage.update(&s.project, mmd_scene::PhysicsMode::Never, mmd_scene::Staging::Jump);
    let camera = &mut s.project.camera_now;
    camera.follow = Some(mmd_scene::BoneRef { model: id, bone: 1 });
    camera.set_place([3.0, 1.0, 20.0]);
    camera.set_angles([50.0, 60.0, 0.0]);
    assert_eq!((camera.distance, camera.place()), (-20.0, [3.0, 1.0, 20.0]));
    let bone = stage.camera_bone(&s.project).unwrap();
    let turn = stage.camera_turn(&s.project);
    let seen = turn.inverse() * (bone - stage.camera_target(&s.project));
    assert!((seen - Vec3::new(-3.0, -1.0, 0.0)).length() < 1e-4, "{seen}");
    let mut free = s.project.camera_now;
    free.set_turn(turn);
    assert!(free.turn().angle_between(turn) < 1e-3);
    s.project.camera_now.pan(-3.0, -1.0);
    assert!((stage.camera_target(&s.project) - bone).length() < 1e-4);
    s.register_camera(None);
    let pmm = s.project.to_pmm(s.at(), s.target);
    let key = &pmm.camera_keys.chains()[0][0].1;
    assert_eq!((key.position, key.distance), ([0.0, 0.0, -20.0], -20.0));
}

/// Путь с упрощёнными иероглифами в .pmm не помещается, но модель всё равно находится.
#[test]
fn a_model_behind_foreign_letters_is_found() {
    let root = std::env::temp_dir().join(format!("sabi-путь-{}", std::process::id()));
    let folder = root.join("丝댕моделька");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(root.join("лишняя")).unwrap();
    let path = folder.join("安娜丝塔夏.pmx");
    std::fs::write(&path, asset().pmx.to_bytes().unwrap()).unwrap();
    let mut studio = Studio::new();
    studio.add_model(Asset::load(&path).unwrap());
    let data = studio.project.to_pmm(0, Target::Stage).to_bytes();
    let opened = Project::open(&data, Some(Path::new("Z:/нет/x.pmm")), &mut |m| panic!("не нашлась {:?}", m.path)).unwrap();
    assert_eq!(opened.project.models[0].asset.path, path);
    std::fs::remove_dir_all(root).unwrap();
}

/// MMD сверяет проект с моделью и чужим считает любое расхождение: длинные имена, внешних родителей, число групп.
#[test]
fn a_project_describes_the_model_like_mmd_does() {
    const IK: u16 = 0x3A;
    let mut pmx = asset().pmx.clone();
    pmx.bones.push(bone("Bone_AccessoriesF01_L", 0, [0.0; 3], MOVABLE));
    pmx.bones.push(bone("Bone_AccessoriesF01_R", 0, [0.0; 3], MOVABLE));
    pmx.bones.push(bone("Костя汗腺ü", 0, [0.0; 3], MOVABLE & !8));
    let mut ik = bone("足IK", 0, [0.0; 3], IK & !8);
    ik.ik.target = 5;
    pmx.bones.push(ik);
    pmx.display_frames.extend((0..300).map(|i| DisplayFrame { name: format!("{i}"), ..Default::default() }));
    let mut studio = Studio::new();
    studio.add_model(Asset::new(PathBuf::from("C:/нет/проба.pmx"), pmx));
    turn(&mut studio, 5, 10, 30.0);
    let pmm = studio.project.to_pmm(0, Target::Stage);
    let model = &pmm.models[0];
    let names: Vec<&[u8]> = model.bones.iter().map(|b| b.0.as_slice()).collect();
    assert_eq!(names[4], b"Bone_AccessoriesF01", "MMD хранит не больше 19 байт");
    assert_eq!(names[6], b"", "имя не из Shift-JIS MMD не хранит вовсе");
    assert_eq!(model.parentable, [-1, 0, 4, 7], "ведомые IK и скрытые кости не привязываются, сами IK — всегда");
    assert_eq!((model.top_rows as usize, model.open_rows.len()), (304 % 256, 304 % 256));
    // Обрезанные имена одинаковы, но кости не путаются.
    let same = pmm.models[0].bones.clone();
    assert_eq!(same[4], same[5]);
}

/// У PMD первый морф служебный: MMD ждёт его в проекте. А у модели без морфов нет и строки лица.
#[test]
fn a_pmd_and_a_model_without_morphs_are_described_like_mmd_does() {
    let folder = std::env::temp_dir().join(format!("sabi_scene_{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("проба.pmd");
    let mut pmx = asset().pmx.clone();
    pmx.morphs[0].offsets =
        mmd_format::pmx::MorphOffsets::Vertex(vec![mmd_format::pmx::VertexOffset { vertex: 0, offset: [0.0, 1.0, 0.0] }]);
    pmx.vertices = vec![Default::default(); 3];
    pmx.faces = vec![0, 1, 2];
    pmx.materials = vec![mmd_format::pmx::Material { index_count: 3, ..Default::default() }];
    let (pmd, _) = mmd_format::pmd::from_pmx(&pmx).unwrap();
    std::fs::write(&path, pmd.to_bytes()).unwrap();
    let mut bare = asset().pmx.clone();
    bare.morphs.clear();
    bare.display_frames[1].items.clear();
    let mut studio = Studio::new();
    studio.add_model(Asset::load(&path).unwrap());
    studio.add_model(Asset::new(PathBuf::from("C:/нет/без лица.pmx"), bare));
    let pmm = studio.project.to_pmm(0, Target::Stage);
    let _ = std::fs::remove_dir_all(&folder);
    let [first, second] = &pmm.models[..] else { panic!() };
    assert_eq!((first.morphs.len(), first.morphs_now.len()), (2, 2));
    assert_eq!(first.morphs[1], mmd_format::pmm::ShortText::part("まばたき"));
    // Две постоянные строки, «лицо» и «腕»; у второй модели «лица» нет.
    assert_eq!((first.top_rows, second.top_rows), (4, 3));
}

/// Кость, записанная в нескольких рамках, стоит на шкале один раз, а морфы собраны в строке лица.
#[test]
fn repeated_display_frames_are_shown_as_in_mmd() {
    use mmd_format::pmx::{Bone, DisplayFrame, FrameItem, Pmx};
    let frame =
        |name: &str, special, items: &[FrameItem]| DisplayFrame { name: name.into(), special, items: items.to_vec(), ..Default::default() };
    let pmx = Pmx {
        bones: vec![Bone::default(); 3],
        morphs: vec![new_morph(); 2],
        display_frames: vec![
            frame("Root", true, &[FrameItem::Bone(0)]),
            frame("表情", true, &[]),
            frame("Root", true, &[FrameItem::Bone(1)]),
            frame("表情", true, &[FrameItem::Morph(1)]),
            frame("耳", false, &[FrameItem::Bone(0), FrameItem::Bone(1), FrameItem::Bone(2)]),
        ],
        ..Default::default()
    };
    let asset = Asset::new(PathBuf::from("x.pmx"), pmx);
    let bones: Vec<_> = asset.groups.iter().map(|g| g.bones.clone()).collect();
    let morphs: Vec<_> = asset.groups.iter().map(|g| g.morphs.clone()).collect();
    assert_eq!(bones, [vec![], vec![], vec![], vec![1, 2]]);
    assert_eq!(morphs, [vec![1], vec![], vec![], vec![]]);
}

/// Повернуть кость, не записывая ключ.
fn pose(s: &mut Studio, bone: usize, degrees: f32) {
    s.select_bone(bone, false);
    s.edit(|s| s.change_bones(|b| b.rotation = Quat::from_rotation_z(degrees.to_radians())));
}

#[test]
fn undo_by_the_rules_of_mmd_returns_to_the_frame_of_the_edit() {
    let mut s = studio();
    s.classic = true;
    let changed = |s: &Studio| s.model().unwrap().now.changed[1];
    let near = |s: &Studio, wanted: f32| (degrees(s, 1) - wanted).abs() < 0.01;
    s.seek(5.0);
    pose(&mut s, 1, 40.0);
    // С кадра ушли, не записав позу: отмена возвращает и позу, и кадр.
    s.leave_frame();
    s.seek(9.0);
    assert!(near(&s, 0.0));
    s.undo();
    assert_eq!(s.at(), 5);
    assert!(near(&s, 40.0) && changed(&s));
    // Возврат снова бросает незаписанное, а кадр остаётся.
    s.redo();
    assert_eq!(s.at(), 5);
    assert!(near(&s, 0.0) && !changed(&s));
    s.undo();
    assert!(near(&s, 40.0));
    // Запись ключа отменяется и возвращается вместе с кадром.
    s.edit(|s| s.register_bones(None));
    s.leave_frame();
    s.seek(20.0);
    s.undo();
    assert_eq!((s.at(), s.model().unwrap().bones[1].len()), (5, 1));
    assert!(near(&s, 40.0) && changed(&s), "незаписанная поза снова на месте");
    s.redo();
    assert_eq!((s.at(), s.model().unwrap().bones[1].len()), (5, 2));
    assert!(near(&s, 40.0) && !changed(&s));
}

/// С кадром правки возвращается вся сцена, а не одна модель, как в MMD; незаписанная поза другой модели не теряется.
#[test]
fn undo_by_the_rules_of_mmd_brings_the_whole_scene_to_the_frame() {
    for tracking in [true, false] {
        let mut s = studio();
        s.classic = true;
        s.project.settings.tracking = tracking;
        let first = s.target;
        let second = s.add_model(asset());
        turn(&mut s, 1, 10, 60.0);
        for (frame, distance) in [(0, 10.0), (10, 20.0)] {
            s.project.camera.set(frame, mmd_scene::CameraValue { distance, ..Default::default() });
        }
        let other = |s: &Studio| s.project.model(second).unwrap().now.bones[1].rotation.to_scaled_axis().z.to_degrees();
        s.set_target(first);
        s.seek(5.0);
        pose(&mut s, 1, 40.0);
        s.edit(|s| s.register_bones(None));
        let there = s.project.camera_now.distance;
        s.leave_frame();
        s.seek(10.0);
        for redo in [false, true] {
            let held = s.project.camera_now.distance;
            s.set_target(Target::Model(second));
            pose(&mut s, 1, 15.0);
            s.set_target(first);
            if redo {
                s.redo()
            } else {
                s.undo()
            }
            assert_eq!(s.at(), 5);
            assert!((other(&s) - 30.0).abs() < 0.01, "вторая модель осталась на старом кадре: {}", other(&s));
            assert!((degrees(&s, 1) - 40.0).abs() < 0.01);
            assert_eq!(s.project.camera_now.distance, if tracking { there } else { held }, "камера идёт по ключам, если за ней следят");
            // Незаписанную позу второй модели возвращает её отмена, а возврат у первой остаётся.
            s.set_target(Target::Model(second));
            s.undo();
            assert_eq!(s.at(), 10);
            assert!((other(&s) - 15.0).abs() < 0.01, "поза второй модели вернулась: {}", other(&s));
            s.undo();
            assert!((other(&s) - 60.0).abs() < 0.01);
        }
    }
}

/// Отмена на том же кадре других моделей не трогает.
#[test]
fn undo_on_the_same_frame_leaves_other_models_alone() {
    let mut s = studio();
    s.classic = true;
    let first = s.target;
    let second = s.add_model(asset());
    s.set_target(first);
    s.seek(5.0);
    pose(&mut s, 1, 40.0);
    s.edit(|s| s.register_bones(None));
    s.project.model_mut(second).unwrap().now.bones[1].position.y = 3.0;
    s.undo();
    s.redo();
    assert_eq!(s.project.model(second).unwrap().now.bones[1].position.y, 3.0);
}

#[test]
fn a_pose_undone_by_the_rules_of_mmd_can_be_redone_on_another_frame() {
    let mut s = studio();
    s.classic = true;
    turn(&mut s, 2, 10, 60.0);
    s.seek(5.0);
    pose(&mut s, 1, 40.0);
    // Выбор ключей — не правка: он не меняет вида отмены и не пропадает.
    s.select_range(RangeKind::All, 10, 10, false);
    s.undo();
    assert!(s.has_selected_keys());
    s.leave_frame();
    s.seek(10.0);
    s.redo();
    assert_eq!(s.at(), 10);
    assert!((degrees(&s, 1) - 40.0).abs() < 0.01);
    assert!((degrees(&s, 2) - 60.0).abs() < 0.01, "прочие кости стоят по ключам этого кадра");
}

/// Отмена MMD у каждой модели своя: сколько ни правь одну, тридцать правок другой остаются.
#[test]
fn undo_by_the_rules_of_mmd_keeps_the_steps_of_every_model() {
    let mut s = studio();
    s.classic = true;
    let first = s.target;
    (0..40).for_each(|i| pose(&mut s, 1, i as f32));
    s.add_model(asset());
    assert_ne!(s.target, first);
    (0..300).for_each(|i| pose(&mut s, 1, i as f32));
    let steps = |s: &mut Studio| {
        let mut count = 0;
        while s.can_undo() {
            s.undo();
            count += 1;
        }
        count
    };
    // Ещё один шаг остался у сцены от загрузки первой модели.
    assert_eq!(steps(&mut s), 169);
    s.set_target(first);
    assert_eq!(steps(&mut s), 30);
}

/// Моргания MMD: за двойным ждут не меньше трёх раз, прочие промежутки — 51–230 кадров, и последнее
/// моргание может выйти за конец отрезка. Счёт до двойного идёт и между запусками.
#[test]
fn classic_blinks_keep_the_gaps_of_mmd() {
    for seed in 0..20 {
        let mut studio = studio();
        let count = studio.classic_blinks(100, 20_000, seed).unwrap();
        let morph = studio.model().unwrap().asset.morph("まばたき").unwrap();
        let shut: Vec<u32> = studio.model().unwrap().morphs[morph].keys().filter(|(_, k)| k.value == 1.0).map(|(f, _)| f).collect();
        assert_eq!(shut.len(), count * 2);
        let starts: Vec<u32> = shut.as_chunks::<2>().0.iter().map(|[a, b]| (a + 1 == *b).then_some(a - 2).unwrap()).collect();
        let gaps: Vec<u32> = std::iter::once(&100).chain(&starts).zip(&starts).map(|(a, b)| b - a).collect();
        assert!(gaps.iter().all(|g| *g == 7 || (51..=230).contains(g)), "{gaps:?}");
        let doubles: Vec<usize> = gaps.iter().enumerate().filter(|(_, g)| **g == 7).map(|(i, _)| i).collect();
        assert!(doubles.len() > 5 && doubles.windows(2).all(|w| w[1] - w[0] > 3), "{gaps:?}");
        assert!(starts[count - 1] >= 20_000 && starts[count - 2] < 20_000);
        assert_eq!(studio.classic_blinks(5, 5, seed), Some(0));
    }
}

/// Поставленные ключи морганий сразу выбраны, и прежний выбор остаётся.
#[test]
fn classic_blinks_are_chosen() {
    let mut s = studio();
    s.select_key(&[Channel::Bone(0)], 0, false);
    s.classic_blinks(100, 101, 1).unwrap();
    let m = s.model().unwrap();
    assert!(m.bones[0].get(0).unwrap().selected);
    let chosen: Vec<_> = m.morphs[0].keys().map(|(f, k)| (f > 0, k.selected)).collect();
    assert_eq!(chosen, [(false, false), (true, true), (true, true), (true, true), (true, true)]);
}

/// Поставить ключ: активная кость сдвинута по X и Y.
fn place(s: &mut Studio, frame: u32, x: f32, y: f32) {
    s.seek(frame as f32);
    s.change_bones(|b| b.position = Vec3::new(x, y, 0.0));
    s.register_bones(None);
}

const PASS: ([u8; 2], [u8; 2]) = ([87, 87], [40, 40]);
const STOP: ([u8; 2], [u8; 2]) = ([64, 127], [64, 0]);

fn curve(start: [u8; 2], end: [u8; 2]) -> mmd_scene::Curve {
    [start[0], start[1], end[0], end[1]]
}

/// «auto» MMD: сквозь ключ, где кость идёт дальше, — без остановки, на повороте и на краях — с остановкой.
#[test]
fn auto_smooths_written_keys_by_their_neighbours() {
    let mut s = studio();
    (s.classic, s.smooth) = (true, true);
    s.select_bone(0, false);
    let curves = |s: &Studio, frame: u32| s.model().unwrap().bones[0].get(frame).unwrap().value.curves;
    place(&mut s, 10, 1.0, 0.0);
    assert_eq!(curves(&s, 10), [curve(STOP.1, STOP.0), LINEAR, LINEAR, LINEAR], "первый ключ: плавно с обеих сторон");
    place(&mut s, 20, 2.0, 3.0);
    assert_eq!(curves(&s, 10)[0], curve(STOP.1, PASS.0), "прошлый ключ теперь проходят насквозь");
    assert_eq!(curves(&s, 20), [curve(PASS.1, STOP.0), curve(STOP.1, STOP.0), LINEAR, LINEAR]);
    assert_eq!(curves(&s, 10)[1], curve([20, 20], STOP.0), "по Y кость стояла, а теперь пошла");
    place(&mut s, 30, 1.0, 3.0);
    assert_eq!(curves(&s, 20)[0], curve(PASS.1, STOP.0), "назад — с остановкой");
    assert_eq!(curves(&s, 30), [curve(STOP.1, STOP.0), LINEAR, LINEAR, LINEAR]);
    // Ключ посередине меняет и следующий.
    place(&mut s, 25, 1.5, 3.0);
    assert_eq!((curves(&s, 25)[0], curves(&s, 30)[0]), (curve(STOP.1, PASS.0), curve(PASS.1, STOP.0)));
    // Удалили ключ — следующий сглажен заново.
    s.clear_key_selection();
    s.select_key(&[Channel::Bone(0)], 20, false);
    s.delete_selected_keys();
    assert_eq!((curves(&s, 10)[0], curves(&s, 25)[0]), (curve(STOP.1, PASS.0), curve(PASS.1, STOP.0)));
    // Убрали кадр, на котором он стоит, — то же самое.
    s.seek(25.0);
    s.shift_frames(RangeKind::AllBones, -1);
    assert_eq!(curves(&s, 29)[0], LINEAR, "от прошлого ключа кость больше не сдвигается");
    // Без «auto» у нового ключа прямые, а переписанный хранит свои.
    s.smooth = false;
    place(&mut s, 40, 9.0, 9.0);
    assert_eq!(curves(&s, 40), [LINEAR; 4]);
    let kept = curves(&s, 10);
    place(&mut s, 10, 5.0, 5.0);
    assert_eq!(curves(&s, 10), kept);
}

#[test]
fn auto_straightens_a_rewritten_camera_key() {
    let mut s = Studio::new();
    s.classic = true;
    s.register_camera(Some([[1, 2, 3, 4]; 6]));
    s.register_rows(None);
    assert_eq!(s.project.camera.get(0).unwrap().value.curves, [[1, 2, 3, 4]; 6]);
    s.smooth = true;
    s.register_rows(None);
    assert_eq!(s.project.camera.get(0).unwrap().value.curves, [LINEAR; 6]);
}

#[test]
fn a_pasted_pose_selects_its_bones_as_in_mmd() {
    let mut s = studio();
    s.select_bone(1, false);
    s.change_bones(|b| b.rotation = Quat::from_rotation_z(0.5));
    s.copy_pose();
    s.select_bone(3, false);
    s.paste_pose(true);
    assert_eq!(s.model().unwrap().selected, [false, false, false, true], "в новом виде выбор прежний");
    s.classic = true;
    s.paste_pose(true);
    let m = s.model().unwrap();
    assert_eq!((&m.selected[..], m.active), (&[false, false, true, false][..], 2));
}

#[test]
fn bones_are_reset_by_the_rules_of_mmd() {
    let mut pmx = asset().pmx.clone();
    pmx.bones.push(bone("蓋", -1, [1.0, 0.0, 0.0], MOVABLE));
    let mut s = Studio::new();
    s.add_model(Asset::new(PathBuf::from("C:/нет/два корня.pmx"), pmx));
    s.classic = true;
    let turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    s.select_bones(|_| true, false);
    let m = s.model_mut().unwrap();
    (m.now.bones[0].position, m.now.bones[0].rotation) = (Vec3::new(1.0, 2.0, 3.0), turn);
    m.now.bones[1].rotation = turn;
    s.reset_bones();
    let m = s.model().unwrap();
    assert_eq!((m.now.bones[0].position, m.now.bones[0].rotation), (Vec3::new(1.0, 0.0, 3.0), Quat::IDENTITY));
    assert_eq!(m.now.bones[1].rotation, Quat::IDENTITY);
    assert_eq!(m.now.bones[4].position, Vec3::new(1.0, 0.0, 3.0), "кость без родителя идёт за первой");
    assert_eq!(m.now.changed, [true, true, false, false, true]);
    // X и Z сброс у первой кости не трогает, и второй раз сдвигать её некуда.
    s.model_mut().unwrap().now.changed[0] = false;
    s.reset_bones();
    assert!(!s.model().unwrap().now.changed[0]);
    // Первая кость не выбрана и повёрнута: вторая без родителя встаёт вслед за ней.
    s.select_bone(4, false);
    let m = s.model_mut().unwrap();
    (m.now.bones[0].rotation, m.now.changed[4]) = (turn, false);
    s.reset_bones();
    let m = s.model().unwrap();
    assert!((m.now.bones[4].position - Vec3::new(0.0, 1.0, 3.0)).length() < 1e-6, "{}", m.now.bones[4].position);
    assert_eq!((m.now.bones[4].rotation, m.now.changed[4]), (turn, true));
}

/// После «unregisted» главной кости нет: вставлять ключи некуда.
#[test]
fn without_an_active_bone_nothing_is_pasted_onto_it() {
    let mut s = studio();
    s.classic = true;
    s.select_bone(1, false);
    s.seek(5.0);
    s.register_bones(None);
    s.select_key(&[Channel::Bone(1)], 5, false);
    s.copy_keys();
    s.select_unregistered();
    assert_eq!(s.model().unwrap().active, mmd_scene::NO_BONE);
    s.seek(9.0);
    s.paste_keys_onto_chosen();
    assert!(s.model().unwrap().bones.iter().all(|t| t.get(9).is_none()));
}

/// Кадр 0 убрали, и на него лёг ключ кадра 1: следующий за ним при «auto» сглаживается заново.
#[test]
fn auto_smooths_after_the_first_frame_is_removed() {
    let mut s = studio();
    s.select_bone(0, false);
    place(&mut s, 1, 1.0, 0.0);
    place(&mut s, 5, 3.0, 0.0);
    (s.classic, s.smooth) = (true, true);
    s.seek(0.0);
    s.shift_frames(RangeKind::AllBones, -1);
    let key = s.model().unwrap().bones[0].get(4).unwrap().value;
    assert_eq!((key.position.x, key.curves[0]), (3.0, curve(STOP.1, STOP.0)));
}

#[test]
fn bones_offered_to_the_camera_are_those_mmd_lists() {
    use mmd_format::pmd::{from_pmx, kind};
    let pmx = &asset().pmx;
    let (mut pmd, _) = from_pmx(pmx).unwrap();
    assert!(pmd.bones.len() >= 3);
    // Конец IK в списке есть, а скрытая кость и кость с долей поворота — нет.
    for (i, of) in [(0, kind::IK_TARGET), (1, kind::HIDDEN), (2, kind::INHERIT_RATIO)] {
        pmd.bones[i].kind = of;
    }
    let path = std::env::temp_dir().join(format!("sabi_listed_{}.pmd", std::process::id()));
    std::fs::write(&path, pmd.to_bytes()).unwrap();
    let asset = Asset::load(&path);
    std::fs::remove_file(&path).unwrap();
    let asset = asset.unwrap();
    let listed = asset.listed();
    assert_eq!([0, 1, 2].map(|b| listed.contains(&b)), [true, false, false]);
    // И «select all» MMD берёт те же кости: у конца IK есть своя строка на шкале.
    let mut s = Studio::new();
    s.add_model(asset);
    s.model_mut().unwrap().selected.fill(false);
    s.mark_visible_bones();
    assert_eq!(s.model().unwrap().selected[..3], [true, false, false]);
}

#[test]
fn the_shadow_range_is_not_cut() {
    let mut shadow = ShadowValue::default();
    for range in [8875.0, 12000.0, -500.0] {
        shadow.set_range(range);
        assert!((shadow.range() - range).abs() < 0.01, "{range}: {}", shadow.range());
    }
}

/// Кнопка «physics» MMD решает за все записанные кости с физикой, а остальных не касается.
#[test]
fn the_physics_button_is_written_into_keys() {
    let mut s = studio();
    let physical = s.model().unwrap().asset.physical.clone();
    let (led, free) = (physical.iter().position(|p| *p).unwrap(), physical.iter().position(|p| !*p).unwrap());
    let off = |s: &Studio, bone: usize, frame| s.model().unwrap().bones[bone].get(frame).unwrap().value.physics_off;
    for (frame, classic, button, wanted) in [(3, true, false, true), (4, true, true, false), (5, false, false, false)] {
        (s.classic, s.physics_button) = (classic, button);
        s.seek(frame as f32);
        s.model_mut().unwrap().now.bones[led].physics_off = false;
        s.select_bones(|_| true, false);
        s.register_bones(None);
        assert_eq!((off(&s, led, frame), off(&s, free, frame)), (wanted, false), "кадр {frame}");
        assert_eq!(s.model().unwrap().now.bones[led].physics_off, wanted);
    }
    // У кости без тела признак прежнего ключа остаётся (случаи phys3 и phys5 сверки с живой MMD), а новый ключ пишется без него,
    // что бы ни стояло в нынешней позе.
    (s.classic, s.physics_button) = (true, true);
    s.model_mut().unwrap().bones[free].set(7, BoneValue { physics_off: true, ..BoneValue::default() });
    for (frame, wanted) in [(7, true), (8, false)] {
        s.seek(frame as f32);
        s.model_mut().unwrap().now.bones[free].physics_off = !wanted;
        s.select_bones(|_| true, false);
        s.register_bones(None);
        assert_eq!(off(&s, free, frame), wanted, "кадр {frame}");
    }
}

/// Мать, центр, кость IK сбоку и скрученная кость с осью X.
fn handled() -> (Studio, Stage, Id) {
    let mut ik = bone("左足ＩＫ", -1, [3.0, 0.0, 0.0], MOVABLE | BoneFlags::IK.0);
    ik.ik.target = 4;
    let mut twist = bone("捩", 0, [0.0, 9.0, 0.0], PLAIN | BoneFlags::FIXED_AXIS.0);
    twist.fixed_axis = [1.0, 0.0, 0.0];
    let pmx = Pmx {
        bones: vec![
            bone("全ての親", -1, [0.0; 3], MOVABLE),
            bone("センター", 0, [0.0, 8.0, 0.0], MOVABLE),
            bone("腕", 1, [2.0, 12.0, 0.0], PLAIN),
            ik,
            bone("先", 0, [0.0, 1.0, 0.0], PLAIN),
            twist,
        ],
        ..Pmx::default()
    };
    let mut s = Studio::new();
    s.classic = true;
    let id = s.add_model(Asset::new(PathBuf::from("C:/нет/рукоятка.pmx"), pmx));
    let mut stage = Stage::new();
    stage.update(&s.project, PhysicsMode::Never, Staging::Jump);
    (s, stage, id)
}

fn choose(s: &mut Studio, bones: &[usize]) {
    s.frame_bones(bones, false);
    s.model_mut().unwrap().active = bones[0];
    s.model_mut().unwrap().now.changed.fill(false);
}

#[test]
fn the_handle_turns_the_active_bone_and_others_go_round_it() {
    let (mut s, stage, id) = handled();
    // Активна мать; с ней выбраны центр, рука и кость IK: центр и рука едут за матерью сами.
    choose(&mut s, &[0, 1, 2, 3]);
    s.turn_active(stage.pose(id).unwrap(), Vec3::Z, 90f32.to_radians());
    let now = &s.model().unwrap().now;
    assert_eq!(now.changed, [true, false, false, true, false, false]);
    for bone in [0, 3] {
        assert!(now.bones[bone].rotation.angle_between(Quat::from_rotation_z(90f32.to_radians())) < 1e-3);
    }
    assert_eq!(now.bones[0].position, Vec3::ZERO);
    assert!((now.bones[3].position - Vec3::new(-3.0, 3.0, 0.0)).length() < 1e-4, "обошла мать: {}", now.bones[3].position);
    // Кость с заданной осью крутится на весь угол вокруг неё, за что бы ни взялись.
    choose(&mut s, &[5]);
    s.turn_active(stage.pose(id).unwrap(), Vec3::Y, 0.5);
    assert!(s.model().unwrap().now.bones[5].rotation.angle_between(Quat::from_rotation_x(0.5)) < 1e-3);
}

/// Между выбранными костями есть невыбранная: дальняя едет за ближней к корню и второй раз
/// рукояткой не сдвигается и не крутится. MMD смотрит только на прямого родителя и ошибается.
#[test]
fn a_bone_behind_an_unchosen_one_is_carried_once() {
    let scene = || {
        let pmx = Pmx {
            bones: vec![
                bone("全ての親", -1, [0.0; 3], MOVABLE),
                bone("センター", 0, [0.0, 8.0, 0.0], MOVABLE),
                bone("グルーブ", 1, [2.0, 9.0, 0.0], MOVABLE),
            ],
            ..Pmx::default()
        };
        let mut s = Studio::new();
        s.classic = true;
        let id = s.add_model(Asset::new(PathBuf::from("C:/нет/цепочка.pmx"), pmx));
        let mut stage = Stage::new();
        stage.update(&s.project, PhysicsMode::Never, Staging::Jump);
        choose(&mut s, &[0, 2]);
        (s, stage, id)
    };
    let (mut s, mut stage, id) = scene();
    s.turn_active(stage.pose(id).unwrap(), Vec3::Z, 0.5);
    assert_eq!(s.model().unwrap().now.changed, [true, false, false]);
    stage.update(&s.project, PhysicsMode::Never, Staging::Jump);
    let wanted = Quat::from_rotation_z(0.5) * Vec3::new(2.0, 9.0, 0.0);
    assert!((stage.pose(id).unwrap().global[2].w_axis.truncate() - wanted).length() < 1e-3);

    let (mut s, mut stage, id) = scene();
    s.move_bones(stage.pose(id).unwrap(), Vec3::X, false);
    stage.update(&s.project, PhysicsMode::Never, Staging::Jump);
    assert!((stage.pose(id).unwrap().global[2].w_axis.truncate() - Vec3::new(3.0, 9.0, 0.0)).length() < 1e-3);
}

/// Чьи бы родители ни были повёрнуты, выбранные кости обходят активную как одно целое. MMD здесь ошибается.
#[test]
fn bones_go_round_the_active_one_under_turned_parents() {
    for (active, other) in [(1, 3), (3, 1)] {
        let (mut s, mut stage, id) = handled();
        let now = &mut s.model_mut().unwrap().now;
        now.bones[0].rotation = Quat::from_rotation_x(1.2);
        now.bones[other].rotation = Quat::from_rotation_y(0.7);
        stage.update(&s.project, PhysicsMode::Never, Staging::Jump);
        let places = |stage: &Stage| {
            let pose = stage.pose(id).unwrap();
            [active, other].map(|b| {
                let (_, turn, at) = pose.global[b].to_scale_rotation_translation();
                (turn, at)
            })
        };
        let [(from, centre), (other_from, other_at)] = places(&stage);
        choose(&mut s, &[active, other]);
        s.turn_active(stage.pose(id).unwrap(), Vec3::Z, 0.9);
        stage.update(&s.project, PhysicsMode::Never, Staging::Jump);
        let turn = Quat::from_rotation_z(0.9);
        let [(to, kept), (other_to, other_now)] = places(&stage);
        assert!((kept - centre).length() < 1e-4 && to.angle_between(turn * from) < 2e-3, "активная {active}");
        let wanted = centre + turn * (other_at - centre);
        assert!((other_now - wanted).length() < 1e-3, "активная {active}: {other_now} вместо {wanted}");
        assert!(other_to.angle_between(turn * other_from) < 2e-3, "активная {active}");
    }
}

#[test]
fn a_child_of_a_chosen_bone_is_moved_once() {
    let (mut s, stage, id) = handled();
    choose(&mut s, &[1, 0, 3]);
    let places = |s: &Studio| [0, 1, 3].map(|b| s.model().unwrap().now.bones[b].position.x);
    s.move_bones(stage.pose(id).unwrap(), Vec3::X, false);
    assert_eq!(places(&s), [1.0, 0.0, 1.0], "центр едет за матерью");
    assert!(!s.model().unwrap().now.changed[1]);
}

#[test]
fn a_press_takes_the_next_bone_and_a_box_decides_the_active_one() {
    let (mut s, ..) = handled();
    let state = |s: &Studio| (s.model().unwrap().selected_bones().collect::<Vec<_>>(), s.model().unwrap().active);
    choose(&mut s, &[1]);
    for next in [2, 4, 1, 2] {
        s.pick_bones(&[1, 2, 4], false);
        assert_eq!(state(&s), (vec![next], next));
    }
    s.pick_bones(&[], false);
    s.pick_bones(&[1, 2], true);
    assert_eq!(state(&s), (vec![1], 1));
    s.pick_bones(&[1], true);
    assert_eq!(state(&s), (vec![], NO_BONE));
    choose(&mut s, &[1]);
    s.frame_bones(&[0, 2], false);
    assert_eq!(s.model().unwrap().active, 1, "пока рамку тянут, активная прежняя");
    s.end_frame(false);
    assert_eq!(state(&s), (vec![0, 2], 0), "первая кость модели важнее");
    s.frame_bones(&[2, 3], false);
    s.end_frame(false);
    assert_eq!(state(&s), (vec![2, 3], NO_BONE));
    s.frame_bones(&[4], false);
    s.end_frame(false);
    assert_eq!(state(&s), (vec![4], 4));
}

/// Кадры ключей кости.
fn frames(s: &Studio, bone: usize) -> Vec<u32> {
    s.lane(Channel::Bone(bone)).unwrap().frames().map(|(f, _)| f).collect()
}

fn write_bone(s: &mut Studio, bone: usize, frame: u32, position: Vec3, rotation: Quat) {
    s.seek(frame as f32);
    s.select_bone(bone, false);
    s.change_bones(|b| (b.position, b.rotation) = (position, rotation));
    s.register_bones(None);
}

#[test]
fn every_bone_without_a_parent_takes_the_bias() {
    let (mut s, ..) = handled();
    for bone in [0, 1, 3] {
        write_bone(&mut s, bone, 5, Vec3::ZERO, Quat::IDENTITY);
    }
    s.clear_key_selection();
    s.select_key(&[Channel::Bone(0), Channel::Bone(1), Channel::Bone(3)], 5, false);
    s.bias_center(Vec3::X);
    let x = |b: usize| s.model().unwrap().bones[b].get(5).unwrap().value.position.x;
    assert_eq!([0, 1, 3].map(x), [1.0, 0.0, 1.0]);
}

#[test]
fn loaded_and_pasted_keys_are_fitted_to_their_bones() {
    let (mut s, ..) = handled();
    let (place, turn) = (Vec3::new(1.0, 2.0, 3.0), Quat::from_euler(glam::EulerRot::XYZ, 0.6, 0.4, 0.2));
    for bone in [1, 4, 5] {
        write_bone(&mut s, bone, 5, place, turn);
    }
    s.select_range(RangeKind::AllBones, 5, 5, false);
    let fitted = |s: &Studio, frame: u32| {
        let of = |b: usize| s.model().unwrap().bones[b].get(frame).unwrap().value;
        assert_eq!([1, 4, 5].map(|b| of(b).position), [place, Vec3::ZERO, Vec3::ZERO], "у конца IK и скрученной места нет");
        assert!(of(4).rotation.angle_between(turn) < 1e-3);
        let twist = of(5).rotation;
        assert!(twist.y.abs() + twist.z.abs() < 1e-6 && twist.x > 0.0, "{twist}");
        assert!((twist.w - turn.w).abs() < 1e-5, "угол прежний");
    };
    let vmd = model_vmd(s.model().unwrap()).unwrap();
    s.copy_keys();
    s.seek(20.0);
    s.paste_keys(false);
    fitted(&s, 20);
    let (mut t, ..) = handled();
    t.load_vmd(&vmd);
    fitted(&t, 0);
    // Ключ, что уже стоял, своё место сохраняет.
    write_bone(&mut t, 4, 0, Vec3::Y, Quat::IDENTITY);
    t.load_vmd(&vmd);
    assert_eq!(t.model().unwrap().bones[4].get(0).unwrap().value.position, Vec3::Y);
    // Отражённый ключ пишет место любой кости.
    s.seek(30.0);
    s.select_range(RangeKind::AllBones, 5, 5, false);
    s.copy_keys();
    s.paste_keys(true);
    assert_eq!(s.model().unwrap().bones[4].get(30).unwrap().value.position, Vec3::new(-1.0, 2.0, 3.0), "пары нет — кость та же");
}

#[test]
fn a_pose_from_a_file_turns_a_twist_bone_about_its_axis() {
    let (mut s, ..) = handled();
    s.select_bone(5, false);
    s.change_bones(|b| b.rotation = Quat::from_rotation_y(0.5));
    let vpd = s.save_vpd().unwrap();
    let (mut t, ..) = handled();
    t.load_vpd(&vpd);
    let turn = t.model().unwrap().now.bones[5].rotation;
    assert!(turn.y.abs() < 1e-6 && (turn.w - 0.25f32.cos()).abs() < 1e-5, "{turn}");
}

#[test]
fn a_loaded_motion_leaves_its_keys_selected() {
    let mut s = with_keys();
    s.select_key(&[Channel::Bone(1)], 5, false);
    let vmd = model_vmd(s.model().unwrap()).unwrap();
    s.select_range(RangeKind::All, 10, 10, false);
    s.seek(20.0);
    s.load_vmd(&vmd);
    assert_eq!(chosen(&s, Channel::Bone(1)), [20]);
    assert!(chosen(&s, Channel::Bone(0)).is_empty() && chosen(&s, Channel::Morph(0)).is_empty());
    // У сцены прежний выбор остаётся.
    let mut c = Studio::new();
    c.classic = true;
    c.seek(5.0);
    c.register_camera(None);
    c.clear_key_selection();
    c.select_key(&[Channel::Camera], 5, false);
    let vmd = camera_vmd(&c.project).unwrap();
    c.seek(10.0);
    c.load_vmd(&vmd);
    assert_eq!(chosen(&c, Channel::Camera), [5, 10]);
}

#[test]
fn unused_keys_are_found_by_the_rules_of_mmd() {
    let (mut s, ..) = handled();
    for bone in [2, 4] {
        for frame in [5, 10, 15, 20] {
            write_bone(&mut s, bone, frame, Vec3::ZERO, Quat::IDENTITY);
        }
    }
    s.model_mut().unwrap().bones[2].each(|f, _| f == 10, |k| k.value.physics_off = true);
    assert_eq!(s.delete_unused_keys(), 0);
    assert_eq!(frames(&s, 2), [0, 5, 10, 15, 20], "ключи вокруг смены физики нужны");
    s.model_mut().unwrap().bones[2].each(|_, _| true, |k| k.value.physics_off = false);
    assert_eq!(s.delete_unused_keys(), 3);
    assert_eq!(frames(&s, 2), [0, 20], "последний ключ остаётся");
    assert_eq!(frames(&s, 4), [0, 5, 10, 15, 20], "конец IK не трогается");
}

#[test]
fn lip_keys_moved_before_the_start_are_dropped() {
    let mut s = with_keys();
    s.seek(5.0);
    s.model_mut().unwrap().now.morphs[0] = 0.5;
    s.register_morph(0);
    s.shift_panel_keys(Panel::Eye, -5);
    let keys: Vec<(u32, f32)> = s.model().unwrap().morphs[0].keys().map(|(f, k)| (f, k.value)).collect();
    assert_eq!(keys, [(0, 0.0), (5, 0.0)]);
}

#[test]
fn stretching_by_the_rules_of_mmd_cuts_fractions_and_selects() {
    let mut s = studio();
    s.classic = true;
    for frame in [3, 7, 12] {
        write_bone(&mut s, 0, frame, Vec3::ONE, Quat::IDENTITY);
    }
    write_bone(&mut s, 1, 3, Vec3::ONE, Quat::IDENTITY);
    s.register_morph(0);
    s.stretch(1, 10, 1.0, true, true, true);
    assert_eq!(frames(&s, 0), [0, 3, 7, 12]);
    s.stretch(1, 10, 1.3, true, false, false);
    // 1+2,6; 1+7,8; 1+11,7+2.
    assert_eq!(frames(&s, 0), [0, 3, 8, 14]);
    assert_eq!((chosen(&s, Channel::Bone(0)), chosen(&s, Channel::Morph(0))), (vec![3, 8, 14], vec![]));
    s.stretch(0, 3, 2.0, true, true, false);
    assert_eq!(chosen(&s, Channel::Morph(0)), [0, 6]);
    assert!(chosen(&s, Channel::Bone(0)).is_empty(), "выбор остаётся за последними");
    // Ключи вставляются по тем же правилам, что из файла.
    let (mut s, ..) = handled();
    write_bone(&mut s, 4, 3, Vec3::ONE, Quat::IDENTITY);
    s.stretch(0, 3, 2.0, true, false, false);
    assert_eq!(s.model().unwrap().bones[4].get(6).unwrap().value.position, Vec3::ZERO);
}

#[test]
fn the_last_physical_bone_becomes_active() {
    let mut pmx = asset().pmx.clone();
    pmx.rigid_bodies.push(RigidBody { bone: 1, ..pmx.rigid_bodies[0].clone() });
    let mut s = Studio::new();
    s.add_model(Asset::new(PathBuf::from("C:/нет/два тела.pmx"), pmx));
    s.classic = true;
    s.select_bone(2, false);
    s.select_physical_bones();
    assert_eq!(s.model().unwrap().active, 3);
}

/// За местом кости в `.pmm` идёт «физика выключена», потом «не записана»: проверено на файле, сохранённом MMD.
#[test]
fn a_loose_pose_is_written_as_changed_and_not_as_physics_off() {
    let mut s = Studio::new();
    s.add_model(Asset::new("C:/нет/а.pmx".into(), limbs()));
    let m = s.model_mut().unwrap();
    m.now.changed[1] = true;
    m.now.bones[2].physics_off = true;
    let mut pmm = s.project.to_pmm(0, s.target);
    for bone in &mut pmm.models[0].bones_now {
        (bone.position, bone.rotation) = ([7.0; 3], [7.0; 4]);
    }
    let bytes = pmm.to_bytes();
    let place: Vec<u8> = [7.0f32; 7].iter().flat_map(|v| v.to_le_bytes()).collect();
    let flags: Vec<[u8; 2]> =
        (0..bytes.len() - 30).filter(|i| bytes[*i..].starts_with(&place)).map(|i| [bytes[i + 28], bytes[i + 29]]).collect();
    assert_eq!(flags[..3], [[0, 0], [0, 1], [1, 0]]);
}

/// Подвижной кости с заданной осью MMD внешнего родителя не даёт: лишняя строка сдвинула бы остальные.
#[test]
fn a_bone_with_a_fixed_axis_takes_no_outside_parent() {
    use mmd_format::pmx::BoneFlags;
    let mut pmx = limbs();
    for bone in &mut pmx.bones {
        bone.flags |= BoneFlags::MOVABLE | BoneFlags::VISIBLE;
    }
    let all = Asset::new("а.pmx".into(), pmx.clone()).parentable.clone();
    pmx.bones[all[1]].flags |= BoneFlags::FIXED_AXIS;
    let left = Asset::new("а.pmx".into(), pmx).parentable.clone();
    assert_eq!(left, [&all[..1], &all[2..]].concat());
}

/// Имя длиннее 15 байтов MMD обрывает посреди знака, и ключи скрытого конца не попадают на кость с коротким именем.
#[test]
fn a_cut_bone_name_does_not_become_the_name_of_its_neighbour() {
    let mut pmx = limbs();
    (pmx.bones[1].name, pmx.bones[2].name) = ("右前スカート裾".into(), "右前スカート裾先".into());
    let mut s = Studio::new();
    s.add_model(Asset::new("а.pmx".into(), pmx));
    let m = s.model_mut().unwrap();
    let turned = BoneValue { rotation: Quat::from_rotation_x(0.5), ..BoneValue::default() };
    m.bones[2].insert(0, mmd_scene::Key { value: turned, selected: true });
    m.bones[2].insert(9, mmd_scene::Key { value: turned, selected: true });
    let vmd = mmd_scene::model_vmd(s.model().unwrap()).unwrap();
    assert_eq!(vmd.bones[0].name.0[14], 0x90);
    s.load_vmd(&vmd);
    let keys = |s: &Studio, b: usize| s.model().unwrap().bones[b].keys().count();
    assert_eq!((keys(&s, 1), keys(&s, 2)), (1, 2));
    // Свои ключи скрытая кость из такого движения получает обратно.
    s.model_mut().unwrap().bones[2].retain(|_, _| false);
    s.load_vmd(&vmd);
    assert_eq!((keys(&s, 1), keys(&s, 2)), (1, 2));
}

#[test]
fn untouched_light_is_written_as_mmd_does() {
    assert_eq!(Studio::new().project.to_pmm(0, Target::Stage).light_now.color, [0.602; 3]);
}

/// Удалённый первый ключ камеры MMD возвращает к исходному месту, а угол обзора и «perspective» оставляет.
#[test]
fn a_removed_first_camera_key_keeps_its_lens_in_mmd() {
    for classic in [true, false] {
        let mut s = Studio::new();
        s.classic = classic;
        let value = CameraValue { target: Vec3::X, fov: 91.0, flat: true, ..CameraValue::default() };
        s.project.camera.set(0, value);
        s.select_range(RangeKind::One(Channel::Camera), 0, 0, false);
        s.delete_selected_keys();
        let left = &s.project.camera.get(0).unwrap().value;
        let lens = if classic { (91.0, true) } else { (30.0, false) };
        assert_eq!((left.target, (left.fov, left.flat)), (CameraValue::default().target, lens));
    }
}

#[test]
fn the_view_angle_of_scaled_camera_keys_is_whole_and_free() {
    let mut s = Studio::new();
    s.classic = true;
    s.seek(5.0);
    // Дробный ключ прежний вид сам не запишет, но он мог остаться от нового.
    s.project.camera.set(5, CameraValue { fov: 30.5, ..CameraValue::default() });
    let same = [(1.0, 0.0); 3];
    let fov = |s: &Studio| s.project.camera.get(5).unwrap().value.fov;
    s.select_range(RangeKind::One(Channel::Camera), 5, 5, false);
    s.scale_camera_keys(same, same, (1.0, 0.0), (1.0, 0.0));
    assert_eq!(fov(&s), 30.5);
    s.scale_camera_keys(same, same, (1.0, 0.0), (5.0, 0.0));
    assert_eq!(fov(&s), 152.0);
}

#[test]
fn keys_are_written_where_physics_holds_the_bone() {
    let mut s = studio();
    s.classic = true;
    let mut stage = Stage::new();
    stage.update(&s.project, PhysicsMode::OnOff, Staging::Jump);
    for _ in 0..30 {
        stage.update(&s.project, PhysicsMode::OnOff, Staging::Advance(1.0 / 60.0));
    }
    s.select_bone(3, false);
    let m = s.model().unwrap();
    assert!(stage.found(m, PhysicsMode::Never).is_empty());
    let found = stage.found(m, PhysicsMode::OnOff);
    let fallen = stage.pose(m.id).unwrap().global[3].w_axis.y - 16.0;
    assert!(fallen < -4.0 && (found[0].position.y - fallen).abs() < 1e-3);
    assert!((s.save_vpd_with(&found).unwrap().bones[0].translation[1] - fallen).abs() < 1e-3);
    assert_eq!(s.model().unwrap().now.bones[3].position, Vec3::ZERO, "запись в файл позу не меняет");
    s.take_found(&found);
    s.seek(0.0);
    s.take_found(&found);
    s.register_bones(None);
    assert!((s.model().unwrap().bones[3].get(0).unwrap().value.position.y - fallen).abs() < 1e-3);
    // Выключенную ключом физику считает только «anytime».
    s.change_bones(|b| b.physics_off = true);
    assert!(stage.found(s.model().unwrap(), PhysicsMode::OnOff).is_empty());
    assert_eq!(stage.found(s.model().unwrap(), PhysicsMode::Anytime).len(), 1);
}

/// Выбор по правилам MMD: морф, «select all» и «unregisted» меняют каждый только своё.
#[test]
fn choices_of_mmd_touch_only_their_own_rows() {
    let mut s = studio();
    s.classic = true;
    let m = s.model_mut().unwrap();
    (m.selected, m.active, m.show_row) = (vec![false, false, true, false], 2, true);
    s.light_morph(0);
    let m = s.model().unwrap();
    assert_eq!((m.selected.as_slice(), m.active, m.show_row), (&[false, false, true, false][..], 2, true));
    assert_eq!(m.morph_rows, [true]);
    let m = s.model_mut().unwrap();
    (m.active, m.now.changed[3]) = (mmd_scene::NO_BONE, true);
    s.mark_visible_bones();
    let m = s.model().unwrap();
    assert!(m.selected.iter().enumerate().all(|(b, on)| *on == (b == 2 || m.asset.bone_flag(b, mmd_format::pmx::BoneFlags::VISIBLE))));
    assert_eq!((m.active, m.show_row, m.morph_rows.as_slice()), (mmd_scene::NO_BONE, true, &[true][..]));
    s.select_unregistered();
    let m = s.model().unwrap();
    assert_eq!((m.selected.as_slice(), m.active), (&[false, false, false, true][..], mmd_scene::NO_BONE));
    assert!(m.show_row && m.morph_rows[0]);
}

/// Незаписанная сила тяжести и то, на чём было оставлено окно, возвращаются вместе с проектом.
#[test]
fn a_project_returns_gravity_and_the_window() {
    let mut pmm = Studio::new().project.to_pmm(0, Target::Stage);
    pmm.playback.gravity = mmd_format::pmm::GravityNow { acceleration: 3.5, noise: 7, direction: [1.0, 0.0, 0.0], noisy: 1 };
    (pmm.layout.panels, pmm.layout.timeline_width, pmm.playback.scroll) = ([0, 1, 0, 1, 1, 0], 321, 40);
    let opened = Project::from_pmm(&pmm, None, &mut |_| Resolution::Skip).unwrap();
    let now = opened.project.gravity_now;
    assert_eq!((now.acceleration, now.noise, now.direction, now.noisy), (3.5, 7, Vec3::X, true));
    assert_eq!(opened.project.gravity.at(0.0).acceleration, 9.8, "ключ остался прежним");
    assert_eq!((opened.desk.panels, opened.desk.wide, opened.desk.first), ([false, true, false, true, true, false], 321, 40));
    let mut again = opened.project.to_pmm(0, Target::Stage);
    opened.desk.put(&opened.project, &mut again);
    assert_eq!((again.layout, again.playback), (pmm.layout, pmm.playback));
}

/// Поза MMD — одни кости, а подписана она именем модели.
#[test]
fn a_pose_of_mmd_has_no_morphs() {
    for classic in [true, false] {
        let mut s = studio();
        s.classic = classic;
        s.select_bone(1, false);
        s.model_mut().unwrap().now.morphs[0] = 0.5;
        let mut vpd = s.save_vpd().unwrap();
        assert_eq!((vpd.model.as_str(), vpd.morphs.len()), if classic { ("проба.osm", 0) } else { ("проба.pmx", 1) });
        vpd.morphs = vec![("まばたき".into(), 1.0)];
        s.load_vpd(&vpd);
        assert_eq!(s.model().unwrap().now.morphs[0], if classic { 0.5 } else { 1.0 });
    }
}

#[test]
fn an_edit_by_the_rules_of_mmd_rereads_only_what_is_edited() {
    for classic in [true, false] {
        let mut s = studio();
        let first = s.model().unwrap().id;
        let second = s.add_model(asset());
        s.classic = classic;
        s.project.settings.tracking = true;
        for m in &mut s.project.models {
            m.now.bones[0].position.y = 3.0;
        }
        s.project.camera_now.distance = -7.0;
        s.project.light_now.color = Vec3::X;
        let height = |s: &Studio, id| s.project.model(id).unwrap().now.bones[0].position.y;
        s.refresh();
        assert_eq!((height(&s, first), height(&s, second)), (if classic { 3.0 } else { 0.0 }, 0.0));
        assert_eq!(s.project.camera_now.distance == -7.0, classic);
        // Кадр у камеры не трогает свет, и наоборот.
        s.set_target(Target::Stage);
        for (row, kept) in [(Channel::Camera, [false, true]), (Channel::Light, [true, false])] {
            s.project.camera_now.distance = -7.0;
            s.project.light_now.color = Vec3::X;
            s.project.shadow_now.distance = 1.0;
            s.shift_frames(RangeKind::One(row), 1);
            let p = &s.project;
            let now = [p.camera_now.distance == -7.0, p.light_now.color == Vec3::X];
            assert_eq!(now, if classic { kept } else { [false; 2] }, "{row:?}");
            assert_eq!(p.shadow_now.distance == 1.0, classic);
        }
    }
}

#[test]
fn bodies_of_the_remaining_models_keep_moving() {
    let mut s = studio();
    let first = s.model().unwrap().id;
    let second = s.add_model(asset());
    s.project.models[1].now.bones[0].position.x = 30.0;
    let mut stage = Stage::new();
    let mode = s.project.settings.physics;
    let step = |stage: &mut Stage, s: &Studio| stage.update(&s.project, mode, Staging::Advance(1.0 / 60.0));
    stage.update(&s.project, mode, Staging::Jump);
    (0..20).for_each(|_| step(&mut stage, &s));
    let place = |stage: &Stage| stage.body(second, 0).unwrap().w_axis.truncate();
    let before = place(&stage);
    step(&mut stage, &s);
    let speed = place(&stage).y - before.y;
    assert!(speed < -0.1, "падает: {speed}");
    for change in [true, false] {
        if change {
            s.project.order.reverse();
        } else {
            s.remove_model(first);
        }
        let before = place(&stage);
        step(&mut stage, &s);
        let moved = place(&stage) - before;
        assert!(moved.y < speed * 0.9 && moved.y > speed * 3.0 && moved.x.abs() < 0.5, "{moved} после {speed}");
    }
}

/// Ключ, выключивший физику волос одной модели, не останавливает волосы другой.
#[test]
fn switching_physics_of_a_bone_keeps_other_bodies_moving_in_mmd() {
    for classic in [true, false] {
        let mut s = studio();
        let first = s.model().unwrap().id;
        let second = s.add_model(asset());
        let mut stage = Stage::new();
        stage.classic = classic;
        let step = |stage: &mut Stage, s: &Studio| stage.update(&s.project, PhysicsMode::OnOff, Staging::Advance(1.0 / 60.0));
        let height = |stage: &Stage, model| stage.body(model, 0).unwrap().w_axis.y;
        stage.update(&s.project, PhysicsMode::OnOff, Staging::Jump);
        (0..20).for_each(|_| step(&mut stage, &s));
        let before = height(&stage, second);
        step(&mut stage, &s);
        let speed = height(&stage, second) - before;
        assert!(speed < -0.1, "падает: {speed}");
        for off in [true, false] {
            s.project.model_mut(first).unwrap().now.bones[3].physics_off = off;
            let before = height(&stage, second);
            step(&mut stage, &s);
            let moved = height(&stage, second) - before;
            assert_eq!(moved < speed * 0.9, classic, "физика выключена: {off}, прежний вид: {classic}, {moved} после {speed}");
        }
        assert!(height(&stage, first) > 16.0, "тело вернулось к кости и только начало падать");
    }
}

/// Между ключами аксессуара MMD ведёт плавно только размер и непрозрачность, дальность тени держит, а дрожание
/// притяжения считает целыми числами.
#[test]
fn what_mmd_holds_between_keys_does_not_glide() {
    let mut s = studio();
    s.target = Target::Stage;
    let id = s.project.add_accessory(asset());
    let far = PlaceValue { opacity: 0.0, position: Vec3::X, rotation: Vec3::Y, scale: 3.0, ..PlaceValue::default() };
    s.project.accessory_mut(id).unwrap().track.set(10, far);
    s.project.shadow.set(0, ShadowValue { mode: 1, distance: 0.0 });
    s.project.shadow.set(10, ShadowValue { mode: 2, distance: 1.0 });
    s.project.gravity.set(0, GravityValue { noise: 10, ..GravityValue::default() });
    s.project.gravity.set(10, GravityValue { noise: 3, acceleration: 19.8, ..GravityValue::default() });
    for (classic, place, distance, noise) in [(true, 0.0, 0.0, 7), (false, 0.5, 0.5, 10)] {
        s.classic = classic;
        for play in [false, true] {
            if play {
                s.play_to(5.0, false)
            } else {
                s.seek(5.0)
            }
            let now = s.project.accessories[0].now;
            assert_eq!((now.position.x, now.rotation.y), (place, place));
            assert_eq!((now.opacity, now.scale), (0.5, 2.0));
            assert_eq!((s.project.shadow_now.mode, s.project.shadow_now.distance), (1, distance));
            assert_eq!(s.project.gravity_now.noise, noise);
            assert!((s.project.gravity_now.acceleration - 14.8).abs() < 1e-4);
        }
    }
    s.classic = true;
    s.seek(10.0);
    assert_eq!(s.project.accessories[0].now, far);
}

#[test]
fn keys_of_a_hidden_bone_are_kept_but_not_played() {
    let mut pmx = asset().pmx.clone();
    pmx.bones[1].flags = BoneFlags(PLAIN & !BoneFlags::VISIBLE.0);
    let mut s = Studio::new();
    s.add_model(Asset::new("C:/нет/скрытая.pmx".into(), pmx));
    let away = BoneValue { rotation: Quat::from_rotation_z(1.0), ..BoneValue::default() };
    s.model_mut().unwrap().bones[1].set(10, away);
    s.seek(10.0);
    assert_eq!(s.model().unwrap().now.bones[1], away);
    s.seek(0.0);
    s.classic = true;
    s.seek(10.0);
    assert_eq!(s.model().unwrap().now.bones[1], BoneValue::default());
    s.play_to(5.0, true);
    assert_eq!(s.model().unwrap().now.bones[1], BoneValue::default());
    assert!(s.model().unwrap().bones[1].get(10).is_some());
    // Что пришло как нынешнее, остаётся.
    s.model_mut().unwrap().now.bones[1] = away;
    s.seek(3.0);
    assert_eq!(s.model().unwrap().now.bones[1], away);
    // И после правки ключей тоже.
    s.refresh();
    assert_eq!(s.model().unwrap().now.bones[1], away);
}

/// Кость, сменившая внешнего родителя между ключами, держится прежнего ключа, а с кадра смены встаёт на следующий.
#[test]
fn a_bone_does_not_glide_over_a_change_of_its_outside_parent() {
    let mut s = studio();
    let other = s.project.add_model(asset());
    let at = |x: f32| BoneValue { position: Vec3::X * x, rotation: Quat::from_rotation_z(x / 10.0), ..BoneValue::default() };
    let hand = Outer::Bone(BoneRef { model: other, bone: 1 });
    let m = s.model_mut().unwrap();
    for (frame, x) in [(0, 0.0), (10, 1.0), (20, 5.0), (30, 7.0)] {
        m.bones[0].set(frame, at(x));
    }
    let show = |parent| ShowValue { visible: true, parents: vec![parent], ..ShowValue::default() };
    m.show.set(5, show(Outer::Own));
    m.show.set(15, show(hand));
    m.show.set(17, show(hand));
    m.show.set(30, show(Outer::World));
    let place = |s: &mut Studio, frame: f32| {
        s.seek(frame);
        let sought = s.model().unwrap().now.bones[0];
        s.play_to(frame, true);
        assert_eq!(s.model().unwrap().now.bones[0], sought, "{frame}");
        sought.position.x
    };
    s.classic = true;
    assert!((place(&mut s, 5.0) - 0.5).abs() < 1e-3, "запись показа без смены родителя не мешает");
    assert_eq!([10.0, 14.5, 15.0, 17.5, 20.0].map(|f| place(&mut s, f)), [1.0, 1.0, 5.0, 5.0, 5.0]);
    assert_eq!([21.0, 29.0, 30.0, 40.0].map(|f| place(&mut s, f)), [5.0, 5.0, 7.0, 7.0], "смена на самом ключе держит прежний");
    // Ключей после смены больше нет.
    s.model_mut().unwrap().show.set(35, show(hand));
    assert_eq!([34.0, 35.0, 50.0].map(|f| place(&mut s, f)), [7.0, 0.0, 0.0]);
    assert_eq!(s.model().unwrap().now.bones[0].rotation, Quat::IDENTITY);
    s.classic = false;
    assert!((place(&mut s, 15.0) - 3.0).abs() < 1e-3, "новый вид ведёт кость, как вёл");
}

/// Кость, у которой следующий ключ выключает физику, отпускается сразу и идёт из позы, где её держала физика.
#[test]
fn a_bone_leaves_physics_from_where_it_was_held() {
    let fallen = |classic: bool, mode: PhysicsMode| {
        let (mut s, mut stage) = (studio(), Stage::new());
        s.classic = classic;
        s.project.settings.physics = mode;
        let off = BoneValue { physics_off: true, ..BoneValue::default() };
        s.model_mut().unwrap().bones[3].set(10, BoneValue::default());
        s.model_mut().unwrap().bones[3].set(20, off);
        stage.update(&s.project, mode, Staging::Jump);
        for _ in 0..30 {
            stage.update(&s.project, mode, Staging::Advance(1.0 / 60.0));
        }
        stage.remember(&mut s.project, mode);
        let y = stage.pose(s.model().unwrap().id).unwrap().global[3].w_axis.y - 16.0;
        assert!(y < -4.0);
        (s, y)
    };
    let hair = |s: &Studio| s.model().unwrap().now.bones[3];
    for mode in [PhysicsMode::OnOff, PhysicsMode::Trace] {
        let (mut s, y) = fallen(true, mode);
        s.play_to(9.5, true);
        assert!(!hair(&s).physics_off, "до ключа физика работает");
        s.play_to(10.5, true);
        assert!(hair(&s).physics_off);
        assert!((hair(&s).position.y - y * 0.95).abs() < 1e-2, "{} из {y}", hair(&s).position.y);
        s.play_to(15.0, true);
        assert!((hair(&s).position.y - y * 0.5).abs() < 1e-2);
        s.play_to(20.0, true);
        assert_eq!((hair(&s).position, hair(&s).physics_off), (Vec3::ZERO, true));
    }
    // На месте так делает только «trace», и на самом ключе кость уже отпущена.
    let (mut s, y) = fallen(true, PhysicsMode::Trace);
    s.seek(10.0);
    assert!(hair(&s).physics_off && (hair(&s).position.y - y).abs() < 1e-3);
    s.seek(15.0);
    assert!((hair(&s).position.y - y * 0.5).abs() < 1e-2);
    for (classic, mode) in [(true, PhysicsMode::OnOff), (false, PhysicsMode::Trace)] {
        let (mut s, _) = fallen(classic, mode);
        s.seek(15.0);
        assert_eq!((hair(&s).position, hair(&s).physics_off), (Vec3::ZERO, false));
    }
    let (mut s, _) = fallen(false, PhysicsMode::OnOff);
    s.play_to(15.0, true);
    assert!(!hair(&s).physics_off, "новый вид отпускает на самом ключе");
}

/// После прыжка на кадр MMD трижды ставит тела на кости: волосы почти не успевают упасть.
#[test]
fn hair_hardly_falls_after_a_jump() {
    let fallen = |classic: bool| {
        let (s, mut stage) = (studio(), Stage::new());
        stage.classic = classic;
        stage.update(&s.project, PhysicsMode::OnOff, Staging::Jump);
        16.0 - stage.pose(s.model().unwrap().id).unwrap().global[3].w_axis.y
    };
    let (old, new) = (fallen(true), fallen(false));
    assert!(old > 0.0 && old < 0.04 && new > 0.2, "{old} {new}");
}

/// Новый ключ показа из движения начинается с исходного, а стоявший хранит то, чего в файле нет.
#[test]
fn a_show_key_of_a_motion_starts_afresh() {
    let mut pmx = asset().pmx.clone();
    pmx.bones[2].flags = BoneFlags(MOVABLE | BoneFlags::IK.0);
    let mut s = Studio::new();
    s.add_model(Asset::new("C:/нет/ик.pmx".into(), pmx));
    let other = s.project.add_model(asset());
    let m = s.model_mut().unwrap();
    let parents = vec![Outer::Bone(BoneRef { model: other, bone: 0 }); m.asset.parentable.len()];
    let held = ShowValue { visible: true, ik: vec![false], parents, root: Outer::World };
    m.show.set(0, held.clone());
    let key = |frame| mmd_format::vmd::IkKey { frame, visible: 0, states: vec![] };
    let vmd = Vmd { ik: Some(vec![key(0), key(5)]), ..Vmd::default() };
    for (classic, ik, attached) in [(false, false, true), (true, true, false)] {
        s.classic = classic;
        s.model_mut().unwrap().show.remove(5);
        s.load_vmd(&vmd);
        let show = |frame| s.model().unwrap().show.get(frame).unwrap().value.clone();
        assert_eq!(show(0), ShowValue { visible: false, ..held.clone() });
        assert_eq!((show(5).visible, show(5).ik[0], show(5).parents[0] != Outer::Own), (false, ik, attached));
    }
}

/// Непрозрачность в проекте — целые проценты. MMD отбрасывает дробь и теряет процент при каждом сохранении.
#[test]
fn opacity_is_rounded_to_whole_percents() {
    let mut s = Studio::new();
    let id = s.project.add_accessory(asset());
    let look = |project: &Project| project.to_pmm(0, Target::Stage).accessories[0].now.look;
    for (opacity, percent) in [(0.557, 56), (1.0, 100), (0.0, 0), (0.999, 100)] {
        s.project.accessory_mut(id).unwrap().now.opacity = opacity;
        assert_eq!(look(&s.project), (100 - percent) << 1 | 1, "{opacity}");
    }
    let folder = std::env::temp_dir().join(format!("sabi-opacity-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("a.x");
    std::fs::write(&file, "xof 0303txt 0032\nMesh { 3; 0;0;0;, 0;1;0;, 1;0;0;; 1; 3;0,1,2;; }\n").unwrap();
    let mut s = Studio::new();
    s.project.add_accessory(Asset::load(&file).unwrap());
    let mut pmm = s.project.to_pmm(0, Target::Stage);
    let changed = |n: &u8| {
        pmm.accessories[0].now.look = n << 1;
        let project = Project::from_pmm(&pmm, None, &mut |_| Resolution::Cancel).unwrap().project;
        look(&project) != n << 1
    };
    // У MMD 59 % и 53 % становятся 58 и 52: 0,59 × 100 в его числах чуть меньше пятидесяти девяти.
    assert_eq!((0..=100u8).find(changed), None);
    std::fs::remove_dir_all(&folder).unwrap();
}

/// Кривая каждой дорожки берётся из своей строки таблицы; в файлах самого MMD это одно и то же.
#[test]
fn curves_of_a_motion_are_read_by_rows() {
    let curves = [[1, 2, 3, 4], [5, 6, 7, 8], [9, 10, 11, 12], [13, 14, 15, 16]];
    let mut key = mmd_format::vmd::BoneKey {
        name: mmd_format::text::FixedText::new("左腕"),
        frame: 0,
        position: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        interpolation: mmd_format::vmd::BoneKey::pack(curves, true),
    };
    assert_eq!((key.curves(), key.curves_by_rows()), (curves, curves));
    (0..4).for_each(|n| key.interpolation[16 + n * 4] = 40);
    let vmd = Vmd { bones: vec![key], ..Vmd::default() };
    for (classic, second) in [(true, [40; 4]), (false, curves[1])] {
        let mut s = studio();
        s.classic = classic;
        s.load_vmd(&vmd);
        let read = s.model().unwrap().bones[1].get(0).unwrap().value.curves;
        assert_eq!(read, [curves[0], second, curves[2], curves[3]]);
    }
}

/// Аксессуар из `.vac` MMD зовёт файлом `.x` вместе с подпапкой и слушает строку о тени; у самого `.x` тени нет.
#[test]
fn a_new_accessory_has_the_shadow_of_mmd() {
    let vac = |shadow| Vac {
        name: "ネギ".into(),
        model: "sub\\negi.x".into(),
        file: PathBuf::new(),
        scale: 1.0,
        position: Vec3::ZERO,
        rotation: Vec3::ZERO,
        bone: String::new(),
        shadow,
    };
    for (classic, vac, name, shadow) in [
        (true, None, "проба.pmx", false),
        (true, Some(vac(true)), "sub\\negi.x", true),
        (true, Some(vac(false)), "sub\\negi.x", false),
        (false, None, "проба.pmx", true),
        (false, Some(vac(false)), "ネギ", true),
    ] {
        let mut s = Studio::new();
        s.classic = classic;
        let id = s.bring_accessory(asset(), vac.as_ref());
        let a = s.project.accessory(id).unwrap();
        assert_eq!((a.name.as_str(), a.now.shadow, a.track.at(0.0).shadow), (name, shadow, shadow));
    }
}

/// Рывок головы рвал цепочку волос на запертых соединениях, и она оставалась лежать на полу.
#[test]
fn a_jerk_does_not_tear_a_chain_of_hair() {
    let ball = |n: usize| RigidBody {
        bone: if n == 0 { 0 } else { -1 },
        position: [0.0, 16.0 - 0.4 * n as f32, 0.0],
        size: [0.3; 3],
        mass: 1.0,
        linear_damping: 1.0,
        angular_damping: 1.0,
        collision_mask: 0,
        mode: if n == 0 { BodyMode::Static } else { BodyMode::Dynamic },
        ..Default::default()
    };
    let joint = |a: i32, b: i32| Joint { body_a: a, body_b: b, position: [0.0, 16.2 - 0.4 * a.max(b) as f32, 0.0], ..Joint::default() };
    let hair: Vec<Joint> = (1..12).map(|n| joint(n - 1, n)).collect();
    // Бывает и наоборот: вторым в соединении записано тело, которое ведёт кость.
    for (classic, joints, count) in [(true, hair.clone(), 12), (false, hair, 12), (true, vec![joint(1, 0)], 2)] {
        let pmx = Pmx { rigid_bodies: (0..count).map(ball).collect(), joints, ..asset().pmx.clone() };
        let mut s = Studio::new();
        s.classic = classic;
        let id = s.add_model(Asset::new(PathBuf::from("C:/нет/волосы.pmx"), pmx));
        let mut stage = Stage::new();
        stage.classic = classic;
        stage.update(&s.project, PhysicsMode::Anytime, Staging::Jump);
        for frame in 0..60 {
            s.model_mut().unwrap().now.bones[0].position = Vec3::X * if frame / 10 % 2 == 0 { 30.0 } else { 0.0 };
            stage.update(&s.project, PhysicsMode::Anytime, Staging::Advance(1.0 / 60.0));
            let place = |body| stage.body(id, body).unwrap().w_axis;
            let head = s.model().unwrap().now.bones[0].position.x;
            assert!((place(0).x - head).abs() < 1e-3, "кадр {frame}: тело головы ушло с кости");
            for n in 1..count {
                let gap = place(n - 1).distance(place(n)) - 0.4;
                assert!(gap < 2.1, "кадр {frame}, звено {n}: разрыв {gap}, вид MMD: {classic}");
            }
        }
    }
}
