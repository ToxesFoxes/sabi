//! Сборка эффектов отдельно от видеокарты: в нескольких потоках сразу и с памятью на диске.
//! Большой эффект вроде ray-mmd собирается десятки секунд, а готовый открывается мгновенно.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::{CStr, c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::SystemTime;

use crate::d3dx::{Builder, Raw, decode};
use crate::fx::{self, Order};

/// Меняется, когда меняется вид сохранённых файлов или то, как собираются эффекты.
const FORMAT: &[u8; 8] = b"SABIFX03";
/// Компилятор разбирает большие выражения рекурсией: обычного стека ему может не хватить.
const STACK: usize = 16 << 20;
/// Собранные эффекты, к которым давно не обращались, стираются.
const KEEP: std::time::Duration = std::time::Duration::from_secs(90 * 24 * 3600);

/// Порядок эффекта в сохранённом файле — его место здесь.
const ORDERS: [Order; 3] = [Order::Object, Order::Before, Order::After];

/// Чем был файл при сборке: длина и время записи.
type Stamp = Option<(u64, u128)>;

fn stamp(path: &Path) -> Stamp {
    let about = std::fs::metadata(path).ok()?;
    let time = about.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    Some((about.len(), time.as_nanos()))
}

/// Собранный эффект.
pub struct Compiled {
    /// Готовый код или ошибка компилятора.
    pub code: Result<Vec<u8>, String>,
    /// Сам файл и всё, что в него включено.
    files: Vec<(PathBuf, Stamp)>,
    /// Эффекты, которыми он рисует сторонние кадры.
    pub nested: Vec<PathBuf>,
    /// Рисует ли он материалы или обрабатывает весь кадр.
    pub order: Order,
    /// Ошибки сценариев: компилятору они не мешают, но MME такой эффект не загружает.
    pub wrong: String,
}

impl Compiled {
    fn broken(error: String, path: &Path) -> Self {
        Self {
            code: Err(error),
            files: vec![(path.to_owned(), stamp(path))],
            nested: Vec::new(),
            order: Order::Object,
            wrong: String::new(),
        }
    }

    /// Код эффекта, который загрузил бы и MME.
    pub fn checked(&self) -> Result<&[u8], String> {
        let code = self.code.as_deref().map_err(Clone::clone)?;
        if self.wrong.is_empty() { Ok(code) } else { Err(self.wrong.clone()) }
    }

    /// Изменился ли хоть один файл, из которых собран эффект.
    pub fn is_old(&self) -> bool {
        self.files.iter().any(|(path, was)| stamp(path) != *was)
    }

    fn save(&self, path: &Path) -> Option<()> {
        let code = self.code.as_ref().ok()?;
        let mut out = FORMAT.to_vec();
        out.push(ORDERS.iter().position(|o| *o == self.order)? as u8);
        let number = |out: &mut Vec<u8>, n: usize| out.extend((n as u32).to_le_bytes());
        let text = |out: &mut Vec<u8>, p: &Path| {
            let bytes = p.to_str()?.as_bytes();
            number(out, bytes.len());
            out.extend(bytes);
            Some(())
        };
        text(&mut out, Path::new(&self.wrong))?;
        number(&mut out, self.files.len());
        for (file, stamp) in &self.files {
            text(&mut out, file)?;
            let (length, time) = (*stamp)?;
            out.extend(length.to_le_bytes());
            out.extend(time.to_le_bytes());
        }
        number(&mut out, self.nested.len());
        for file in &self.nested {
            text(&mut out, file)?;
        }
        out.extend(code);
        std::fs::create_dir_all(path.parent()?).ok()?;
        // Сначала рядом: недописанный файл не должен сойти за готовый.
        let draft = path.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&draft, out).ok()?;
        std::fs::rename(&draft, path).ok()
    }

    fn read(path: &Path) -> Option<Self> {
        let data = std::fs::read(path).ok()?;
        let mut rest = data.strip_prefix(FORMAT)?;
        let mut take = |n: usize| rest.split_at_checked(n).map(|(head, tail)| (rest = tail, head).1);
        macro_rules! number {
            ($kind:ty) => {
                <$kind>::from_le_bytes(take(size_of::<$kind>())?.try_into().ok()?)
            };
        }
        macro_rules! text {
            () => {{
                let length = number!(u32) as usize;
                std::str::from_utf8(take(length)?).ok()?
            }};
        }
        let order = *ORDERS.get(usize::from(number!(u8)))?;
        let wrong = text!().to_owned();
        let mut files = Vec::new();
        for _ in 0..number!(u32) {
            files.push((PathBuf::from(text!()), Some((number!(u64), number!(u128)))));
        }
        let mut nested = Vec::new();
        for _ in 0..number!(u32) {
            nested.push(PathBuf::from(text!()));
        }
        Some(Self { code: Ok(rest.to_vec()), files, nested, order, wrong })
    }
}

