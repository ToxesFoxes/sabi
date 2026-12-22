//! Теги оригинального редактора: `<имя>текст</имя>` внутри английского
//! комментария модели и заметок материалов. Ими программы передают свои
//! данные, например путь к файлу «прочти меня».

/// Все теги текста по порядку. Имена сравниваются без учёта регистра.
pub fn list(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some((start, name, open_end)) = next_open(text, at) {
        let close = format!("</{name}>");
        match find_ignoring_case(&text[open_end..], &close) {
            Some(length) => {
                out.push((name.to_owned(), text[open_end..open_end + length].to_owned()));
                at = open_end + length + close.len();
            }
            None => at = start + 1,
        }
    }
    out
}

fn next_open(text: &str, from: usize) -> Option<(usize, &str, usize)> {
    let mut at = from;
    loop {
        let start = at + text.get(at..)?.find('<')?;
        let end = start + text[start..].find('>')?;
        let name = &text[start + 1..end];
        let good = !name.is_empty() && !name.starts_with('/') && !name.contains(['<', '\n', '\r']) && name.trim() == name;
        if good {
            return Some((start, name, end + 1));
        }
        at = start + 1;
    }
}

fn find_ignoring_case(text: &str, needle: &str) -> Option<usize> {
    let count = needle.chars().count();
    text.char_indices().map(|(i, _)| i).find(|i| {
        let part: String = text[*i..].chars().take(count).collect();
        part.to_lowercase() == needle.to_lowercase()
    })
}

/// Убрать все теги с этим именем.
pub fn remove(text: &str, name: &str) -> String {
    let mut text = text.to_owned();
    while let Some((start, _, open_end)) = find_tag(&text, name) {
        let close = format!("</{name}>");
        let Some(length) = find_ignoring_case(&text[open_end..], &close) else { break };
        text.replace_range(start..open_end + length + close.len(), "");
    }
    text.trim_end().to_owned()
}

fn find_tag<'a>(text: &'a str, name: &str) -> Option<(usize, &'a str, usize)> {
    let mut at = 0;
    while let Some(found) = next_open(text, at) {
        if found.1.to_lowercase() == name.to_lowercase() && find_ignoring_case(&text[found.2..], &format!("</{name}>")).is_some() {
            return Some(found);
        }
        at = found.0 + 1;
    }
    None
}

/// Задать тег: прежние теги с этим именем заменяются, новый встаёт в конец.
pub fn set(text: &str, name: &str, value: &str) -> String {
    let rest = remove(text, name);
    let gap = if rest.is_empty() { "" } else { "\r\n" };
    format!("{rest}{gap}<{name}>{value}</{name}>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_listed_set_and_removed() {
        let text = "Комментарий < 5\r\n<readme>прочти.txt</README>\r\n<автор>Имя\r\nвторая</автор> <битый>";
        assert_eq!(list(text), [("readme".to_owned(), "прочти.txt".to_owned()), ("автор".to_owned(), "Имя\r\nвторая".to_owned())]);
        let changed = set(text, "Readme", "новый.txt");
        assert_eq!(list(&changed).iter().filter(|(n, _)| n.eq_ignore_ascii_case("readme")).count(), 1);
        assert!(changed.contains("Комментарий < 5") && changed.ends_with("<Readme>новый.txt</Readme>"));
        assert_eq!(remove(&set("", "a", "b"), "A"), "");
        assert_eq!(set("", "a", "b"), "<a>b</a>");
    }
}
