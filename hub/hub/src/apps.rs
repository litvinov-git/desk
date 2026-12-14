//! The applications: XDG desktop entries, fuzzy search over them and launching.

use std::{
    collections::HashSet,
    env, fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
};

/// One launchable application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    /// The desktop file's name without `.desktop`.
    pub id: String,
    pub name: String,
    /// What it is: the comment, or else the generic name.
    pub description: String,
    pub keywords: String,
    /// An icon name or an absolute path.
    pub icon: String,
    /// The icon of its kind of application, by its categories: for one whose own cannot be shown. May be empty.
    pub kind: &'static str,
    pub exec: String,
    pub terminal: bool,
    /// When the desktop file was put here, in seconds: its status change time, which a package manager does not
    /// carry over from the build.
    pub added: i64,
}

/// The directories applications are listed in, the user's first.
pub fn directories() -> Vec<PathBuf> {
    let home = env::var_os("HOME").map(PathBuf::from);
    let data_home = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home.map(|h| h.join(".local/share")));
    let data_dirs = env::var("XDG_DATA_DIRS").unwrap_or_default();
    let data_dirs = if data_dirs.is_empty() { "/usr/local/share:/usr/share".to_string() } else { data_dirs };
    data_home
        .into_iter()
        .chain(data_dirs.split(':').filter(|d| !d.is_empty()).map(PathBuf::from))
        .map(|d| d.join("applications"))
        .collect()
}

/// Every shown application, sorted by name. The first directory defining an id wins.
pub fn load() -> Vec<App> {
    let desktop = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for dir in directories() {
        let mut files = Vec::new();
        collect(&dir, &dir, &mut files);
        files.sort();
        for (id, path) in files {
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Some(app) = fs::read_to_string(&path).ok().and_then(|t| parse(&id, &t, &desktop, installed)) {
                apps.push(App { added: fs::metadata(&path).map_or(0, |m| m.ctime()), ..app });
            }
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// The `.desktop` files under `dir`; a subdirectory is part of the id (`a/b.desktop` is `a-b`).
fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for path in entries.flatten().map(|e| e.path()) {
        if path.is_dir() {
            collect(root, &path, out);
        } else if path.extension().is_some_and(|e| e == "desktop")
            && let Ok(relative) = path.strip_prefix(root)
        {
            let id = relative.with_extension("").to_string_lossy().replace('/', "-");
            out.push((id, path));
        }
    }
}

/// Whether `program` can be run: an executable file at that path, or under that name in `PATH`.
fn installed(program: &str) -> bool {
    let executable = |p: &Path| p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
    if program.contains('/') {
        return executable(Path::new(program));
    }
    env::var_os("PATH").is_none_or(|path| env::split_paths(&path).any(|dir| executable(&dir.join(program))))
}

/// The escapes of a desktop entry's string value (`\s`, `\n`, `\t`, `\r`, `\\`).
fn unescape(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            other => {
                out.push('\\');
                out.extend(other);
            }
        }
    }
    out
}

/// The arguments of an unescaped `Exec` line, without their quotes.
fn arguments(exec: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut arg: Option<String> = None;
    let mut quoted = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                arg.get_or_insert_default();
            }
            '\\' if quoted => arg.get_or_insert_default().extend(chars.next()),
            c if c.is_whitespace() && !quoted => args.extend(arg.take()),
            c => arg.get_or_insert_default().push(c),
        }
    }
    args.extend(arg);
    args
}

/// The program an `Exec` line runs, looking past `env VAR=value`. `None` when only a shell could tell.
fn program(exec: &str) -> Option<String> {
    let mut args = arguments(exec).into_iter();
    let mut program = args.next()?;
    if program == "env" || program == "/usr/bin/env" {
        program = args.find(|a| !a.contains('='))?;
        if program.starts_with('-') {
            return None;
        }
    }
    (!program.contains(['$', '`', '~'])).then_some(program)
}

