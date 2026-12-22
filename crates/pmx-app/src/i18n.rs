//! Языки интерфейса. Ключ перевода — сам русский текст: в коде он виден
//! как есть, а чего нет в словаре, остаётся по-русски.
//!
//! Словарь — текстовый файл строк «русский текст = перевод». Встроенные
//! лежат в `lang/`, свои можно положить в папку `lang` рядом с программой.

use std::collections::HashMap;
use std::fmt::Display;
use std::path::PathBuf;
use std::sync::RwLock;

type Table = HashMap<&'static str, &'static str>;

/// Словарь выбранного языка; у русского он пуст.
static CURRENT: RwLock<Option<Dictionary>> = RwLock::new(None);

struct Dictionary {
    exact: Table,
    /// Переводы с местами для значений — для готового текста из библиотек.
    patterns: Vec<(Vec<&'static str>, &'static str)>,
}

const BUILT_IN: [(&str, &str, &str); 3] = [
    ("en", "English", include_str!("../lang/en.txt")),
    ("ja", "日本語", include_str!("../lang/ja.txt")),
    ("zh", "中文", include_str!("../lang/zh.txt")),
];

fn folder() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join("lang"))
}

/// Доступные языки: код и название на самом языке.
pub fn languages() -> Vec<(String, String)> {
    let mut all = vec![("ru".to_owned(), "Русский".to_owned())];
    all.extend(BUILT_IN.iter().map(|(code, name, _)| ((*code).to_owned(), (*name).to_owned())));
    for entry in folder().and_then(|f| std::fs::read_dir(f).ok()).into_iter().flatten().flatten() {
        let path = entry.path();
        let code = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if path.extension().is_some_and(|e| e == "txt") && !all.iter().any(|(have, _)| *have == code) {
            all.push((code.clone(), code));
        }
    }
    all
}

/// Разобрать словарь поверх `base`: чего в нём нет, остаётся из `base`.
/// Перевод строки записан как `\n`, пробел по краям — `\s`, равенство внутри
/// русского текста — `\=`.
fn parse(text: &'static str, base: Option<Dictionary>) -> Dictionary {
    let Dictionary { mut exact, mut patterns } = base.unwrap_or(Dictionary { exact: Table::new(), patterns: Vec::new() });
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let Some((from, to)) = line.split_once(" = ") else { continue };
        let own = |text: &'static str| -> &'static str {
            if !text.contains('\\') {
                return text;
            }
            Box::leak(text.replace("\\n", "\n").replace("\\s", " ").replace("\\=", "=").into_boxed_str())
        };
        let (from, to) = (own(from.trim()), own(to.trim()));
        if to.is_empty() {
            continue;
        }
        exact.insert(from, to);
        if from.contains("{}") {
            let parts: Vec<&str> = from.split("{}").collect();
            patterns.retain(|(have, _)| *have != parts);
            patterns.push((parts, to));
        }
    }
    // Длинные образцы точнее коротких.
    patterns.sort_by_key(|(parts, _): &(Vec<&str>, &str)| std::cmp::Reverse(parts.iter().map(|p| p.len()).sum::<usize>()));
    Dictionary { exact, patterns }
}

/// Выбрать язык по коду. Неизвестный код включает русский.
pub fn set_language(code: &str) {
    let built_in = BUILT_IN.iter().find(|(have, ..)| *have == code).map(|(.., text)| *text);
    // Файл рядом с программой важнее встроенного: перевод можно поправить без пересборки.
    let own = folder().and_then(|f| std::fs::read_to_string(f.join(format!("{code}.txt"))).ok());
    let own = own.map(|text| &*Box::leak(text.into_boxed_str()));
    // Чего нет в словаре, понятнее показать по-английски, чем по-русски.
    let english = BUILT_IN.iter().find(|(have, ..)| *have == "en" && code != "ru").map(|(.., text)| *text);
    let known = built_in.or(own).is_some();
    let layers = [english, built_in, own].into_iter().flatten();
    let dictionary = layers.fold(None, |base, text| Some(parse(text, base)));
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = dictionary.filter(|_| known);
}

/// Надписи показываются как есть, без перевода.
pub fn is_russian() -> bool {
    CURRENT.read().unwrap_or_else(|e| e.into_inner()).is_none()
}

