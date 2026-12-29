//! Языки программы: общие строки берутся из словарей редактора, свои лежат поверх.

pub use sabi_ui::i18n::dynamic;
use sabi_ui::i18n::{languages as all, set_language as choose};

const BUILT_IN: [(&str, &str, &[&str]); 3] = [
    ("en", "English", &[include_str!("../../pmx-app/lang/en.txt"), include_str!("../lang/en.txt")]),
    ("ja", "日本語", &[include_str!("../../pmx-app/lang/ja.txt"), include_str!("../lang/ja.txt")]),
    ("zh", "中文", &[include_str!("../../pmx-app/lang/zh.txt"), include_str!("../lang/zh.txt")]),
];

/// Какие имена костей и морфов показывать: японские, пока язык не английский и не русский.
static ENGLISH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Язык японский: у окон MMD на нём своя раскладка.
static JAPANESE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn languages() -> Vec<(String, String)> {
    all(&BUILT_IN)
}

/// Пункт меню MMD «Japanese Mode» и «English Mode»: переключает английский и тот язык, что был до него.
/// Возвращает название пункта и букву.
pub fn next_language(settings: &crate::settings::Settings) -> (String, &'static str) {
    let next = other(settings);
    match next.as_str() {
        "en" => ("English Mode".to_owned(), "E"),
        "ja" => ("Japanese Mode".to_owned(), "J"),
        "zh" => ("Chinese Mode".to_owned(), "C"),
        "ru" => ("Russian Mode".to_owned(), "R"),
        _ => (languages().into_iter().find(|l| l.0 == next).map_or(next, |l| l.1), ""),
    }
}

/// Язык, на который переключает этот пункт.
pub fn other(settings: &crate::settings::Settings) -> String {
    if settings.language == "en" { settings.other_language.clone() } else { "en".to_owned() }
}

/// Выбрать язык по коду. Неизвестный код включает русский.
pub fn set_language(code: &str) {
    choose(code, &BUILT_IN);
    ENGLISH.store(!matches!(code, "ja" | "zh"), std::sync::atomic::Ordering::Relaxed);
    JAPANESE.store(code == "ja", std::sync::atomic::Ordering::Relaxed);
}

pub fn japanese() -> bool {
    JAPANESE.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn prefers_english() -> bool {
    ENGLISH.load(std::sync::atomic::Ordering::Relaxed)
}

/// Имя для показа: английское, если оно есть и язык не восточный.
pub fn shown<'a>(name: &'a str, english: &'a str) -> &'a str {
    if prefers_english() && !english.trim().is_empty() { english } else { name }
}

#[cfg(test)]
mod tests {
    /// Все строки программы: из `t!` в исходниках и названия команд.
    fn used() -> Vec<String> {
        let mut found: Vec<String> = crate::command::Command::ALL.iter().map(|c| c.key().to_owned()).collect();
        let files = |folder: &str| std::fs::read_dir(env!("CARGO_MANIFEST_DIR").to_owned() + folder).unwrap().map(|f| f.unwrap().path());
        let own = files("/src").chain(files("/src/kinect")).filter(|f| f.is_file());
        let shared =
            ["/../sabi-ui/src/layouts.rs", "/../sabi-report/src/desk.rs"].map(|f| (env!("CARGO_MANIFEST_DIR").to_owned() + f).into());
        for file in own.chain(shared) {
            let text = std::fs::read_to_string(file).unwrap();
            for (at, _) in text.match_indices(concat!("t!", "(")) {
                // Не format! и не assert!.
                if text[..at].ends_with(char::is_alphanumeric) {
                    continue;
                }
                let tail = &text[at + 3..];
                let Some(tail) = tail.trim_start().strip_prefix('"') else { continue };
                let Some(end) = tail.match_indices('"').map(|m| m.0).find(|i| !tail[..*i].ends_with('\\')) else { continue };
                found.push(tail[..end].replace("\\\"", "\"").replace("\\n", "\n"));
            }
        }
        found.retain(|t| t.chars().any(|c| ('а'..='я').contains(&c)));
        found
    }

    #[test]
    fn every_text_is_translated() {
        let used = used();
        assert!(used.len() > 300, "строк нашлось {}", used.len());
        for (code, _, texts) in super::BUILT_IN {
            let known: std::collections::HashSet<String> =
                texts.iter().flat_map(|t| t.lines()).filter_map(|l| Some(l.split_once(" = ")?.0.replace("\\n", "\n"))).collect();
            let missing: Vec<_> = used.iter().filter(|t| !known.contains(*t)).collect();
            assert!(missing.is_empty(), "{code}: {missing:?}");
        }
    }

    #[test]
    fn dictionaries_are_sound() {
        for (code, _, texts) in super::BUILT_IN {
            for text in texts {
                assert_eq!(sabi_ui::i18n::mistakes(text), [""; 0], "{code}");
            }
        }
    }
}
