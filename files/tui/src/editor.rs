//! Editing the input line. The cursor counts characters.

fn byte(text: &str, cursor: usize) -> usize {
    text.char_indices().nth(cursor).map_or(text.len(), |(i, _)| i)
}

fn parts(c: char) -> bool {
    matches!(c, ' ' | '/' | ':' | '.' | '_' | '-')
}

/// Where the word before the cursor begins.
pub fn word_left(text: &str, cursor: usize) -> usize {
    let before: Vec<char> = text.chars().take(cursor).collect();
    let mut at = before.len();
    while at > 0 && parts(before[at - 1]) {
        at -= 1;
    }
    while at > 0 && !parts(before[at - 1]) {
        at -= 1;
    }
    at
}

/// Where the word after the cursor ends.
pub fn word_right(text: &str, cursor: usize) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let mut at = cursor.min(chars.len());
    while at < chars.len() && parts(chars[at]) {
        at += 1;
    }
    while at < chars.len() && !parts(chars[at]) {
        at += 1;
    }
    at
}

pub fn insert(text: &str, cursor: usize, added: &str) -> (String, usize) {
    let mut out = text.to_owned();
    out.insert_str(byte(text, cursor), added);
    (out, cursor + added.chars().count())
}

/// Take out the characters from `from` to `to`.
pub fn remove(text: &str, from: usize, to: usize) -> (String, usize) {
    let mut out = text.to_owned();
    out.replace_range(byte(text, from)..byte(text, to), "");
    (out, from)
}

/// Pasted text as one line that runs nothing: breaks become spaces, other control characters go.
pub fn pasted(text: &str) -> String {
    let text = text.trim_end_matches(['\r', '\n']);
    let text = text.replace("\r\n", " ").replace(['\n', '\r', '\t'], " ");
    text.chars().filter(|c| !c.is_control()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_wide_characters() {
        let text = "ab :mv дом/x";
        assert_eq!(word_left(text, 12), 11);
        assert_eq!(word_left(text, 11), 7);
        assert_eq!(word_right(text, 0), 2);
        assert_eq!(insert(text, 7, "é"), ("ab :mv éдом/x".into(), 8));
        assert_eq!(remove(text, 7, 10), ("ab :mv /x".into(), 7));
        assert_eq!(pasted("a\nrm\r\n"), "a rm");
        assert_eq!(pasted("a\u{1b}[b"), "a[b");
    }
}
