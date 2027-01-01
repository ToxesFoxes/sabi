//! Кадр сцены с эффектами: модели и аксессуары уходят в движок MME, а готовая картинка — в обычный вид.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui;
use mmd_scene::{Asset, Id, PlaceValue, Project, Stage};
use pmx_effect::{Check, Cloth, Compiler, Control, Effect, Engine, Failure, Frame, Look, Object, Order, Paint, Pointer, Ruled, Table};
use pmx_render::glam::{Mat4, Vec3};
use pmx_render::{Lens, MeshVertex, PrepareOptions, TextureImage, TextureKey};

use crate::backdrop::Backs;
use crate::cast::{Cast, Shown};
use crate::effects::{Answer, Effects, Tab, bring, file_name, objects, told};

/// Аксессуар в MMD вдесятеро больше своего файла, и эффекты видят этот размер в его матрице.
const ACCESSORY: f32 = 10.0;

/// Кадры чаще этого считаются идущими подряд.
const STREAM: Duration = Duration::from_millis(60);

/// Что о фигуре уже знает движок.
struct Sent {
    asset: Arc<Asset>,
    vertices: u64,
    paint: u64,
}

struct Loaded {
    effect: Result<Rc<Effect>, String>,
}

/// Как собирать эффекты в этом кадре.
struct Build {
    compiler: Arc<Compiler>,
    wake: pmx_effect::Wake,
    /// Дождаться готовых: для записи и снимков.
    wait: bool,
    /// Уже собраны заново: прежние пора заменить.
    old: HashSet<PathBuf>,
}

/// Что видно на текстурах `screen.bmp`.
enum Screen {
    /// Прошлый кадр: он остаётся в видеокарте.
    Frame,
    /// Видео с фона.
    Film(TextureImage),
}

type Image = (Id, Arc<Asset>, TextureKey, Option<TextureImage>);

pub struct Live {
    engine: Option<Engine>,
    /// Почему движка нет.
    failed: Option<String>,
    problem: Option<String>,
    /// Эффекты по файлам. Эффект всего кадра у каждого объекта свой: у него свои картинки.
    loaded: HashMap<(PathBuf, Option<Id>), Loaded>,
    checked: Option<Instant>,
    /// Изменились на диске, но новая сборка ещё не готова.
    aged: HashSet<PathBuf>,
    /// Сколько эффектов ещё собирается в стороне.
    pub building: usize,
    /// Какие эффекты назначены каждому объекту.
    owners: HashMap<Id, Vec<PathBuf>>,
    /// Что объекты приносят в основной кадр сами: это спрашивает правило `main_default` сторонних кадров.
    brought: HashMap<Id, (Arc<Asset>, Table<Id>)>,
    sent: HashMap<Id, Sent>,
    images: (Sender<Image>, Receiver<Image>),
    /// Сколько картинок ещё читается.
    pub pending: usize,
    cloths: HashMap<usize, u64>,
    screen: Option<Screen>,
    started: Instant,
    /// Когда и для какого окна рисовался прошлый кадр.
    drawn: Option<(Instant, Option<usize>)>,
    last: f32,
    motion: f32,
    pub pointer: Pointer,
    /// Сообщения, которые ещё не показаны; у незагрузившегося эффекта — с его файлом.
    pub news: Vec<(Option<PathBuf>, String)>,
    /// Строки журнала, которых в нём ещё нет.
    pub story: String,
    /// Картинка меняется сама, даже когда сцена стоит.
    pub moves: bool,
}

impl Default for Live {
    fn default() -> Self {
        Self {
            engine: None,
            failed: None,
            problem: None,
            loaded: HashMap::new(),
            checked: None,
            building: 0,
            aged: HashSet::new(),
            owners: HashMap::new(),
            brought: HashMap::new(),
            sent: HashMap::new(),
            images: channel(),
            pending: 0,
            cloths: HashMap::new(),
            screen: None,
            started: Instant::now(),
            drawn: None,
            last: 0.0,
            motion: 0.0,
            pointer: Pointer::default(),
            news: Vec::new(),
            story: String::new(),
            moves: false,
        }
    }
}

/// Отвечает эффекту, где объект или его кость: `CONTROLOBJECT`.
type Asker<'a> = Box<dyn Fn(&str) -> Option<Control> + 'a>;