/// Включения `#include`: D3DX зовёт их через таблицу из двух методов.
#[repr(C)]
struct Include {
    table: &'static IncludeTable,
    /// Папка самого эффекта.
    root: PathBuf,
    /// Прочитанное. Путь включения считается от файла, который его просит, и находится по адресу его текста.
    open: Vec<(PathBuf, Vec<u8>)>,
    files: Vec<(PathBuf, Stamp)>,
}

type OpenInclude = unsafe extern "system" fn(*mut Include, u32, *const c_char, *const c_void, *mut *const c_void, *mut u32) -> i32;

#[repr(C)]
struct IncludeTable {
    open: OpenInclude,
    close: unsafe extern "system" fn(*mut Include, *const c_void) -> i32,
}

static INCLUDES: IncludeTable = IncludeTable { open: open_include, close: close_include };

unsafe extern "system" fn open_include(
    this: *mut Include,
    _kind: u32,
    name: *const c_char,
    parent: *const c_void,
    data: *mut *const c_void,
    length: *mut u32,
) -> i32 {
    const FAILED: i32 = 0x8000_4005_u32 as i32;
    // SAFETY: D3DX передаёт сюда наш же объект, строку с нулём на конце и места для ответа, и зовёт из одной нити.
    unsafe {
        let this = &mut *this;
        let name = decode(CStr::from_ptr(name).to_bytes());
        let relative: PathBuf = name.split(['\\', '/']).collect();
        let near = this.open.iter().find(|(_, text)| text.as_ptr().cast() == parent).and_then(|(p, _)| p.parent());
        let found = near.into_iter().chain([this.root.as_path()]).map(|dir| dir.join(&relative)).find(|p| p.is_file());
        let Some(path) = found else { return FAILED };
        let was = stamp(&path);
        let Ok(mut text) = std::fs::read(&path) else { return FAILED };
        // У пустого файла не было бы своего адреса.
        text.push(b'\n');
        (*data, *length) = (text.as_ptr().cast(), text.len() as u32);
        if !this.files.iter().any(|(p, _)| *p == path) {
            this.files.push((path.clone(), was));
        }
        this.open.push((path, text));
        0
    }
}

unsafe extern "system" fn close_include(_this: *mut Include, _data: *const c_void) -> i32 {
    // Тексты живут до конца сборки: их адреса ещё нужны вложенным включениям.
    0
}

#[derive(Default)]
struct State {
    done: HashMap<PathBuf, Arc<Compiled>>,
    queue: VecDeque<PathBuf>,
    /// Стоит в очереди или собирается прямо сейчас.
    busy: HashSet<PathBuf>,
    workers: usize,
}

/// Сборщик эффектов, один на все потоки.
pub struct Compiler {
    builder: Builder,
    /// Где хранить собранное; без папки — только в памяти.
    folder: Option<PathBuf>,
    state: Mutex<State>,
}

/// Будит окно, когда готов ещё один эффект.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

