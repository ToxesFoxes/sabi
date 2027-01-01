//! Языки программы: общие строки берутся из словарей редактора, свои лежат поверх.

pub use sabi_ui::i18n::dynamic;
use sabi_ui::i18n::{languages as all, set_language as choose};

/// Один язык: код, название и словари от общего к своему.
type Built = (&'static str, &'static str, &'static [&'static str]);

const BUILT_IN: [Built; 3] = [
    ("en", "English", &[include_str!("../../pmx-app/lang/en.txt"), include_str!("../lang/en.txt")]),
    ("ja", "日本語", &[include_str!("../../pmx-app/lang/ja.txt"), include_str!("../lang/ja.txt")]),
    ("zh", "中文", &[include_str!("../../pmx-app/lang/zh.txt"), include_str!("../lang/zh.txt")]),
];

/// Подписи самого MMD: в прежнем виде они лежат поверх наших. Русский и китайский у нас свои.
const MMD: [Built; 2] = [
    ("en", "English", &[BUILT_IN[0].2[0], BUILT_IN[0].2[1], include_str!("../lang/mmd/en.txt")]),
    ("ja", "日本語", &[BUILT_IN[1].2[0], BUILT_IN[1].2[1], include_str!("../lang/mmd/ja.txt")]),
];

/// `own!`, окно и текст, — то же, что `t!`, но в этом окне прежнего вида у MMD своё слово:
/// в его словарях оно записано строкой «окно|текст = подпись».
macro_rules! own {
    ($place:literal, $text:literal) => {
        $crate::i18n::within(concat!($place, "|", $text), $text)
    };
    ($place:literal, $text:literal, $($value:expr),+ $(,)?) => {
        sabi_ui::i18n::fill($crate::i18n::within(concat!($place, "|", $text), $text), &[$(&$value as &dyn std::fmt::Display),+])
    };
}
pub(crate) use own;

/// Подпись MMD под именем `key`, а если её нет — обычный перевод.
pub fn within(key: &'static str, text: &'static str) -> &'static str {
    let found = sabi_ui::i18n::tr(key);
    if found == key { sabi_ui::i18n::tr(text) } else { found }
}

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

/// Какой язык и в каком виде окна сейчас загружен.
static CHOSEN: std::sync::Mutex<Option<(String, bool)>> = std::sync::Mutex::new(None);

/// Выбрать язык по коду, если он ещё не выбран; прежний вид окна говорит словами MMD. Неизвестный код включает русский.
pub fn set_language(code: &str, legacy: bool) {
    let mut chosen = CHOSEN.lock().unwrap_or_else(|e| e.into_inner());
    if chosen.as_ref().is_some_and(|c| c.0 == code && c.1 == legacy) {
        return;
    }
    *chosen = Some((code.to_owned(), legacy));
    // Английский остаётся запасным и у других языков, поэтому слова MMD лежат только поверх выбранного.
    let words = MMD.iter().find(|l| legacy && l.0 == code);
    choose(code, &BUILT_IN.map(|ours| words.copied().filter(|l| l.0 == ours.0).unwrap_or(ours)));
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
                found.extend(literal(&text[at + 3..]).map(|l| l.0));
            }
            found.extend(placed(&text).into_iter().map(|(_, text)| text));
        }
        found.retain(|t| t.chars().any(|c| ('а'..='я').contains(&c)));
        found
    }

    /// Строка в кавычках, с которой начинается `text`, и то, что за ней.
    fn literal(text: &str) -> Option<(String, &str)> {
        let tail = text.trim_start().strip_prefix('"')?;
        let end = tail.match_indices('"').map(|m| m.0).find(|i| !tail[..*i].ends_with('\\'))?;
        Some((tail[..end].replace("\\\"", "\"").replace("\\n", "\n"), &tail[end + 1..]))
    }

    /// Окна и тексты всех `own!`.
    fn placed(text: &str) -> Vec<(String, String)> {
        let calls = text.match_indices(concat!("own!", "(")).map(|(at, _)| &text[at + 5..]);
        calls
            .filter_map(|call| {
                let (place, rest) = literal(call)?;
                Some((place, literal(rest.trim_start().strip_prefix(',')?)?.0))
            })
            .collect()
    }

    /// Слова MMD не лежат зря: каждое кто-то показывает, оно не совпадает с обычным переводом и не портит пункт меню.
    #[test]
    fn words_of_mmd_are_all_used() {
        let used: std::collections::HashSet<String> = used().into_iter().collect();
        let folder = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap().map(|f| f.unwrap().path());
        let sources: Vec<String> = folder.filter(|f| f.is_file()).map(|f| std::fs::read_to_string(f).unwrap()).collect();
        let places: std::collections::HashSet<String> =
            sources.iter().flat_map(|t| placed(t)).map(|(place, text)| format!("{place}|{text}")).collect();
        let menus = include_str!("command.rs");
        for (code, _, texts) in super::MMD {
            let lines = |text: &'static str| text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once(" = "));
            let ours: std::collections::HashMap<&str, &str> = texts[..2].iter().flat_map(|t| lines(t)).collect();
            let all: std::collections::HashMap<&str, &str> = texts.iter().flat_map(|t| lines(t)).collect();
            let mut seen = std::collections::HashSet::new();
            assert!(texts[2].lines().all(|l| l.is_empty() || l.starts_with('#') || l.contains(" = ")), "{code}");
            for (key, word) in lines(texts[2]) {
                assert!(seen.insert(key), "{code}: «{key}» записано дважды");
                let plain = key.replace("\\n", "\n");
                let usual = match key.split_once('|') {
                    Some((_, text)) => {
                        assert!(places.contains(&plain), "{code}: «{key}» никто не показывает");
                        all.get(text).copied().unwrap_or(text)
                    }
                    None => {
                        assert!(used.contains(&plain), "{code}: «{key}» никто не показывает");
                        assert!(!menus.contains(&format!("\"{key}\"")), "{code}: «{key}» — ещё и пункт меню");
                        ours.get(key).copied().unwrap_or(key)
                    }
                };
                assert_ne!(word, usual, "{code}: «{key}» и так переведено");
            }
        }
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
