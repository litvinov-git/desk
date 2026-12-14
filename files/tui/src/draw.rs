//! The screen: the directory's path, the list, what Enter will do, the input line. Colours are the terminal's own.

use std::path::Path;

use files_core::{
    filter, label, line,
    listing::{Entry, Kind, SortKey, printable},
    session::{Confirm, Status},
};
use ratatui::{
    Frame,
    layout::{Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use unicode_width::UnicodeWidthChar;

use crate::app::{App, Over};

const DIM: Style = Style::new().add_modifier(Modifier::DIM);
const BOLD: Style = Style::new().add_modifier(Modifier::BOLD);
const LIT: Style = Style::new().fg(Color::Yellow);
const ERROR: Style = Style::new().fg(Color::Red);
const HIGHLIGHT: Color = Color::Indexed(238);

/// `text` cut to `width` columns, with `…` if it was longer.
fn cut(text: &str, width: usize) -> String {
    if text.chars().map(|c| c.width().unwrap_or(0)).sum::<usize>() <= width {
        return text.to_owned();
    }
    let mut used = 1;
    let mut out: String = text
        .chars()
        .take_while(|c| {
            used += c.width().unwrap_or(0);
            used <= width
        })
        .collect();
    if width > 0 {
        out.push('…');
    }
    out
}

fn columns(text: &str) -> usize {
    text.chars().map(|c| c.width().unwrap_or(0)).sum()
}

fn size(bytes: u64) -> String {
    let mut value = bytes as f64;
    for unit in ["B", "K", "M", "G", "T"] {
        if value < 999.5 {
            return match value {
                v if unit == "B" || v >= 9.95 => format!("{v:.0}{unit}"),
                v => format!("{v:.1}{unit}"),
            };
        }
        value /= 1024.0;
    }
    format!("{value:.0}P")
}

/// A path with the home directory written `~`.
fn short(path: &Path) -> String {
    let home = std::env::var_os("HOME");
    match home.as_deref().and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", printable(rest.as_os_str())),
        None => printable(path.as_os_str()),
    }
}

fn put(frame: &mut Frame, area: Rect, row: u16, line: Line) {
    if row < area.height {
        frame.render_widget(line, Rect { y: area.y + row, height: 1, ..area });
    }
}

fn header(app: &App, frame: &mut Frame, area: Rect) {
    let session = &app.session;
    let mut right = Vec::new();
    let sort = session.sort();
    if sort.key != SortKey::Name || sort.inverted {
        let name = match sort.key {
            SortKey::Name => "name",
            SortKey::Date => "date",
            SortKey::Size => "size",
            SortKey::Type => "type",
        };
        right.push(Span::styled(format!("{name}{}  ", if sort.inverted { " inverted" } else { "" }), DIM));
    }
    let marks = session.marks().len();
    if marks > 0 {
        let elsewhere = session.marked_elsewhere();
        let note = if elsewhere > 0 { format!(" ({elsewhere} not shown)") } else { String::new() };
        right.push(Span::styled(format!("{marks} marked{note}"), LIT));
    }
    let right = Line::from(right);
    let room = usize::from(area.width).saturating_sub(right.width() + 1);
    let title = match session.showing_marks() {
        true => format!("marked, to {}", short(session.dir())),
        false => short(session.dir()),
    };
    // The end of a long path says more than its start.
    let mut title = title;
    if columns(&title) > room {
        let keep: String = title.chars().rev().take(room.saturating_sub(1)).collect();
        title = std::iter::once('…').chain(keep.chars().rev()).collect();
    }
    put(frame, area, 0, Line::styled(title, BOLD));
    let width = (right.width() as u16).min(area.width);
    frame.render_widget(right, Rect { x: area.right() - width, width, height: 1, ..area });
}

struct Row<'a> {
    entry: &'a Entry,
    label: String,
    lit: bool,
    highlighted: bool,
}