/// Сцена, какой её сейчас видно.
pub struct Scene<'a> {
    pub cast: &'a Cast,
    pub project: &'a Project,
    pub stage: &'a Stage,
    pub backs: &'a Backs,
    /// Номер окна вида.
    pub slot: Option<usize>,
    pub lens: Lens,
    pub shown: Shown,
    pub size: [u32; 2],
    /// Кадр движения и идёт ли проигрывание или запись: тогда часы эффектов идут вместе с движением.
    pub frame: f32,
    pub running: bool,
    /// Дождаться всех картинок: для записи и снимков.
    pub wait: bool,
    pub smooth: bool,
    /// Собирать изменившиеся эффекты заново.
    pub reload: bool,
    /// Какие техники эффектов брать.
    pub check: Check,
    pub options: PrepareOptions,
}

impl Live {
    fn effect(&self, path: &Path, id: Option<Id>) -> Option<&Rc<Effect>> {
        let own = id.and_then(|id| self.loaded.get(&(path.to_owned(), Some(id))));
        own.or_else(|| self.loaded.get(&(path.to_owned(), None)))?.effect.as_ref().ok()
    }

    /// Когда выполняется эффект, если он уже собран.
    pub fn order(&self, path: &Path) -> Option<Order> {
        self.effect(path, None).map(|e| e.order)
    }

    pub fn is_scene(&self, path: &Path) -> bool {
        self.order(path).is_some_and(|order| order != Order::Object)
    }

    pub fn asides(&self, path: &Path) -> Vec<(String, String)> {
        let of = |e: &Rc<Effect>| e.asides().map(|(name, plan)| (name.to_owned(), plan.about.clone())).collect();
        self.effect(path, None).map(of).unwrap_or_default()
    }

    fn plan(&self, owner: Id, target: &str) -> Option<&pmx_effect::OffscreenPlan> {
        let paths = self.owners.get(&owner)?;
        paths.iter().filter_map(|p| self.effect(p, None)).find_map(|e| e.asides().find(|(t, _)| *t == target)).map(|(_, plan)| plan)
    }

    /// Правила стороннего кадра, как они записаны в эффекте.
    pub fn rules(&self, owner: Id, target: &str) -> Option<String> {
        self.plan(owner, target).map(|plan| plan.text(crate::mapping::short))
    }

    /// Что эффект с таким сторонним кадром сам велит делать с объектом.
    pub fn rule(&self, owner: Id, target: &str, id: Id, name: &str, part: Option<usize>) -> Option<Answer> {
        Some(match self.plan(owner, target)?.pick(name, owner == id) {
            Ruled::Hidden => Answer { hidden: true, ..Answer::default() },
            Ruled::With(paint) => Answer { effect: paint.effects().first().map(|e| e.path.clone()), ..Answer::default() },
            Ruled::Main => self.brought.get(&id).and_then(|(_, table)| told(table, id, part)).unwrap_or_default(),
        })
    }