/// Перевести текст интерфейса.
pub fn tr(text: &'static str) -> &'static str {
    let current = CURRENT.read().unwrap_or_else(|e| e.into_inner());
    current.as_ref().and_then(|d| d.exact.get(text)).copied().unwrap_or(text)
}

/// Подставить значения в места `{}` по порядку.
pub fn fill(template: &str, values: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(template.len() + values.len() * 8);
    let mut values = values.iter();
    let mut rest = template;
    while let Some(at) = rest.find("{}") {
        out.push_str(&rest[..at]);
        if let Some(value) = values.next() {
            out.push_str(&value.to_string());
        }
        rest = &rest[at + 2..];
    }
    out.push_str(rest);
    out
}

/// Перевести готовый текст, пришедший из библиотек (замечания проверки,
/// отчёты, названия шагов отмены): значения в нём узнаются по образцам словаря.
pub fn dynamic(text: &str) -> String {
    let current = CURRENT.read().unwrap_or_else(|e| e.into_inner());
    let Some(d) = current.as_ref() else { return text.to_owned() };
    d.recognise(text)
}

impl Dictionary {
    /// Перевод текста, который целиком есть в словаре или подходит под образец.
    fn known(&self, text: &str) -> Option<String> {
        if let Some(found) = self.exact.get(text) {
            return Some((*found).to_owned());
        }
        self.patterns.iter().find_map(|(parts, to)| {
            // Значения сами могут быть текстом: «ошибка (раздел «…»)».
            let values: Vec<String> = matched(text, parts)?.iter().map(|v| self.recognise(v)).collect();
            let values: Vec<&dyn Display> = values.iter().map(|v| v as &dyn Display).collect();
            Some(fill(to, &values))
        })
    }

    fn recognise(&self, text: &str) -> String {
        // Без русских букв переводить нечего: имя файла, число, готовый перевод.
        if !text.chars().any(|c| matches!(c, 'А'..='я' | 'ё' | 'Ё')) {
            return text.to_owned();
        }
        if let Some(found) = self.known(text) {
            return found;
        }
        // «Имя файла: известное сообщение», а иначе — перечисление по частям.
        if let Some((name, message)) = text.split_once(": ")
            && let Some(message) = self.known(message)
        {
            return format!("{}: {message}", self.recognise(name));
        }
        for separator in ["; ", ", ", ": "] {
            if let Some((first, rest)) = text.split_once(separator) {
                return format!("{}{separator}{}", self.recognise(first), self.recognise(rest));
            }
        }
        text.to_owned()
    }
}

/// Значения на местах `{}`, если текст подходит под образец.
fn matched<'a>(text: &'a str, parts: &[&str]) -> Option<Vec<&'a str>> {
    let (first, rest) = parts.split_first()?;
    let mut left = text.strip_prefix(first)?;
    let mut values = Vec::new();
    for (n, part) in rest.iter().enumerate() {
        let last = n + 1 == rest.len();
        let at = match (last, part.is_empty()) {
            (true, true) => left.len(),
            (true, false) => left.ends_with(part).then(|| left.len() - part.len())?,
            (false, _) => left.find(part)?,
        };
        values.push(&left[..at]);
        left = &left[at + part.len()..];
    }
    Some(values)
}

/// `t!("текст")` — перевод; `t!("текст {}", значение)` — перевод с подстановкой.
#[macro_export]
macro_rules! t {
    ($text:literal) => {
        $crate::i18n::tr($text)
    };
    ($text:literal, $($value:expr),+ $(,)?) => {
        $crate::i18n::fill($crate::i18n::tr($text), &[$(&$value as &dyn std::fmt::Display),+])
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finished_text_is_recognised_by_patterns() {
        let d = parse(
            "Кость = Bone\nсоединения {} и {} = joints {} and {}\nкость №{} не существует = bone #{} is missing\n# пояснение = no\nбез перевода = \nпри X \\= 0 = at X = 0\n",
            None,
        );
        assert_eq!(d.exact.len(), 4);
        assert_eq!(d.exact.get("при X = 0"), Some(&"at X = 0"));
        assert_eq!(d.recognise("a.pmx: кость №3 не существует"), "a.pmx: bone #3 is missing");
        let values = |text: &'static str| d.patterns.iter().find_map(|(parts, to)| matched(text, parts).map(|v| (v, *to)));
        assert_eq!(values("кость №12 не существует"), Some((vec!["12"], "bone #{} is missing")));
        assert_eq!(values("соединения 1 и 2"), Some((vec!["1", "2"], "joints {} and {}")));
        assert_eq!(values("кость №12"), None);
        assert_eq!(fill("a {} b {}", &[&1, &"x"]), "a 1 b x");
    }

    /// У каждого перевода столько же мест для значений, сколько в исходном тексте.
    #[test]
    fn dictionaries_are_sound() {
        for (code, _, text) in BUILT_IN {
            for line in text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
                let (from, to) = line.split_once(" = ").unwrap_or_else(|| panic!("{code}: {line}"));
                assert_eq!(from.matches("{}").count(), to.matches("{}").count(), "{code}: {line}");
            }
        }
    }
}