static FOLDER: OnceLock<PathBuf> = OnceLock::new();
static SHARED: OnceLock<Result<Arc<Compiler>, String>> = OnceLock::new();

/// Хранить собранные эффекты в этой папке. Зовётся до первого [`Compiler::shared`].
pub fn keep_compiled(folder: PathBuf) {
    let _ = FOLDER.set(folder);
}

impl Compiler {
    /// Сборщик, общий для всей программы: собранное переживает смену видеокарты и движка.
    pub fn shared() -> Result<Arc<Self>, String> {
        SHARED.get_or_init(|| Self::new(FOLDER.get().cloned())).clone()
    }

    pub fn new(folder: Option<PathBuf>) -> Result<Arc<Self>, String> {
        let folder_copy = folder.clone();
        // Старые файлы стираются в стороне: это может быть долго.
        std::thread::spawn(move || {
            for file in folder_copy.and_then(|f| std::fs::read_dir(f).ok()).into_iter().flatten().flatten() {
                let old = file.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e > KEEP));
                if old && file.path().extension().is_some_and(|e| e == "fxo") {
                    let _ = std::fs::remove_file(file.path());
                }
            }
        });
        Ok(Arc::new(Self { builder: Builder::load()?, folder, state: Mutex::default() }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // Сборка чужого эффекта могла оборваться, но сам список от этого не портится.
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Место готового эффекта на диске: по пути самого эффекта.
    fn saved(&self, path: &Path) -> Option<PathBuf> {
        // FNV-1a: имя не должно меняться от версии к версии.
        let hash = path.to_str()?.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        Some(self.folder.as_ref()?.join(format!("{hash:016x}.fxo")))
    }

    fn make(&self, path: &Path) -> Compiled {
        let saved = self.saved(path);
        if let Some(ready) = saved.as_deref().and_then(Compiled::read)
            && ready.files.first().is_some_and(|(p, _)| p == path)
            && !ready.is_old()
        {
            return ready;
        }
        let was = stamp(path);
        let text = match std::fs::read(path) {
            Ok(text) => text,
            Err(e) => return Compiled::broken(e.to_string(), path),
        };
        let mut include = Include {
            table: &INCLUDES,
            root: path.parent().map(Path::to_owned).unwrap_or_default(),
            open: Vec::new(),
            files: vec![(path.to_owned(), was)],
        };
        let at: Raw = std::ptr::from_mut(&mut include).cast();
        let (mut nested, mut order, mut wrong) = (Vec::new(), Order::Object, String::new());
        let code = self.builder.build(&text, at, |effect| {
            let parameters = effect.parameters();
            order = fx::standards(effect, &parameters, &mut fx::Remarks::default()).0;
            wrong = fx::wrong(effect, &parameters);
            for parameter in parameters {
                let notes = fx::Notes::new(effect, effect.annotations_of(&parameter));
                let _ = fx::target(&parameter, &notes, &mut |name| {
                    nested.push(fx::beside(path, name));
                    None
                });
            }
        });
        // Компилятор называет текст из памяти «memory»: человеку нужнее имя файла.
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let tell = |line: &str| line.split_once("memory(").map_or_else(|| line.to_owned(), |(_, rest)| format!("{name}({rest}"));
        let code = code.map_err(|e| e.lines().map(tell).collect::<Vec<_>>().join("\n"));
        let ready = Compiled { code, files: include.files, nested, order, wrong };
        if let Some(saved) = saved {
            let _ = ready.save(&saved);
        }
        ready
    }

    /// Собранный эффект; если его ещё нет — собрать здесь же и дождаться.
    pub fn get(&self, path: &Path) -> Arc<Compiled> {
        loop {
            {
                let mut state = self.state();
                if let Some(ready) = state.done.get(path) {
                    return ready.clone();
                }
                // Стоящий в очереди можно забрать себе, а уже начатого — дождаться.
                let waiting = state.queue.iter().position(|p| p == path);
                if let Some(at) = waiting {
                    state.queue.remove(at);
                }
                if waiting.is_some() || !state.busy.contains(path) {
                    state.busy.insert(path.to_owned());
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        self.build(path)
    }

    fn build(&self, path: &Path) -> Arc<Compiled> {
        // Чужой код в компиляторе может и упасть: очередь от этого стоять не должна.
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.make(path)));
        let ready = Arc::new(made.unwrap_or_else(|_| Compiled::broken("сборка прервалась".to_owned(), path)));
        let mut state = self.state();
        state.busy.remove(path);
        state.done.insert(path.to_owned(), ready.clone());
        ready
    }

    /// Что делает эффект, каким он сейчас лежит на диске, или почему его не загрузил бы MME. Если он не собран,
    /// собирает и ждёт.
    pub fn order(self: &Arc<Self>, path: &Path) -> Result<Order, String> {
        // Устаревшую сборку здесь не забыть: по ней рисующий узнаёт, что эффект пора загрузить заново.
        let old = self.state().done.get(path).is_some_and(|c| c.is_old());
        let (this, path) = (self.clone(), path.to_owned());
        // Стека окна компилятору может не хватить.
        let made = std::thread::Builder::new()
            .stack_size(STACK)
            .spawn(move || if old { Arc::new(this.make(&path)) } else { this.get(&path) })
            .map_err(|e| e.to_string())?;
        let ready = made.join().map_err(|_| "сборка прервалась".to_owned())?;
        ready.checked().map(|_| ready.order)
    }

    /// Готов ли эффект вместе с теми, что нужны ему для сторонних кадров. Чего нет, собирается в стороне,
    /// и после каждого готового зовётся `wake`.
    pub fn ready(self: &Arc<Self>, path: &Path, wake: &Wake) -> bool {
        let mut state = self.state();
        let missing: Vec<PathBuf> = match state.done.get(path) {
            None => vec![path.to_owned()],
            Some(root) => root.nested.iter().filter(|p| !state.done.contains_key(*p)).cloned().collect(),
        };
        let ready = missing.is_empty();
        for path in missing {
            self.want(&mut state, path, wake);
        }
        ready
    }

    fn want(self: &Arc<Self>, state: &mut State, path: PathBuf, wake: &Wake) {
        if state.done.contains_key(&path) || !state.busy.insert(path.clone()) {
            return;
        }
        state.queue.push_back(path);
        // Часть ядер остаётся окну и другим программам.
        let most = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 8);
        if state.workers < most {
            state.workers += 1;
            let (this, wake) = (self.clone(), wake.clone());
            let started = std::thread::Builder::new().stack_size(STACK).spawn(move || this.work(&wake));
            if started.is_err() {
                state.workers -= 1;
            }
        }
    }

    fn work(self: Arc<Self>, wake: &Wake) {
        loop {
            let path = {
                let mut state = self.state();
                let Some(path) = state.queue.pop_front() else {
                    state.workers -= 1;
                    return;
                };
                path
            };
            let ready = self.build(&path);
            {
                let mut state = self.state();
                for path in &ready.nested {
                    self.want(&mut state, path.clone(), wake);
                }
            }
            wake();
        }
    }

    /// Сколько эффектов ещё собирается.
    pub fn left(&self) -> usize {
        self.state().busy.len()
    }

    /// Забыть эффект, если он или его части изменились. Возвращает, пришлось ли.
    pub fn refresh(&self, path: &Path) -> bool {
        let mut state = self.state();
        let Some(root) = state.done.get(path).cloned() else { return true };
        let mut old = Vec::new();
        for path in std::iter::once(path).chain(root.nested.iter().map(PathBuf::as_path)) {
            if state.done.get(path).is_some_and(|c| c.is_old()) {
                old.push(path.to_owned());
            }
        }
        for path in &old {
            state.done.remove(path);
        }
        !old.is_empty()
    }
}
