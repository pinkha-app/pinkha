//! Files known by their name. A picture is named by a UUID alone; a PDF or a
//! video keeps the name it came with: `Report 2024-1f3a9c02.pdf`.

use uuid::Uuid;

const MARK_LENGTH: usize = 8;
const LONGEST_NAME: usize = 80;

/// The extension of `path`, in lower case, when it is one of `known`.
pub fn extension<'a>(path: &str, known: &[&'a str]) -> Option<&'a str> {
    let (stem, extension) = path.rsplit_once('.')?;
    if stem.is_empty() {
        return None;
    }
    known
        .iter()
        .copied()
        .find(|it| it.eq_ignore_ascii_case(extension))
}

/// The name to show: no folder, no extension of `known`, no mark of ours.
pub fn title<'a>(file: &'a str, known: &[&str]) -> &'a str {
    let name = file.rsplit('/').next().unwrap_or(file);
    let stem = match name.rsplit_once('.') {
        Some((stem, extension)) if known.iter().any(|it| it.eq_ignore_ascii_case(extension)) => {
            stem
        }
        _ => name,
    };
    match stem.rsplit_once('-') {
        Some((words, mark))
            if !words.is_empty()
                && mark.len() == MARK_LENGTH
                && mark.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) =>
        {
            words
        }
        _ => stem,
    }
}

/// `title` as a name no other file has, and that both a file system and a
/// wikilink can hold.
pub fn fresh(title: &str, extension: &str, unnamed: &str) -> String {
    let words: String = title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '#' | '^' | '[' | ']' | '|' | '%' | '*' | '?' | '"' | '<' | '>' => {
                ' '
            }
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let mut name = String::new();
    for word in words.split_whitespace() {
        let word: String = word.chars().take(LONGEST_NAME).collect();
        if name.chars().count() + word.chars().count() >= LONGEST_NAME && !name.is_empty() {
            break;
        }
        if !name.is_empty() {
            name.push(' ');
        }
        name.push_str(&word);
    }
    let name = name.trim_start_matches('.').trim_start();
    let name = if name.is_empty() { unnamed } else { name };
    let mark = Uuid::new_v4().simple().to_string();
    format!("{name}-{}.{extension}", &mark[..MARK_LENGTH])
}
