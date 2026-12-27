//! Языки интерфейса: словари редактора поверх общего разбора.

pub use sabi_ui::i18n::{dynamic, fill, is_russian, tr};

const BUILT_IN: [(&str, &str, &[&str]); 3] = [
    ("en", "English", &[include_str!("../lang/en.txt")]),
    ("ja", "日本語", &[include_str!("../lang/ja.txt")]),
    ("zh", "中文", &[include_str!("../lang/zh.txt")]),
];

/// Доступные языки: код и название на самом языке.
pub fn languages() -> Vec<(String, String)> {
    sabi_ui::i18n::languages(&BUILT_IN)
}

/// Выбрать язык по коду. Неизвестный код включает русский.
pub fn set_language(code: &str) {
    sabi_ui::i18n::set_language(code, &BUILT_IN);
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