/// The categories that have an icon in the themes, as (category, icon), the more telling first.
const KINDS: [(&str, &str); 16] = [
    ("TerminalEmulator", "utilities-terminal"),
    ("TextEditor", "accessories-text-editor"),
    ("WebBrowser", "web-browser"),
    ("FileManager", "system-file-manager"),
    ("Calculator", "accessories-calculator"),
    ("Game", "applications-games"),
    ("Graphics", "applications-graphics"),
    ("AudioVideo", "applications-multimedia"),
    ("Audio", "applications-multimedia"),
    ("Video", "applications-multimedia"),
    ("Development", "applications-development"),
    ("Office", "applications-office"),
    ("Network", "applications-internet"),
    ("Settings", "preferences-system"),
    ("System", "applications-system"),
    ("Utility", "applications-utilities"),
];

/// The icon of the kind of application `categories` say, empty if they say none of `KINDS`.
fn kind(categories: &[String]) -> &'static str {
    KINDS.iter().find(|(category, _)| categories.iter().any(|c| c == category)).map_or("", |(_, icon)| icon)
}

/// The application a desktop entry describes, unless it is hidden, not an application, not for this desktop, or not
/// installed: its `TryExec` or the program of its `Exec` is not one `installed` finds (entries outlive removed
/// programs).
pub fn parse(id: &str, text: &str, desktop: &str, installed: impl Fn(&str) -> bool) -> Option<App> {
    let mut in_entry = false;
    let mut fields = std::collections::HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if in_entry && let Some((key, value)) = line.split_once('=') {
            // Keys with a locale (`Name[ru]`) are left out: the plain name is shown.
            if !key.contains('[') {
                fields.entry(key.trim().to_string()).or_insert_with(|| value.trim().to_string());
            }
        }
    }
    let field = |key: &str| fields.get(key).map(String::as_str).unwrap_or("");
    let yes = |key: &str| field(key) == "true";
    if field("Type") != "Application" || yes("NoDisplay") || yes("Hidden") || field("Exec").is_empty() {
        return None;
    }
    let list = |key: &str| field(key).split(';').filter(|s| !s.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let current: Vec<&str> = desktop.split(':').collect();
    let only = list("OnlyShowIn");
    if !only.is_empty() && !only.iter().any(|d| current.contains(&d.as_str())) {
        return None;
    }
    if list("NotShowIn").iter().any(|d| current.contains(&d.as_str())) {
        return None;
    }
    let try_exec = unescape(field("TryExec"));
    if !try_exec.is_empty() && !installed(&try_exec) {
        return None;
    }
    if program(&unescape(field("Exec"))).is_some_and(|p| !installed(&p)) {
        return None;
    }
    let description = if field("Comment").is_empty() { field("GenericName") } else { field("Comment") };
    Some(App {
        id: id.to_string(),
        name: field("Name").to_string(),
        description: description.to_string(),
        keywords: list("Keywords").join(" "),
        icon: field("Icon").to_string(),
        kind: kind(&list("Categories")),
        exec: field("Exec").to_string(),
        terminal: yes("Terminal"),
        added: 0,
    })
    .filter(|a| !a.name.is_empty())
}

impl App {
    /// The command line to run: the `Exec` line without its field codes (`%f`, `%U`, ...), in a terminal if needed.
    pub fn command(&self) -> String {
        let exec = strip_codes(&self.exec);
        if self.terminal {
            let terminal = env::var("TERMINAL").unwrap_or_else(|_| "xterm".to_string());
            format!("{terminal} -e {exec}")
        } else {
            exec
        }
    }

    /// Starts it, detached.
    pub fn launch(&self) {
        run(&self.command());
    }
}

