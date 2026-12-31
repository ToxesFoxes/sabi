//! Файл не прочитался или не записался. В прежнем виде у каждого рода файлов своё окно с заголовком и словами MMD.

use std::path::Path;

use crate::app::App;
use crate::files;

/// Что читали.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Model,
    Accessory,
    Project,
    Motion,
    Sound,
    Picture,
    Video,
}

/// Номер ошибки, как его называет библиотека C: его MMD и показывает.
pub fn code(e: &std::io::Error) -> i32 {
    use std::io::ErrorKind as E;
    match e.kind() {
        E::NotFound => 2,
        E::PermissionDenied => 13,
        E::AlreadyExists => 17,
        E::StorageFull => 28,
        // Файл занят другой программой: Windows отвечает своим номером, а библиотека C — «нет доступа».
        _ if matches!(e.raw_os_error(), Some(32 | 33)) => 13,
        _ => 22,
    }
}

/// Заголовок и текст MMD о файле, который не прочитался. `None` — у MMD на такое слов нет: файл того рода, но испорчен.
fn words(kind: Kind, path: &Path) -> Option<(&'static str, String)> {
    let begins = |marks: &[&[u8]]| {
        let mut head = Vec::new();
        let read = std::fs::File::open(path).and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, 30), &mut head));
        read.is_ok() && marks.iter().any(|m| head.starts_with(m))
    };
    let closed = std::fs::File::open(path).err().map(|e| code(&e));
    Some(match (kind, closed) {
        (Kind::Model, Some(code)) => (t!("чтение файла"), t!("Файл модели не открывается: {}", code)),
        (Kind::Model, None) if !begins(&[b"Pmd", b"PMX", b"Pmx"]) => (t!("чтение файла"), t!("Это не модель MikuMikuDance!").to_owned()),
        (Kind::Project, Some(code)) => (t!("чтение файла"), t!("Файл не открывается: {}", code)),
        (Kind::Project, None) if !begins(&[b"Polygon Movie maker"]) => (t!("чтение файла"), t!("Это не проект MikuMikuDance!").to_owned()),
        (Kind::Project, None) if !begins(&[b"Polygon Movie maker 0001", b"Polygon Movie maker 0002"]) => {
            (t!("чтение файла"), t!("Этой версии pmm программа не знает!").to_owned())
        }
        // Заголовка у этого окна MMD нет.
        (Kind::Motion, Some(code)) => ("", t!("Файл не открывается: {}", code)),
        (Kind::Motion, None) if !begins(&[b"Vocaloid Motion Data"]) => {
            (t!("чтение движения"), t!("Это не движение Vocaloid Motion Data!").to_owned())
        }
        (Kind::Accessory, closed) => {
            // Рядом с `.vac` может не оказаться самого файла X.
            let lost = mmd_scene::Vac::is(path) && mmd_scene::Vac::read(path).is_ok_and(|v| !v.file.is_file());
            let text = if closed.is_some() || lost { t!("Файл X не найден!") } else { t!("Это не файл X.") };
            (t!("загрузить аксессуар"), text.to_owned())
        }
        (Kind::Sound, Some(_)) => (t!("чтение звука"), t!("Файл WAVE не найден!").to_owned()),
        (Kind::Sound, None) => ("WAVE", t!("Это не файл WAVE (PCM)!").to_owned()),
        (Kind::Picture, _) => (t!("чтение картинки"), t!("Картинка не открывается!").to_owned()),
        (Kind::Video, _) => (t!("чтение видео"), t!("Видео не открывается!").to_owned()),
        _ => return None,
    })
}

impl App {
    /// Сказать, что файл не прочитался: словами MMD, а в новом виде — причиной.
    pub(crate) fn unread(&mut self, kind: Kind, path: &Path, reason: impl Into<String>) {
        let reason = reason.into();
        match words(kind, path).filter(|_| self.is_legacy()) {
            Some((title, text)) => {
                sabi_ui::crash::note(format!("{}: {reason}", files::name(path)));
                self.inform(title, text);
            }
            None => self.fail(reason),
        }
    }

    /// То же о файле, который не записался. У проекта окно с заголовком, у движений и моделей — без.
    pub(crate) fn unwritten(&mut self, project: bool, e: &std::io::Error) {
        if !self.is_legacy() {
            return self.fail(t!("не удалось сохранить: {}", e));
        }
        sabi_ui::crash::note(format!("не записано: {e}"));
        self.inform(if project { t!("сохранение файла") } else { "" }, t!("Файл не сохраняется: {}", code(e)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_are_numbered_as_in_c() {
        let missing = std::fs::File::open(std::env::temp_dir().join("sabi-нет-такого-файла")).unwrap_err();
        assert_eq!(code(&missing), 2);
        assert_eq!(code(&std::io::ErrorKind::PermissionDenied.into()), 13);
        #[cfg(windows)]
        assert_eq!(code(&std::io::Error::from_raw_os_error(32)), 13);
    }
}
