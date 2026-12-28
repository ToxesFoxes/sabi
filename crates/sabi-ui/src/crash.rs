//! Отчёт о вылете. Пока программа работает, рядом с настройками лежит файл с последними её шагами.
//! При обычном выходе он стирается, поэтому после любого падения — даже внутри драйвера — остаётся что прочесть.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

struct Run {
    file: File,
    path: PathBuf,
    start: Instant,
}

static RUN: Mutex<Option<Run>> = Mutex::new(None);
/// Ошибки видеокарты: все разные с начала работы и те, о которых человеку ещё не сказали.
static TROUBLES: Mutex<(Vec<String>, Vec<String>)> = Mutex::new((Vec::new(), Vec::new()));

/// Отчёт о прошлом запуске, который оборвался.
static LEFT: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Где лежат записи и как называются.
static PLACE: Mutex<Option<(PathBuf, String)>> = Mutex::new(None);

/// Сколько отчётов хранить.
const KEPT: usize = 10;

/// Начать запись. `name` — начало имени файлов: у каждой программы оно своё.
pub fn watch(folder: &Path, name: &str, about: &str) {
    let found = left(folder, name);
    if let Ok(mut place) = PLACE.lock() {
        *place = Some((folder.to_owned(), name.to_owned()));
    }
    if begin(folder, name, about).is_some() {
        let usual = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let trace = std::backtrace::Backtrace::force_capture();
            put(&format!("ВНУТРЕННЯЯ ОШИБКА: {info}\n{}{trace}", system::frames()));
            usual(info);
        }));
        system::catch();
    }
    if let Ok(mut left) = LEFT.lock() {
        *left = found;
    }
}

/// Забрать отчёт о прошлом запуске, если тот оборвался.
pub fn last() -> Option<PathBuf> {
    LEFT.lock().ok()?.take()
}

fn begin(folder: &Path, name: &str, about: &str) -> Option<()> {
    std::fs::create_dir_all(folder).ok()?;
    let path = folder.join(format!("{name}-run-{}.txt", std::process::id()));
    let mut options = OpenOptions::new();
    options.create(true).write(true).truncate(true);
    // Пока файл открыт, переименовать его нельзя: так следующий запуск отличает живую программу от упавшей.
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 1);
    let mut file = options.open(&path).ok()?;
    let _ = writeln!(file, "{about}\n{}", system::about());
    *RUN.lock().ok()? = Some(Run { file, path, start: Instant::now() });
    Some(())
}

/// Журнал этого запуска.
pub fn log() -> String {
    let path = RUN.lock().ok().and_then(|run| Some(run.as_ref()?.path.clone()));
    path.and_then(|p| std::fs::read(p).ok()).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

/// Отчёты о прошлых запусках с ошибками, свежие впереди.
pub fn reports() -> Vec<PathBuf> {
    let Some((folder, name)) = PLACE.lock().ok().and_then(|p| p.clone()) else { return Vec::new() };
    let ours = |p: &PathBuf| {
        let file = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        ["crash", "errors"].iter().any(|kind| file.starts_with(&format!("{name}-{kind}-")))
    };
    let mut all: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(ours).collect();
    all.sort_by_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok()));
    all
}

/// Записать шаг: что программа начинает делать.
pub fn note(text: impl AsRef<str>) {
    put(text.as_ref());
}

fn put(text: &str) {
    // Упасть могла та самая нить, что пишет: ждать её нельзя.
    let Ok(mut run) = RUN.try_lock() else { return };
    let Some(run) = run.as_mut() else { return };
    let _ = writeln!(run.file, "[{:.3}] {text}", run.start.elapsed().as_secs_f32());
    let _ = run.file.flush();
}

/// Сколько разных ошибок записывать: дальше они только повторяют друг друга.
const TOLD: usize = 60;