fn row<'a>(row: Row, app: &App, filter: &str, width: usize) -> Line<'a> {
    let Row { entry, label, lit, highlighted } = row;
    let name = match app.session.showing_marks() {
        true => short(&entry.path),
        false => printable(&entry.name),
    };
    let detail = match app.session.sort().key {
        SortKey::Size if entry.is_dir() => String::new(),
        SortKey::Size => size(entry.size),
        SortKey::Date => entry.modified.map_or_else(String::new, |t| {
            chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M").to_string()
        }),
        _ => String::new(),
    };
    let base = if highlighted { Style::new().bg(HIGHLIGHT) } else { Style::new() };
    let mut style = match entry.kind {
        Kind::Dir => BOLD,
        Kind::DirLink => BOLD.fg(Color::Cyan),
        Kind::FileLink => Style::new().fg(Color::Cyan),
        Kind::BrokenLink => ERROR,
        Kind::Other => Style::new().fg(Color::Magenta),
        Kind::File if entry.executable => Style::new().fg(Color::Green),
        Kind::File => Style::new(),
    };
    let mut label_style = DIM;
    if lit {
        style = style.fg(Color::Yellow).add_modifier(Modifier::BOLD);
        label_style = LIT.add_modifier(Modifier::REVERSED | Modifier::BOLD);
    }
    let mut spans = vec![
        Span::styled(if lit { "▌" } else { " " }, LIT),
        Span::styled(label, label_style),
        Span::styled(" ", Style::new()),
    ];
    let slash = if entry.is_dir() { "/" } else { "" };
    let target = entry.target.as_ref().map_or_else(String::new, |t| format!(" → {}", printable(t.as_os_str())));
    let used: usize = spans.iter().map(Span::width).sum();
    let right = if detail.is_empty() { 0 } else { columns(&detail) + 1 };
    let room = width.saturating_sub(used + right);
    let shown = cut(&format!("{name}{slash}"), room);
    // Underline what the filter matched (it matched the bare name).
    let matched = if app.session.showing_marks() { Vec::new() } else { filter::positions(&name, filter) };
    let mut run = String::new();
    let mut underlined = false;
    for (i, c) in shown.chars().enumerate() {
        let hit = matched.contains(&(i as u32));
        if hit != underlined && !run.is_empty() {
            let style = if underlined { style.add_modifier(Modifier::UNDERLINED) } else { style };
            spans.push(Span::styled(std::mem::take(&mut run), style));
        }
        underlined = hit;
        run.push(c);
    }
    let last = if underlined { style.add_modifier(Modifier::UNDERLINED) } else { style };
    spans.push(Span::styled(run, last));
    spans.push(Span::styled(cut(&target, room.saturating_sub(columns(&shown))), DIM));
    let used: usize = spans.iter().map(Span::width).sum();
    spans.push(Span::raw(" ".repeat(width.saturating_sub(used + columns(&detail)))));
    spans.push(Span::styled(detail, DIM));
    Line::from(spans).style(base)
}

fn list(app: &mut App, frame: &mut Frame, area: Rect) {
    let rows = usize::from(area.height);
    app.rows = rows;
    app.top = area.y;
    if app.drawn != app.session.dir() {
        app.drawn = app.session.dir().to_path_buf();
        app.offset = 0;
    }
    let shown = app.session.shown().len();
    let cursor = app.session.cursor();
    app.offset = app.offset.min(shown.saturating_sub(rows)).min(cursor);
    if rows > 0 && cursor >= app.offset + rows {
        app.offset = cursor + 1 - rows;
    }
    if shown == 0 {
        let note = if app.session.count() == 0 { "empty directory" } else { "nothing matches" };
        put(frame, area, 0, Line::styled(format!("  {note}"), DIM));
        return;
    }
    let lit = app.session.lit();
    let wide = label::width(app.session.count());
    let filter = line::parse(app.session.line()).filter;
    for (n, (index, entry)) in app.session.shown().enumerate().skip(app.offset).take(rows) {
        let item = Row {
            entry,
            label: format!("{:<wide$}", label::label(index)),
            lit: lit.contains(&index),
            highlighted: n == cursor,
        };
        let line = row(item, app, &filter, usize::from(area.width));
        put(frame, area, (n - app.offset) as u16, line);
    }
}

fn help(app: &mut App, frame: &mut Frame, area: Rect, at: usize) {
    let keys = [
        ("type", "filter the list"),
        ("/a c eg", "select by labels and ranges; Enter marks them"),
        (":verb  or  space verb", "run a verb on what is lit, else on the highlighted entry"),
        ("enter", "enter the directory, open the file, run the line"),
        ("alt-enter", "quit into the highlighted directory (or open the file and quit)"),
        ("esc", "undo one step: line, marks, directory"),
        ("tab", "complete a verb or path; else mark and go down"),
        ("up down, alt-i alt-k", "move"),
        ("left right, alt-j alt-l", "parent, enter (arrows: on an empty line)"),
        ("ctrl-u ctrl-k ctrl-w", "delete to the start, to the end, a word"),
        ("?", "this list, on an empty line"),
    ];
    let mut lines: Vec<(String, String)> = keys.iter().map(|&(k, d)| (k.into(), d.into())).collect();
    lines.push((String::new(), String::new()));
    for verb in app.session.config().verbs.all() {
        let mut name = format!("{} {}", verb.name, verb.usage);
        if let Some(shortcut) = &verb.shortcut {
            name = format!("{} ({shortcut})", name.trim_end());
        }
        let keys: Vec<String> = verb.keys.iter().map(|k| k.name()).collect();
        let keys = if keys.is_empty() { String::new() } else { format!("  [{}]", keys.join(" ")) };
        lines.push((name, format!("{}{keys}", verb.description)));
    }
    let at = at.min(lines.len().saturating_sub(usize::from(area.height)));
    app.over = Over::Help(at);
    app.rows = usize::from(area.height);
    let left = lines.iter().map(|l| columns(&l.0)).max().unwrap_or(0).min(usize::from(area.width) / 2);
    for (row, (key, does)) in lines.iter().skip(at).enumerate().take(usize::from(area.height)) {
        let key = cut(key, left);
        let pad = " ".repeat(left + 2 - columns(&key));
        let does = cut(does, usize::from(area.width).saturating_sub(left + 2));
        let line = Line::from(vec![Span::styled(key, BOLD), Span::raw(pad), Span::raw(does)]);
        put(frame, area, row as u16, line);
    }
}