    /// Сторонние кадры, где правило `main_default` спрашивает о том, что объекты принесли сами.
    fn asking(&self) -> impl Iterator<Item = (Id, String)> + '_ {
        let of = |id: Id, path: &PathBuf| {
            let plans = self.effect(path, None).into_iter().flat_map(|e| e.asides());
            plans.filter(|(_, plan)| plan.asks_main()).map(|(target, _)| (id, target.to_owned())).collect::<Vec<_>>()
        };
        self.owners.iter().flat_map(move |(id, paths)| paths.iter().flat_map(move |p| of(*id, p)))
    }

    /// Вспомнить, что принесли сами объекты, если об этом кто-нибудь спрашивает.
    fn recall(&mut self, all: &[(Id, &Arc<Asset>)], default: Option<&PathBuf>) {
        if self.asking().next().is_none() {
            return self.brought.clear();
        }
        self.brought.retain(|id, (was, _)| all.iter().any(|(other, asset)| other == id && Arc::ptr_eq(was, asset)));
        for (id, asset) in all {
            let (_, table) = self.brought.entry(*id).or_insert_with(|| {
                let mut table = Table::default();
                bring(&mut table, *id, asset);
                ((*asset).clone(), table)
            });
            table.default = default.cloned();
        }
    }

    pub fn files(&self) -> Vec<PathBuf> {
        self.loaded.keys().map(|(path, _)| path.clone()).collect()
    }

    /// Всё, что не удалось: сам движок и каждый эффект.
    /// Движок работает или ещё не пробовал.
    pub fn is_well(&self) -> bool {
        self.failed.is_none() && self.problem.is_none()
    }

    pub fn problems(&self) -> Vec<String> {
        let mut out: Vec<String> = self.failed.iter().chain(&self.problem).cloned().collect();
        let mut files: Vec<_> = self.loaded.iter().filter(|((_, id), _)| id.is_none()).collect();
        files.sort_by_key(|((path, _), _)| path);
        for ((path, _), loaded) in files {
            let name = crate::files::name(path);
            match &loaded.effect {
                Ok(effect) => out.extend(effect.problems.iter().map(|p| format!("{name}: {p}"))),
                Err(e) => out.push(format!("{name}: {e}")),
            }
        }
        out.iter().map(|p| crate::i18n::dynamic(p)).collect()
    }

    /// Собран ли эффект объекта.
    pub fn is_loaded(&self, path: &Path, id: Id) -> bool {
        self.effect(path, Some(id)).is_some()
    }

    /// Код эффекта объекта словами.
    pub fn code(&self, path: &Path, id: Id) -> Option<String> {
        self.engine.as_ref()?.disassemble(self.effect(path, Some(id))?)
    }

    /// Выбросить эффекты, которые больше никому не назначены.
    pub fn unload(&mut self, used: impl Fn(&(PathBuf, Option<Id>)) -> bool) {
        let mut gone: Vec<_> = self.loaded.extract_if(|key, _| !used(key)).filter(|(_, l)| l.effect.is_ok()).map(|(key, _)| key).collect();
        gone.sort();
        for (path, _) in gone {
            self.story += &format!("Unload effect file: {}\n\n", path.display());
        }
    }

    /// Загрузить эффект, если его ещё нет или файл изменился.
    fn load(&mut self, path: &Path, id: Option<Id>, build: &Build) {
        let Some(engine) = &self.engine else { return };
        let key = (path.to_owned(), id);
        // Большие эффекты собираются долго: пока новый не готов, рисует прежний или обычный вид.
        if self.loaded.contains_key(&key) && !build.old.contains(path) || !build.wait && !build.compiler.ready(path, &build.wake) {
            return;
        }
        sabi_ui::crash::note(format!("эффект {}", path.display()));
        let effect = engine.load(path);
        if self.loaded.get(&key).is_some_and(|l| l.effect.is_ok()) {
            self.story += &format!("Unload effect file: {}\n\n", path.display());
        }
        match &effect {
            Ok(effect) => self.story += &effect.story,
            Err(e) => {
                let e = crate::i18n::dynamic(e);
                self.story += &pmx_effect::failed(path, &e);
                self.news.push((Some(path.to_owned()), e));
            }
        }
        self.loaded.insert(key, Loaded { effect });
    }

    /// Отдать движку вершины, материалы и картинки фигуры, если они изменились.
    fn send(&mut self, id: Id, scene: &Scene, ctx: &egui::Context) -> Result<(), Failure> {
        let (Some(engine), Some(figure)) = (&mut self.engine, scene.cast.figure(id)) else { return Ok(()) };
        let accessory = figure.asset.is_accessory();
        let same = self.sent.get(&id).filter(|s| Arc::ptr_eq(&s.asset, figure.asset));
        if same.is_none() {
            let small = |v: &MeshVertex| MeshVertex { position: v.position.map(|c| c / ACCESSORY), ..*v };
            let still: Vec<MeshVertex>;
            let vertices = if accessory {
                still = figure.rest.iter().map(small).collect();
                &still[..]
            } else {
                figure.posed
            };
            let more: Vec<[[f32; 4]; 3]> =
                figure.asset.pmx.vertices.iter().map(|v| std::array::from_fn(|i| v.additional_uv[i + 1])).collect();
            engine.set_geometry(id, vertices, &more, &pmx_render::geometry(&figure.asset.pmx).1)?;
            let keys: HashSet<TextureKey> = figure.materials.iter().flat_map(pmx_render::MaterialDesc::texture_keys).collect();
            self.pending += keys.len();
            let (asset, send, ctx) = (figure.asset.clone(), self.images.0.clone(), ctx.clone());
            let options = scene.options.clone();
            std::thread::spawn(move || {
                for key in keys {
                    let image = pmx_render::load_texture(&asset.pmx, asset.folder(), &options, key).ok();
                    if send.send((id, asset.clone(), key, image)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        } else if !accessory && same.is_some_and(|s| s.vertices != figure.vertices) {
            engine.pose(id, figure.posed)?;
        }
        let paint = figure.paint * 2 + u64::from(self.screen.is_some() && !figure.screens.is_empty());
        if self.sent.get(&id).is_none_or(|s| s.paint != paint || !Arc::ptr_eq(&s.asset, figure.asset)) {
            let mut materials = figure.materials.to_vec();
            if self.screen.is_some() {
                figure.screens.iter().for_each(|i| materials[*i].texture = Some(TextureKey::Given(0)));
            }
            engine.set_materials(id, &materials);
        }
        match self.screen.as_ref().filter(|_| !figure.screens.is_empty()) {
            Some(Screen::Frame) => engine.show_shot(id, TextureKey::Given(0)),
            Some(Screen::Film(image)) => engine.set_texture(id, TextureKey::Given(0), image)?,
            None => {}
        }
        self.sent.insert(id, Sent { asset: figure.asset.clone(), vertices: figure.vertices, paint });
        Ok(())
    }

    fn take_images(&mut self, wait: bool) -> Result<(), Failure> {
        while self.pending > 0 {
            let next = if wait { self.images.1.recv().ok() } else { self.images.1.try_recv().ok() };
            let Some((id, asset, key, image)) = next else { break };
            self.pending -= 1;
            if let (Some(engine), Some(image)) = (&mut self.engine, image)
                && self.sent.get(&id).is_some_and(|s| Arc::ptr_eq(&s.asset, &asset))
            {
                engine.set_texture(id, key, &image)?;
            }
        }
        Ok(())
    }
}

impl Effects {
    /// Нарисовать сцену с эффектами: точки BGRA. `None` — рисовать обычным видом.
    pub fn render(&mut self, scene: &Scene, ctx: &egui::Context) -> Option<Vec<u8>> {
        self.live.moves = false;
        if self.on && !self.any() {
            self.live.unload(|_| false);
            self.keep_story();
        }
        if !self.any() || scene.shown.wireframe || self.live.failed.is_some() {
            return None;
        }
        if self.live.engine.is_none() {
            self.introduce();
            match Compiler::shared().map_err(Failure::Problem).and_then(Engine::with) {
                Ok(engine) => self.live.engine = Some(engine),
                // Игра на весь экран забрала видеокарту: когда вернёт, эффекты появятся сами.
                Err(Failure::Lost) => {
                    ctx.request_repaint_after(Duration::from_secs(1));
                    return None;
                }
                Err(Failure::Problem(e)) => {
                    self.live.news.push((None, crate::i18n::dynamic(&e)));
                    self.live.failed = Some(e);
                    return None;
                }
            }
        }
        if let Some(engine) = &mut self.live.engine {
            // Новый вид берёт и эффекты с ошибками, от которых прежний отказывается.
            if (engine.check == Check::Any) != (scene.check == Check::Any) {
                self.live.loaded.retain(|_, l| l.effect.is_ok() && scene.check == Check::Any);
            }
            engine.check = scene.check;
        }
        let drawn = self.draw(scene, ctx);
        self.keep_story();
        match drawn {
            Ok(pixels) => {
                self.live.problem = None;
                Some(pixels)
            }
            Err(Failure::Lost) => {
                // Экран заблокирован или видеокарта сменилась: всё, что жило в ней, надо создать заново.
                self.forget();
                ctx.request_repaint_after(Duration::from_secs(1));
                None
            }
            Err(Failure::Problem(e)) => {
                self.live.problem = Some(e);
                None
            }
        }
    }

    /// Загрузить всё, что назначено.
    fn gather(&mut self, scene: &Scene, ctx: &egui::Context) -> Result<(), Failure> {
        let ctx = ctx.clone();
        let mut build = Build {
            compiler: Compiler::shared().map_err(Failure::Problem)?,
            wake: Arc::new(move || ctx.request_repaint()),
            wait: scene.wait,
            old: HashSet::new(),
        };
        let check = scene.reload && self.live.checked.is_none_or(|t| t.elapsed() > Duration::from_secs(1));
        if check {
            self.live.checked = Some(Instant::now());
            self.live.aged.extend(self.live.loaded.keys().map(|(path, _)| path.clone()).filter(|path| build.compiler.refresh(path)));
        }
        // Новая сборка изменившегося файла может занять не один кадр.
        build.old = self.live.aged.iter().filter(|p| scene.wait || build.compiler.ready(p, &build.wake)).cloned().collect();
        self.live.aged.retain(|p| !build.old.contains(p));
        let mut first: HashMap<PathBuf, Id> = HashMap::new();
        self.live.owners.clear();
        for (id, _) in objects(scene.project) {
            let parts = self.main.rows.range((id, None)..).take_while(|((i, _), _)| *i == id).map(|((_, part), _)| *part);
            let parts: Vec<Option<usize>> = std::iter::once(None).chain(parts.filter(Option::is_some)).collect();
            let mut paths: Vec<PathBuf> = parts.iter().filter_map(|p| self.chosen(&Tab::Main, id, *p)?.effect).collect();
            paths.dedup();
            for path in &paths {
                self.live.load(path, None, &build);
                if self.live.is_scene(path) && *first.entry(path.clone()).or_insert(id) != id {
                    self.live.load(path, Some(id), &build);
                }
            }
            self.live.owners.insert(id, paths);
        }
        self.live.recall(&objects(scene.project), self.main.default.as_ref());
        let tables = self.asides.values().chain(self.live.brought.values().map(|(_, table)| table));
        let aside = tables.flat_map(|t| t.rows.values().filter_map(|e| e.effect.clone()?).chain(t.default.clone()));
        let aside: HashSet<PathBuf> = aside.collect();
        for path in &aside {
            self.live.load(path, None, &build);
        }
        let owners = std::mem::take(&mut self.live.owners);
        self.live.unload(|(path, id)| match id {
            None => aside.contains(path) || owners.values().any(|paths| paths.contains(path)),
            Some(id) => owners.get(id).is_some_and(|paths| paths.contains(path)),
        });
        self.live.owners = owners;
        self.live.building = build.compiler.left();
        Ok(())
    }

    /// Чем рисовать объект в этом кадре; `None` — человек ничего не назначал.
    fn paint(&self, tab: &Tab, id: Id, asset: &Asset) -> Option<(Paint, Vec<bool>)> {
        let load = |a: &Answer| a.effect.as_deref().and_then(|p| self.live.effect(p, Some(id))).cloned();
        let whole = self.chosen(tab, id, None);
        // Чем рисует объект сам эффект, пока человек об этом молчит.
        let rule = match tab {
            Tab::Main => None,
            Tab::Aside(owner, target) => self.live.plan(*owner, target).map(|plan| plan.pick(&file_name(asset), *owner == id)),
        };
        if matches!(rule, Some(Ruled::Main)) {
            let part = |i| self.answer(tab, id, asset, Some(i));
            let parts = (0..asset.pmx.materials.len()).map(part).map(|a| (load(&a).filter(|_| !a.hidden), a.hidden));
            let (paint, hidden) = parts.unzip();
            return Some((Paint::Each(paint), hidden));
        }
        let own = self.table(tab)?.rows.range((id, Some(0))..).take_while(|((i, _), _)| *i == id).count() > 0;
        if !own {
            // Спрятанное эффектом человек может показать.
            if whole.is_none() && matches!(rule, Some(Ruled::Hidden)) && self.said_shown(tab, id, None) == Some(true) {
                return Some((Paint::Plain, Vec::new()));
            }
            let whole = whole?;
            let hidden = if whole.hidden { vec![true; asset.pmx.materials.len()] } else { Vec::new() };
            return Some((load(&whole).map_or(Paint::Plain, Paint::One), hidden));
        }
        let part = |i: usize| match (self.chosen(tab, id, Some(i)), &rule) {
            (Some(answer), _) => (load(&answer), answer.hidden),
            (None, Some(Ruled::With(Paint::One(effect)))) => (Some(effect.clone()), false),
            (None, Some(Ruled::Hidden)) => (None, self.said_shown(tab, id, Some(i)) != Some(true)),
            (None, _) => (None, false),
        };
        let (paint, hidden) = (0..asset.pmx.materials.len()).map(part).unzip();
        Some((Paint::Each(paint), hidden))
    }

    fn draw(&mut self, scene: &Scene, ctx: &egui::Context) -> Result<Vec<u8>, Failure> {
        self.gather(scene, ctx)?;
        let project = scene.project;
        let all = objects(project);
        let live = &mut self.live;
        live.sent.retain(|id, _| all.iter().any(|(other, _)| other == id));
        if let Some(engine) = &mut live.engine {
            engine.keep(|id| all.iter().any(|(other, _)| *other == id));
        }
        for (id, _) in &all {
            live.send(*id, scene, ctx)?;
        }
        live.take_images(scene.wait)?;
        let cloths = scene.backs.sheets(&project.settings, scene.size[0] as f32);
        for (slot, sheet) in cloths.iter().enumerate() {
            if live.cloths.get(&slot) != Some(&sheet.serial)
                && let Some(engine) = &mut live.engine
            {
                engine.set_cloth(slot, sheet.pixels.dimensions(), sheet.pixels)?;
                live.cloths.insert(slot, sheet.serial);
            }
        }
        let cloths: Vec<Cloth> = cloths.iter().enumerate().map(|(slot, s)| Cloth { slot, at: s.at, size: s.size }).collect();

        let motion = scene.frame / crate::sound::FPS;
        let time = if scene.running { motion } else { live.started.elapsed().as_secs_f32() };
        let elapsed = (time - std::mem::replace(&mut live.last, time)).clamp(0.0, 1.0);
        let motion_elapsed = (motion - std::mem::replace(&mut live.motion, motion)).clamp(0.0, 1.0);
        let pointer = live.pointer;

        let controls: Vec<Asker<'_>> = all
            .iter()
            .map(|(id, asset)| -> Asker<'_> {
                if let Some(a) = project.accessories.iter().find(|a| a.id == *id) {
                    return Box::new(|item| accessory(&a.now, item));
                }
                let (pose, asset) = (scene.stage.pose(*id), *asset);
                Box::new(move |item| {
                    let pose = pose?;
                    if let Some(bone) = asset.pmx.bones.iter().position(|b| b.name == item) {
                        return Some(Control::Bone(*pose.global.get(bone)?));
                    }
                    let morph = asset.pmx.morphs.iter().position(|m| m.name == item)?;
                    Some(Control::Number(*pose.morph_weights.get(morph)?))
                })
            })
            .collect();
        let names: Vec<String> = all.iter().map(|(_, asset)| file_name(asset)).collect();
        let paints: Vec<(Paint, Vec<bool>)> =
            all.iter().map(|(id, asset)| self.paint(&Tab::Main, *id, asset).unwrap_or_default()).collect();
        let list: Vec<Object> = all
            .iter()
            .enumerate()
            .map(|(i, (id, _))| {
                let (paint, hidden) = &paints[i];
                let whole = self.chosen(&Tab::Main, *id, None).and_then(|a| a.effect);
                let own = whole.and_then(|p| self.live.effect(&p, Some(*id)).cloned()).filter(|e| e.order != Order::Object);
                let paint = if own.is_some() { Paint::Plain } else { paint.clone() };
                let base = Object {
                    mesh: *id,
                    name: &names[i],
                    accessory: false,
                    shown: false,
                    world: Mat4::IDENTITY,
                    away: !hidden.is_empty() && hidden.iter().all(|h| *h),
                    hidden: &[],
                    masked: hidden,
                    additive: false,
                    ground_shadow: project.settings.ground_shadow,
                    cast_shadow: true,
                    paint,
                    scene: own,
                    control: &*controls[i],
                    attached: None,
                };
                if let Some(a) = project.accessories.iter().find(|a| a.id == *id) {
                    return Object {
                        accessory: true,
                        shown: a.now.visible,
                        world: scene.stage.accessory(&a.now) * Mat4::from_scale(Vec3::splat(ACCESSORY)),
                        additive: a.additive,
                        ground_shadow: a.now.shadow,
                        cast_shadow: a.now.shadow,
                        attached: a.now.parent.and_then(|p| {
                            Some((all.iter().position(|(id, _)| *id == p.model)?, scene.stage.bone(p).unwrap_or(Mat4::IDENTITY)))
                        }),
                        ..base
                    };
                }
                let model = project.models.iter().find(|m| m.id == *id);
                let shown = model.is_some_and(|m| m.now.show.visible) && !scene.shown.hidden && scene.stage.pose(*id).is_some();
                let ground_shadow = base.ground_shadow && !scene.shown.bare();
                Object { shown, additive: model.is_some_and(|m| m.additive), ground_shadow, ..base }
            })
            .collect();

        // Что в сторонних кадрах назначил человек или принесли сами объекты.
        let mut told: HashMap<(usize, &str, usize), Option<Look>> = HashMap::new();
        let tabs: BTreeSet<(Id, String)> = self.asides.keys().cloned().chain(self.live.asking()).collect();
        for (owner, target) in &tabs {
            let Some(from) = all.iter().position(|(id, _)| id == owner) else { continue };
            let tab = Tab::Aside(*owner, target.clone());
            for (i, (id, asset)) in all.iter().enumerate() {
                if let Some((paint, hidden)) = self.paint(&tab, *id, asset) {
                    let gone = !hidden.is_empty() && hidden.iter().all(|h| *h);
                    told.insert((from, target.as_str(), i), (!gone).then_some(Look { paint, hidden }));
                }
            }
        }
        // Пока кадры идут подряд, показывается предыдущий, а когда сцена остановится — ещё раз, уже точный.
        let late = !scene.wait
            && self.live.drawn.replace((Instant::now(), scene.slot)).is_some_and(|(t, s)| s == scene.slot && t.elapsed() < STREAM);
        if late {
            ctx.request_repaint_after(STREAM * 2);
        }
        let light = Cast::light(project, scene.shown, &scene.lens);
        let lines = crate::cast::grid(scene.shown.classic);
        let split = project.settings.accessories_after.min(project.accessories.len());
        let frame = Frame {
            width: scene.size[0],
            height: scene.size[1],
            lens: scene.lens,
            background: light.background,
            cloths: &cloths,
            lines: if scene.shown.axes { &lines } else { &[] },
            light_direction: project.light_now.direction,
            light_color: light.color,
            shadow: light.sun,
            ground_shadow: light.ground,
            smooth: scene.smooth,
            wireframe: false,
            late,
            edges: scene.shown.finish,
            ghost: scene.shown.bare(),
            edge_source: Default::default(),
            edge_scale: 1.0,
            time,
            elapsed,
            motion_time: motion,
            motion_elapsed,
            pointer,
            objects: &list,
            before_ground: split,
            aside: &|owner, target, object| told.get(&(owner, target, object)).cloned(),
        };
        let Some(engine) = &mut self.live.engine else { return Err(Failure::Lost) };
        let mut pixels = engine.render(&frame)?;
        // Окну кадр нужен сплошным, а картинке в файл — с той прозрачностью, которую оставили эффекты.
        if !scene.shown.transparent {
            pixels.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        }
        let moves = list.iter().filter(|o| o.shown).any(|o| o.scene.iter().chain(o.paint.effects()).any(|e| e.moves()));
        self.live.moves = moves;
        self.keep_screen(scene)?;
        Ok(pixels)
    }

    /// Запомнить кадр для текстур `screen.bmp`.
    fn keep_screen(&mut self, scene: &Scene) -> Result<(), Failure> {
        self.live.screen = match scene.project.settings.capture {
            _ if !scene.cast.has_screens() => None,
            way @ (1 | 2) => {
                let [w, h] = scene.size;
                let narrow = if way == 2 { (h * 4 / 3).clamp(1, w) } else { w };
                if let Some(engine) = &mut self.live.engine {
                    engine.keep_shot(narrow)?;
                }
                Some(Screen::Frame)
            }
            3 => scene
                .backs
                .film_pixels()
                .map(|i| Screen::Film(TextureImage { width: i.width(), height: i.height(), mips: vec![i.as_raw().clone()] })),
            _ => None,
        };
        Ok(())
    }
}

/// Числа аксессуара для `CONTROLOBJECT`.
fn accessory(now: &PlaceValue, item: &str) -> Option<Control> {
    let (at, turn) = (now.position, now.rotation);
    Some(match item {
        "X" => Control::Number(at.x),
        "Y" => Control::Number(at.y),
        "Z" => Control::Number(at.z),
        "XYZ" => Control::Numbers(at.into()),
        "Rx" => Control::Number(turn.x),
        "Ry" => Control::Number(turn.y),
        "Rz" => Control::Number(turn.z),
        "Rxyz" => Control::Numbers(turn.into()),
        "Si" => Control::Number(now.scale * ACCESSORY),
        "Tr" => Control::Number(now.opacity),
        _ => return None,
    })
}