/// Запомнить ошибку, после которой можно работать дальше. Одна и та же приходит каждый кадр,
/// поэтому записывается и показывается один раз, а человеку говорят только о первой: остальные — её следствия.
pub fn trouble(text: String) {
    let Ok(mut troubles) = TROUBLES.lock() else { return };
    let (all, fresh) = &mut *troubles;
    if all.len() >= TOLD || all.contains(&text) {
        return;
    }
    note(format!("ошибка: {text}"));
    if all.is_empty() {
        fresh.push(text.clone());
    }
    all.push(text);
}

/// Забрать ошибку, о которой ещё не говорили.
pub fn troubles() -> Vec<String> {
    TROUBLES.lock().map(|mut all| std::mem::take(&mut all.1)).unwrap_or_default()
}

/// Обычный выход. Если всё шло гладко, запись не нужна, а после ошибок она остаётся: по ней их и ищут.
pub fn finish() {
    let Some(run) = RUN.lock().ok().and_then(|mut r| r.take()) else { return };
    drop(run.file);
    let clean = TROUBLES.lock().is_ok_and(|all| all.0.is_empty());
    let kept = run.path.with_file_name(run.path.file_name().unwrap_or_default().to_string_lossy().replace("-run-", "-errors-"));
    if clean || std::fs::rename(&run.path, kept).is_err() {
        let _ = std::fs::remove_file(run.path);
    }
}

/// Найти записи оборвавшихся запусков и сделать из них отчёты.
fn left(folder: &Path, name: &str) -> Option<PathBuf> {
    let list = |start: &str| -> Vec<PathBuf> {
        let mut all: Vec<_> = std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "txt"))
            .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(start)))
            .collect();
        all.sort_by_key(|p| p.metadata().and_then(|m| m.modified()).ok());
        all
    };
    let mut found = None;
    for path in list(&format!("{name}-run-")) {
        let when = path.metadata().and_then(|m| m.modified()).ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
        let report = (0..100).map(|n| folder.join(format!("{name}-crash-{}.txt", when + n))).find(|p| !p.exists())?;
        // У ещё работающей программы файл занят.
        if std::fs::rename(&path, &report).is_ok() {
            found = Some(report);
        }
    }
    for kind in ["crash", "errors"] {
        let reports = list(&format!("{name}-{kind}-"));
        for old in &reports[..reports.len().saturating_sub(KEPT)] {
            let _ = std::fs::remove_file(old);
        }
    }
    found
}

#[cfg(windows)]
mod system {
    use windows::Win32::Foundation::{HMODULE, MAX_PATH};
    use windows::Win32::System::Diagnostics::Debug::{EXCEPTION_POINTERS, RtlCaptureStackBackTrace, SetUnhandledExceptionFilter};
    use windows::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW,
    };
    use windows::Win32::System::Threading::SetThreadStackGuarantee;
    use windows::core::PCWSTR;

    pub fn about() -> String {
        std::process::Command::new("cmd")
            .args(["/C", "ver"])
            .creation_flags(0x0800_0000)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_default()
    }

    use std::os::windows::process::CommandExt;

    /// Адрес как «модуль+смещение»: по нему и файлу `.pdb` той же сборки находится строка.
    fn place(address: *const core::ffi::c_void) -> String {
        let mut module = HMODULE::default();
        let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        // SAFETY: адрес только сравнивается с границами модулей, счётчик модуля не меняется.
        if unsafe { GetModuleHandleExW(flags, PCWSTR(address.cast()), &mut module) }.is_err() {
            return format!("{address:p}");
        }
        let mut name = [0u16; MAX_PATH as usize];
        // SAFETY: модуль найден строкой выше, буфер принадлежит нам.
        let length = unsafe { GetModuleFileNameW(Some(module), &mut name) } as usize;
        let name = String::from_utf16_lossy(&name[..length]);
        let short = name.rsplit('\\').next().unwrap_or_default();
        format!("{short}+0x{:x}", (address as usize).wrapping_sub(module.0 as usize))
    }

    pub fn frames() -> String {
        let mut stack = [std::ptr::null_mut(); 48];
        // SAFETY: функция пишет не больше адресов, чем вмещает срез.
        let count = unsafe { RtlCaptureStackBackTrace(1, &mut stack, None) };
        stack[..usize::from(count)].iter().map(|a| format!("  {}\n", place(*a))).collect()
    }

    unsafe extern "system" fn fallen(info: *const EXCEPTION_POINTERS) -> i32 {
        // SAFETY: Windows передаёт сюда сведения об исключении, которые живы до конца вызова.
        if let Some(record) = unsafe { info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) } {
            let place = place(record.ExceptionAddress);
            super::put(&format!("ПАДЕНИЕ: код 0x{:08X} в {place}\n{}", record.ExceptionCode.0, frames()));
        }
        // Дальше — как обычно: журнал событий Windows и завершение.
        0
    }

    pub fn catch() {
        // SAFETY: обработчик — функция без состояния, живущая всё время работы программы.
        unsafe { SetUnhandledExceptionFilter(Some(fallen)) };
        // Запас, чтобы написать отчёт и после переполнения стека.
        let mut size = 64 * 1024;
        // SAFETY: меняется только запас стека нынешней нити.
        let _ = unsafe { SetThreadStackGuarantee(&mut size) };
    }
}