fn confirm(confirm: &Confirm, frame: &mut Frame, area: Rect) {
    put(frame, area, 0, Line::styled(confirm.question.clone(), ERROR.add_modifier(Modifier::BOLD)));
    let room = usize::from(area.height.saturating_sub(2));
    let all = confirm.lines.len();
    let listed = if all > room { room.saturating_sub(1) } else { all };
    for (row, line) in confirm.lines.iter().take(listed).enumerate() {
        put(
            frame,
            area,
            row as u16 + 1,
            Line::raw(format!("  {}", cut(line, usize::from(area.width).saturating_sub(2)))),
        );
    }
    if listed < all {
        put(frame, area, listed as u16 + 1, Line::styled(format!("  … and {} more", all - listed), ERROR));
    }
}

/// The input line, scrolled so that the cursor is on it.
fn input(app: &App, frame: &mut Frame, area: Rect) {
    let text: Vec<char> = app.session.line().chars().map(|c| if c.is_control() { '?' } else { c }).collect();
    let room = usize::from(area.width).saturating_sub(3);
    let wide = |from: usize, to: usize| text[from..to].iter().map(|c| c.width().unwrap_or(0)).sum::<usize>();
    let cursor = app.cursor.min(text.len());
    let mut from = 0;
    while from < cursor && wide(from, cursor) > room {
        from += 1;
    }
    let shown: String = text[from..].iter().collect();
    put(frame, area, 0, Line::from(vec![Span::styled("> ", DIM), Span::raw(cut(&shown, room + 1))]));
    if matches!(app.over, Over::Nothing) && area.width > 2 {
        frame.set_cursor_position(Position::new(area.x + 2 + wide(from, cursor) as u16, area.y));
    }
}

pub fn draw(app: &mut App, frame: &mut Frame) {
    let area = frame.area();
    if area.height < 4 || area.width < 8 {
        put(frame, area, 0, Line::raw(cut("too small", usize::from(area.width))));
        return;
    }
    let part = |y: u16, height: u16| Rect { y: area.y + y, height, ..area };
    let body = part(1, area.height - 3);
    header(app, frame, part(0, 1));
    match &app.over {
        Over::Nothing => list(app, frame, body),
        Over::Help(at) => help(app, frame, body, *at),
        Over::Confirm(question) => confirm(question, frame, body),
    }
    let status = match &app.over {
        Over::Confirm(_) => Line::styled("y deletes, any other key keeps", BOLD),
        Over::Help(_) => Line::default(),
        Over::Nothing => match app.session.status() {
            Status::Empty => Line::default(),
            Status::Info(text) => Line::styled(cut(&text, usize::from(area.width)), DIM),
            Status::Error(text) => Line::styled(cut(&printable(text.as_ref()), usize::from(area.width)), ERROR),
        },
    };
    put(frame, part(area.height - 2, 1), 0, status);
    input(app, frame, part(area.height - 1, 1));
}

#[cfg(test)]
mod tests {
    use super::*;
    use files_core::{config::Config, session::Session};
    use ratatui::{Terminal, backend::TestBackend};

    fn screen(app: &mut App, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|f| draw(app, f)).unwrap();
        let buffer = terminal.backend().buffer().clone();
        (0..height)
            .map(|y| (0..width).map(|x| buffer[(x, y)].symbol()).collect::<String>().trim_end().to_owned())
            .collect()
    }

    #[test]
    fn labels_marks_and_hostile_names_on_screen() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..30 {
            std::fs::write(dir.path().join(format!("file{i:02}")), "").unwrap();
        }
        std::fs::write(dir.path().join("zz\u{1b}]0;x\u{7}\u{202e}"), "").unwrap();
        let mut app = App::new(Session::new(dir.path(), Config::default(), false).unwrap());
        app.session.set_line("/ab d");
        let lines = screen(&mut app, 40, 10);
        assert!(lines[1].starts_with("▌a  file00"), "{lines:?}");
        assert!(lines[2].starts_with("▌b  file01"));
        assert!(lines[3].starts_with(" c  file02"));
        assert!(lines[8].starts_with("Enter marks 3 entries"), "{lines:?}");
        assert_eq!(lines[9], "> /ab d");
        app.session.set_line("");
        app.session.move_by(100);
        let lines = screen(&mut app, 40, 10);
        assert_eq!(lines[7], " e1 zz?]0;x??", "{lines:?}");
        // Narrow and tiny screens draw something.
        screen(&mut app, 9, 4);
        screen(&mut app, 3, 1);
    }

    #[test]
    fn sizes_and_cuts() {
        assert_eq!(
            (size(0), size(999), size(1024), size(20 << 20)),
            ("0B".into(), "999B".into(), "1.0K".into(), "20M".into())
        );
        assert_eq!(cut("abcdef", 4), "abc…");
        assert_eq!(cut("日本語", 4), "日…");
        assert_eq!(cut("ab", 0), "");
    }
}
