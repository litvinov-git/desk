//! The markup the specification allows in a body: `<b>`, `<i>`, `<u>` and `<a href>` (and `<img>`, which is dropped),
//! with the five XML entities. Anything else, and anything unbalanced, is text. No XML parser: a tag is `<` up to the
//! next `>` if what is between is one of these.

/// A run of text with one style.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// Where `<a href>` pointed.
    pub link: Option<String>,
}

/// The text of a body with the tags read. Adjacent runs of one style are joined.
pub fn parse(source: &str) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    let (mut bold, mut italic, mut underline) = (0u32, 0u32, 0u32);
    let mut links: Vec<Option<String>> = Vec::new();
    let mut rest = source;
    let mut push = |text: &str, bold: u32, italic: u32, underline: u32, link: Option<&String>| {
        if text.is_empty() {
            return;
        }
        let style = (bold > 0, italic > 0, underline > 0, link);
        if let Some(last) = spans.last_mut()
            && (last.bold, last.italic, last.underline, last.link.as_ref()) == style
        {
            last.text.push_str(text);
            return;
        }
        spans.push(Span {
            text: text.to_string(),
            bold: style.0,
            italic: style.1,
            underline: style.2,
            link: link.cloned(),
        });
    };
    while !rest.is_empty() {
        let tag = rest.strip_prefix('<').and_then(|after| {
            let end = after.find('>')?;
            Some((&after[..end], &after[end + 1..]))
        });
        if let Some((inside, after)) = tag
            && let Some(kind) = Tag::read(inside)
        {
            match kind {
                Tag::Open(Name::B) => bold += 1,
                Tag::Open(Name::I) => italic += 1,
                Tag::Open(Name::U) => underline += 1,
                Tag::Open(Name::A(href)) => links.push(href),
                Tag::Close(Name::B) => bold = bold.saturating_sub(1),
                Tag::Close(Name::I) => italic = italic.saturating_sub(1),
                Tag::Close(Name::U) => underline = underline.saturating_sub(1),
                Tag::Close(Name::A(_)) => {
                    links.pop();
                }
                Tag::Drop => {}
            }
            rest = after;
            continue;
        }
        // Text up to the next `<` (this one, if it did not begin a tag, is text).
        let next = rest[1..].find('<').map_or(rest.len(), |i| i + 1);
        let (text, after) = rest.split_at(next);
        let link = links.iter().rev().find_map(|l| l.as_ref());
        push(&unescape(text), bold, italic, underline, link);
        rest = after;
    }
    spans
}

/// The body as plain text: the tags gone, the entities read.
pub fn plain(source: &str) -> String {
    parse(source).into_iter().map(|s| s.text).collect()
}

/// A body shown as it is: no tags read, but `&` and `<` as they are. Use for applications whose markup is off.
pub fn literal(source: &str) -> Vec<Span> {
    vec![Span { text: source.to_string(), ..Span::default() }]
}

enum Name {
    B,
    I,
    U,
    A(Option<String>),
}

enum Tag {
    Open(Name),
    Close(Name),
    /// `<img .../>`, `<br/>`: no text.
    Drop,
}

impl Tag {
    fn read(inside: &str) -> Option<Tag> {
        let inside = inside.trim();
        if let Some(name) = inside.strip_prefix('/') {
            return match name.trim() {
                "b" => Some(Tag::Close(Name::B)),
                "i" => Some(Tag::Close(Name::I)),
                "u" => Some(Tag::Close(Name::U)),
                "a" => Some(Tag::Close(Name::A(None))),
                _ => None,
            };
        }
        let self_closing = inside.ends_with('/');
        let inside = inside.trim_end_matches('/').trim();
        let (name, attributes) = inside.split_once(char::is_whitespace).unwrap_or((inside, ""));
        match name {
            "b" if !self_closing => Some(Tag::Open(Name::B)),
            "i" if !self_closing => Some(Tag::Open(Name::I)),
            "u" if !self_closing => Some(Tag::Open(Name::U)),
            "a" if !self_closing => Some(Tag::Open(Name::A(href(attributes)))),
            "img" | "br" => Some(Tag::Drop),
            _ => None,
        }
    }
}

/// The value of `href="…"` (or with single quotes).
fn href(attributes: &str) -> Option<String> {
    let at = attributes.find("href=")? + 5;
    let value = &attributes[at..];
    let quote = value.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let value = &value[1..];
    Some(unescape(&value[..value.find(quote)?]))
}

fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let entity = rest.find(';').filter(|end| *end <= 8).map(|end| (&rest[1..end], end));
        let replaced = entity.and_then(|(name, end)| {
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let digits = name.strip_prefix('#')?;
                    let code = match digits.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => digits.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, end))
        });
        match replaced {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_is_one_span() {
        let spans = parse("hello world");
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].text, "hello world");
    }

    #[test]
    fn styles_nest_and_join() {
        let spans = parse("a <b>b<i>c</i></b> d");
        let got: Vec<_> = spans.iter().map(|s| (s.text.as_str(), s.bold, s.italic)).collect();
        assert_eq!(got, [("a ", false, false), ("b", true, false), ("c", true, true), (" d", false, false)]);
    }

    #[test]
    fn links_keep_their_target() {
        let spans = parse(r#"see <a href="https://x.org/?a=1&amp;b=2">here</a>."#);
        assert_eq!(spans[1].link.as_deref(), Some("https://x.org/?a=1&b=2"));
        assert_eq!(plain(r#"see <a href="x">here</a>."#), "see here.");
    }

    #[test]
    fn unknown_tags_and_stray_brackets_are_text() {
        assert_eq!(plain("1 < 2 and <script>x</script>"), "1 < 2 and <script>x</script>");
        assert_eq!(plain("a <b unclosed"), "a <b unclosed");
        assert_eq!(plain("x<"), "x<");
    }

    #[test]
    fn unbalanced_close_is_harmless() {
        assert_eq!(plain("a</b>b</a>"), "ab");
    }

    #[test]
    fn entities() {
        assert_eq!(plain("&lt;b&gt; &amp; &quot;x&quot; &apos; &#65; &#x42; &bogus; &"), "<b> & \"x\" ' A B &bogus; &");
    }

    #[test]
    fn images_are_dropped() {
        assert_eq!(plain("a<img src=\"x\"/>b<br/>c"), "abc");
    }

    #[test]
    fn literal_keeps_everything() {
        assert_eq!(literal("<b>x</b>")[0].text, "<b>x</b>");
    }
}