#[cfg(not(windows))]
mod system {
    pub fn about() -> String {
        std::env::consts::OS.to_owned()
    }
    pub fn frames() -> String {
        String::new()
    }
    pub fn catch() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Проверка идёт в дочернем процессе: он падает по-настоящему, а следующий запуск находит отчёт.
    #[test]
    fn a_fallen_program_leaves_a_report() {
        let folder = |kind: &str| std::env::temp_dir().join(format!("sabi-crash-{}-{kind}", std::process::id()));
        if let Ok(kind) = std::env::var("SABI_FALL") {
            let folder = PathBuf::from(std::env::var_os("SABI_FALL_IN").unwrap());
            watch(&folder, "test", "Проба 1.0");
            assert_eq!(last(), None);
            note("открываю сцену");
            match kind.as_str() {
                // SAFETY: падение и есть цель проверки.
                "native" => unsafe { std::ptr::null_mut::<u32>().add(4).write_volatile(1) },
                "abort" => std::process::abort(),
                "panic" => panic!("нарочно"),
                "errors" => {
                    for text in ["нет памяти", "текстура негодна", "нет памяти", "текстура негодна"]
                    {
                        trouble(text.into());
                    }
                    assert_eq!((troubles(), troubles()), (vec!["нет памяти".to_owned()], vec![]));
                    finish();
                }
                _ => finish(),
            }
            return;
        }
        for (kind, trace) in [("native", "0xC0000005"), ("panic", "нарочно"), ("abort", "открываю сцену"), ("clean", ""), ("errors", "")]
        {
            let folder = folder(kind);
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "crash::tests::a_fallen_program_leaves_a_report"])
                .envs([("SABI_FALL", kind)])
                .env("SABI_FALL_IN", &folder)
                .output()
                .unwrap()
                .status;
            let quiet = matches!(kind, "clean" | "errors");
            assert_eq!(status.success(), quiet, "{kind}");
            let kept = std::fs::read_dir(&folder).unwrap().flatten().find(|e| e.file_name().to_string_lossy().contains("-errors-"));
            assert_eq!(kept.is_some(), kind == "errors", "{kind}");
            if let Some(kept) = kept {
                let text = std::fs::read_to_string(kept.path()).unwrap();
                assert_eq!((text.matches("нет памяти").count(), text.matches("негодна").count()), (1, 1), "{text}");
            }
            let report = left(&folder, "test");
            assert_eq!(report.is_some(), !quiet, "{kind}");
            if let Some(report) = report {
                let text = std::fs::read_to_string(report).unwrap();
                assert!(text.contains("Проба 1.0") && text.contains("открываю сцену") && text.contains(trace), "{kind}: {text}");
            }
            assert_eq!(left(&folder, "test"), None, "об одном падении говорят один раз");
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}
