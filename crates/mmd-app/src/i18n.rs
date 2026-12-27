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

pub fn languages() -> Vec<(String, String)> {
    all(&BUILT_IN)
}

/// Выбрать язык по коду. Неизвестный код включает русский.
pub fn set_language(code: &str) {
    choose(code, &BUILT_IN);
    ENGLISH.store(!matches!(code, "ja" | "zh"), std::sync::atomic::Ordering::Relaxed);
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
    #[test]
    fn dictionaries_are_sound() {
        for (code, _, texts) in super::BUILT_IN {
            for text in texts {
                assert_eq!(sabi_ui::i18n::mistakes(text), [""; 0], "{code}");
            }
        }
    }
}