/// Removes the field codes of an `Exec` line; `%%` is a percent sign.
pub fn strip_codes(exec: &str) -> String {
    let mut out = String::new();
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        // Any other code is dropped with its letter.
        if chars.next() == Some('%') {
            out.push('%');
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The command line a search can be run as: the query, if its first word is a program that can be run.
pub fn command(query: &str) -> Option<&str> {
    let query = query.trim();
    let program = query.split_whitespace().next()?;
    let home = program.strip_prefix("~/").zip(env::var("HOME").ok());
    let program = home.map_or_else(|| program.to_string(), |(rest, home)| format!("{home}/{rest}"));
    installed(&program).then_some(query)
}

/// Runs `command` in a shell, detached: it goes to the background and the shell exits, so no zombie is left.
pub fn run(command: &str) {
    // On lines of its own, so that a command ending in `&` or `;` is still one.
    if let Err(err) = Command::new("sh").arg("-c").arg(format!("{{\n{command}\n}} &")).status() {
        eprintln!("hub: could not start {command}: {err}");
    }
}

/// What of an app is searched: the name counts most, then keywords and the description, then the file's name.
fn texts(a: &App) -> [(&str, u32); 4] {
    [(a.name.as_str(), 4), (a.keywords.as_str(), 2), (a.description.as_str(), 1), (a.id.as_str(), 1)]
}

/// The indices of the apps matching `query`, best first. Without a query, all of them in their order (by name).
pub fn search(apps: &[App], query: &str) -> Vec<usize> {
    deskkit::search::weighted(apps.iter().map(texts), query)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRY: &str = "[Desktop Entry]\nType=Application\nName=Firefox\nName[ru]=Лиса\nComment=Web browser\n\
        Exec=firefox %u\nIcon=firefox\nKeywords=internet;www;\n\n[Desktop Action new]\nName=New window\nExec=firefox --new\n";

    fn app(name: &str, description: &str) -> App {
        App {
            id: name.to_lowercase(),
            name: name.into(),
            description: description.into(),
            keywords: String::new(),
            icon: String::new(),
            kind: "",
            exec: "true".into(),
            terminal: false,
            added: 0,
        }
    }

    #[test]
    fn an_entry_is_read_without_its_actions_or_locales() {
        let app = parse("firefox", ENTRY, "", |_| true).unwrap();
        assert_eq!(
            (app.name.as_str(), app.exec.as_str(), app.keywords.as_str()),
            ("Firefox", "firefox %u", "internet www")
        );
        assert_eq!(app.command(), "firefox");
    }

    #[test]
    fn hidden_and_foreign_entries_are_left_out() {
        let shown = |text: &str, desktop: &str| parse("x", text, desktop, |_| true).is_some();
        assert!(!shown(&ENTRY.replace("Type=Application", "Type=Application\nNoDisplay=true"), ""));
        assert!(!shown(&ENTRY.replace("Type=Application", "Type=Application\nOnlyShowIn=GNOME;"), "desk"));
        assert!(!shown(&ENTRY.replace("Type=Application", "Type=Link"), ""));
    }

    #[test]
    fn entries_of_removed_programs_are_left_out() {
        let shown = |text: &str| parse("x", text, "", |p| p == "firefox" || p == "/opt/a b/run").is_some();
        let exec = |line: &str| ENTRY.replace("Exec=firefox %u", line);
        assert!(shown(ENTRY));
        assert!(!shown(&exec("Exec=gone %u")));
        assert!(!shown(&exec("Exec=firefox\nTryExec=/opt/gone")));
        assert!(shown(&exec("Exec=\"/opt/a b/run\" %F")));
        assert!(shown(&exec("Exec=env \"PREFIX=/a b\" X=1 firefox")));
        assert!(!shown(&exec("Exec=env X=1 gone")));
        // Left to the shell.
        assert!(shown(&exec("Exec=$HOME/run")));
    }

    #[test]
    fn a_missing_program_is_not_installed() {
        assert!(installed("sh") && installed("/bin/sh"));
        assert!(!installed("no-such-program-here") && !installed("/etc/passwd"));
    }

    #[test]
    fn field_codes_go_and_percent_stays() {
        assert_eq!(strip_codes("sh -c 'echo 100%%' %F"), "sh -c 'echo 100%'");
    }

    #[test]
    fn a_line_starting_with_a_program_is_a_command() {
        assert_eq!(command(" sh -c true "), Some("sh -c true"));
        assert_eq!(command("/bin/sh"), Some("/bin/sh"));
        assert_eq!(command("no-such-program-here x"), None);
        assert_eq!(command(""), None);
    }

    #[test]
    fn search_is_fuzzy_and_the_name_wins() {
        let apps =
            [app("Files", "Browse the file system"), app("Firefox", "Web browser"), app("Calculator", "Do sums")];
        assert_eq!(search(&apps, ""), vec![0, 1, 2]);
        assert_eq!(search(&apps, "ffx"), vec![1]);
        assert_eq!(search(&apps, "fi")[..2], [0, 1]);
        assert_eq!(search(&apps, "web br"), vec![1]);
        assert!(search(&apps, "zzzq").is_empty());
    }
}
