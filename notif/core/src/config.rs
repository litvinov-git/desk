//! `~/.config/desk/notif.toml`, in the shape of mako's config with TOML's syntax.
//!
//! ```toml
//! max-visible = 5            # global keys (see `Globals`)
//! max-history = 50
//! group-by = ["app-name"]
//! default-timeout = 5000     # the keys of `Settings` at the top level apply to everything
//!
//! [mode.do-not-disturb]      # like mako's `[mode=do-not-disturb]`
//! invisible = true
//!
//! [[rule]]                   # like mako's `[app-name=Spotify urgency=low]`
//! match = { app-name = "Spotify", urgency = "low" }
//! ignore = true
//!
//! [look]                     # not read here: handed to the popups, over `theme.toml`
//! ```
//!
//! Every notification takes the settings of each rule that matches it, in order: the built-in ones, the top level,
//! `[mode.*]` sections by name, `[[rule]]` entries in the file's order; a later one overrides an earlier one key by
//! key. A criterion is a string (the whole text must be equal) or `{ regex = "…" }`.

use std::{collections::BTreeMap, fmt, path::Path};

use regex::Regex;
use serde::{Deserialize, Deserializer};

use crate::model::{Notice, Urgency};

/// The mode `makoctl mode` calls the one that is on without being asked for, and the do-not-disturb mode this daemon
/// knows by name.
pub const DEFAULT_MODE: &str = "default";
pub const DND_MODE: &str = "do-not-disturb";

/// What a notification is treated as, once the rules have spoken. Every key of the file's rules and top level.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Settings {
    /// Milliseconds before a notification expires when the application did not say (-1); 0 is never.
    pub default_timeout: Option<u32>,
    /// Use `default-timeout` always, whatever the application asked for.
    pub ignore_timeout: Option<bool>,
    /// Drop it on arrival: it gets an id, and nothing else happens (no popup, no history, no signal).
    pub ignore: Option<bool>,
    /// Keep it, but do not show it (mako's `invisible`).
    pub invisible: Option<bool>,
    /// Keep it in the history when it closes.
    pub history: Option<bool>,
    /// Read `<b>`, `<i>`, `<u>`, `<a>` in the body; off shows the text as it is.
    pub markup: Option<bool>,
    /// Show the actions (the popups' buttons).
    pub actions: Option<bool>,
}

impl Settings {
    fn apply(&mut self, over: &Settings) {
        macro_rules! take {
            ($($field:ident),*) => { $(if over.$field.is_some() { self.$field = over.$field.clone(); })* };
        }
        take!(default_timeout, ignore_timeout, ignore, invisible, history, markup, actions);
    }
}

/// The settings, all of them decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub default_timeout: u32,
    pub ignore_timeout: bool,
    pub ignore: bool,
    pub invisible: bool,
    pub history: bool,
    pub markup: bool,
    pub actions: bool,
}

impl Default for Resolved {
    fn default() -> Self {
        Resolved {
            default_timeout: 5000,
            ignore_timeout: false,
            ignore: false,
            invisible: false,
            history: true,
            markup: true,
            actions: true,
        }
    }
}

/// What a notification is told apart by: for `group-by`, and in criteria.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Field {
    AppName,
    Urgency,
    Category,
    Summary,
    Body,
    DesktopEntry,
}

impl Field {
    pub fn value(self, notice: &Notice) -> &str {
        match self {
            Field::AppName => &notice.app_name,
            Field::Urgency => notice.hints.urgency.name(),
            Field::Category => notice.hints.category.as_deref().unwrap_or(""),
            Field::Summary => &notice.summary,
            Field::Body => &notice.body,
            Field::DesktopEntry => notice.hints.desktop_entry.as_deref().unwrap_or(""),
        }
    }
}

/// The keys that are not per notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Globals {
    /// How many are shown at once; the rest wait, counted as hidden.
    pub max_visible: usize,
    /// How many closed ones are kept; 0 keeps none.
    pub max_history: usize,
    /// Notifications that are equal in all of these are shown together, and dismissed together by `dismiss group`.
    pub group_by: Vec<Field>,
}

impl Default for Globals {
    fn default() -> Self {
        Globals { max_visible: 5, max_history: 50, group_by: Vec::new() }
    }
}

/// A criterion on text.
#[derive(Debug, Clone)]
pub enum Pattern {
    Exact(String),
    Regex(Regex),
}

impl PartialEq for Pattern {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Pattern::Exact(a), Pattern::Exact(b)) => a == b,
            (Pattern::Regex(a), Pattern::Regex(b)) => a.as_str() == b.as_str(),
            _ => false,
        }
    }
}

impl Pattern {
    fn matches(&self, text: &str) -> bool {
        match self {
            Pattern::Exact(want) => want == text,
            Pattern::Regex(re) => re.is_match(text),
        }
    }
}

impl<'de> Deserialize<'de> for Pattern {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Text(String),
            Regex { regex: String },
        }
        match Raw::deserialize(d)? {
            Raw::Text(t) => Ok(Pattern::Exact(t)),
            Raw::Regex { regex } => Regex::new(&regex).map(Pattern::Regex).map_err(serde::de::Error::custom),
        }
    }
}

/// `match = { … }` of a rule: all that are given must hold.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Criteria {
    pub app_name: Option<Pattern>,
    pub urgency: Option<Urgency>,
    pub category: Option<Pattern>,
    pub summary: Option<Pattern>,
    pub body: Option<Pattern>,
    pub desktop_entry: Option<Pattern>,
    /// The mode must be one of those on.
    pub mode: Option<String>,
}

impl Criteria {
    pub fn matches(&self, notice: &Notice, modes: &[String]) -> bool {
        let text =
            |pattern: &Option<Pattern>, field: Field| pattern.as_ref().is_none_or(|p| p.matches(field.value(notice)));
        text(&self.app_name, Field::AppName)
            && self.urgency.is_none_or(|u| u == notice.hints.urgency)
            && text(&self.category, Field::Category)
            && text(&self.summary, Field::Summary)
            && text(&self.body, Field::Body)
            && text(&self.desktop_entry, Field::DesktopEntry)
            && self.mode.as_ref().is_none_or(|m| modes.contains(m))
    }
}

/// Criteria with the settings they give.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rule {
    pub criteria: Criteria,
    pub settings: Settings,
}

/// The whole configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub globals: Globals,
    pub rules: Vec<Rule>,
    /// `[look]`, for the popups and the center.
    pub look: toml::Table,
}

impl Default for Config {
    fn default() -> Self {
        Config::builtin()
    }
}

/// An error in the file, as one line to print.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(pub String);

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConfigError {}

const GLOBAL_KEYS: [&str; 3] = ["max-visible", "max-history", "group-by"];

impl Config {
    /// What there is without a file. A critical notification does not expire by itself; do-not-disturb keeps what
    /// comes in out of sight except what is critical.
    pub fn builtin() -> Config {
        let rule = |criteria: Criteria, settings: Settings| Rule { criteria, settings };
        let critical = Criteria { urgency: Some(Urgency::Critical), ..Criteria::default() };
        let dnd = Criteria { mode: Some(DND_MODE.into()), ..Criteria::default() };
        Config {
            globals: Globals::default(),
            rules: vec![
                rule(critical.clone(), Settings { default_timeout: Some(0), ..Settings::default() }),
                rule(dnd.clone(), Settings { invisible: Some(true), ..Settings::default() }),
                rule(
                    Criteria { urgency: Some(Urgency::Critical), ..dnd },
                    Settings { invisible: Some(false), ..Settings::default() },
                ),
            ],
            look: toml::Table::new(),
        }
    }

    /// Reads the file; a missing one is the built-in config. An error leaves it to the caller to keep what it had.
    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        match std::fs::read_to_string(path) {
            Ok(text) => Config::parse(&text).map_err(|e| ConfigError(format!("{}: {e}", path.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::builtin()),
            Err(e) => Err(ConfigError(format!("{}: {e}", path.display()))),
        }
    }

    /// Parses a file's text on top of the built-in config.
    pub fn parse(text: &str) -> Result<Config, ConfigError> {
        let mut table: toml::Table = text.parse().map_err(|e: toml::de::Error| ConfigError(e.message().to_string()))?;
        let bad = |what: &str, e: toml::de::Error| ConfigError(format!("{what}: {}", e.message()));

        let mut config = Config::builtin();
        let mut raw_globals = toml::Table::new();
        for key in GLOBAL_KEYS {
            if let Some(value) = table.remove(key) {
                raw_globals.insert(key.into(), value);
            }
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "kebab-case", deny_unknown_fields)]
        struct RawGlobals {
            max_visible: Option<usize>,
            max_history: Option<usize>,
            group_by: Option<Vec<Field>>,
        }
        let g: RawGlobals = raw_globals.try_into().map_err(|e| bad("global keys", e))?;
        if let Some(v) = g.max_visible {
            config.globals.max_visible = v.max(1);
        }
        if let Some(v) = g.max_history {
            config.globals.max_history = v;
        }
        if let Some(v) = g.group_by {
            config.globals.group_by = v;
        }

        if let Some(look) = table.remove("look") {
            config.look = look.try_into().map_err(|_| ConfigError("look: must be a table".into()))?;
        }
        let rules = table.remove("rule");
        let modes = table.remove("mode");

        // What is left at the top level is the settings for everything.
        let top: Settings = table.try_into().map_err(|e| bad("top level", e))?;
        config.rules.push(Rule { criteria: Criteria::default(), settings: top });

        if let Some(modes) = modes {
            let modes: BTreeMap<String, Settings> = modes.try_into().map_err(|e| bad("[mode]", e))?;
            for (name, settings) in modes {
                let criteria = Criteria { mode: Some(name), ..Criteria::default() };
                config.rules.push(Rule { criteria, settings });
            }
        }
        if let Some(rules) = rules {
            let toml::Value::Array(rules) = rules else { return Err(ConfigError("rule: must be [[rule]]".into())) };
            for (n, rule) in rules.into_iter().enumerate() {
                let what = format!("[[rule]] number {}", n + 1);
                let toml::Value::Table(mut rule) = rule else {
                    return Err(ConfigError(format!("{what}: not a table")));
                };
                let criteria = match rule.remove("match") {
                    Some(m) => m.try_into().map_err(|e| bad(&what, e))?,
                    None => Criteria::default(),
                };
                let settings = rule.try_into().map_err(|e| bad(&what, e))?;
                config.rules.push(Rule { criteria, settings });
            }
        }
        Ok(config)
    }

    /// The settings of a notice, with the modes that are on.
    pub fn resolve(&self, notice: &Notice, modes: &[String]) -> Resolved {
        let mut set = Settings::default();
        for rule in self.rules.iter().filter(|r| r.criteria.matches(notice, modes)) {
            set.apply(&rule.settings);
        }
        let d = Resolved::default();
        Resolved {
            default_timeout: set.default_timeout.unwrap_or(d.default_timeout),
            ignore_timeout: set.ignore_timeout.unwrap_or(d.ignore_timeout),
            ignore: set.ignore.unwrap_or(d.ignore),
            invisible: set.invisible.unwrap_or(d.invisible),
            history: set.history.unwrap_or(d.history),
            markup: set.markup.unwrap_or(d.markup),
            actions: set.actions.unwrap_or(d.actions),
        }
    }

    /// What notices are grouped by, as one string; `None` without `group-by`.
    pub fn group_key(&self, notice: &Notice) -> Option<String> {
        if self.globals.group_by.is_empty() {
            return None;
        }
        let parts: Vec<&str> = self.globals.group_by.iter().map(|f| f.value(notice)).collect();
        Some(parts.join("\u{1f}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(app: &str, urgency: Urgency, summary: &str) -> Notice {
        let mut n = Notice { app_name: app.into(), summary: summary.into(), ..Notice::default() };
        n.hints.urgency = urgency;
        n
    }

    fn modes(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn builtin_defaults() {
        let c = Config::builtin();
        let normal = c.resolve(&notice("a", Urgency::Normal, "s"), &modes(&["default"]));
        assert_eq!(normal, Resolved::default());
        let critical = c.resolve(&notice("a", Urgency::Critical, "s"), &modes(&["default"]));
        assert_eq!(critical.default_timeout, 0);
    }

    #[test]
    fn dnd_hides_all_but_critical() {
        let c = Config::builtin();
        let on = modes(&["default", DND_MODE]);
        assert!(c.resolve(&notice("a", Urgency::Normal, "s"), &on).invisible);
        assert!(!c.resolve(&notice("a", Urgency::Critical, "s"), &on).invisible);
        assert!(!c.resolve(&notice("a", Urgency::Normal, "s"), &modes(&["default"])).invisible);
    }

    #[test]
    fn a_full_file() {
        let c = Config::parse(
            r#"
            max-visible = 3
            max-history = 7
            group-by = ["app-name", "urgency"]
            default-timeout = 8000
            markup = false

            [look]
            width = 300

            [mode.do-not-disturb]
            invisible = true

            [[rule]]
            match = { app-name = "Spotify", urgency = "low" }
            ignore = true

            [[rule]]
            match = { summary = { regex = "^Build (ok|failed)$" } }
            history = false
            default-timeout = 1000
            "#,
        )
        .unwrap();
        assert_eq!(c.globals.max_visible, 3);
        assert_eq!(c.globals.max_history, 7);
        assert_eq!(c.globals.group_by, [Field::AppName, Field::Urgency]);
        assert_eq!(c.look["width"].as_integer(), Some(300));
        let m = modes(&["default"]);
        let spot = c.resolve(&notice("Spotify", Urgency::Low, "x"), &m);
        assert!(spot.ignore && !spot.markup && spot.default_timeout == 8000);
        assert!(!c.resolve(&notice("Spotify", Urgency::Normal, "x"), &m).ignore);
        let build = c.resolve(&notice("ci", Urgency::Normal, "Build ok"), &m);
        assert!(!build.history && build.default_timeout == 1000);
        assert!(c.resolve(&notice("ci", Urgency::Normal, "Build okay"), &m).history);
    }

    #[test]
    fn later_rules_win_and_mode_criteria_stack() {
        let c = Config::parse(
            r#"
            [[rule]]
            match = { mode = "do-not-disturb", app-name = "chat" }
            invisible = false
            "#,
        )
        .unwrap();
        let on = modes(&["default", DND_MODE]);
        assert!(!c.resolve(&notice("chat", Urgency::Normal, "x"), &on).invisible);
        assert!(c.resolve(&notice("mail", Urgency::Normal, "x"), &on).invisible);
    }

    #[test]
    fn mistakes_are_named() {
        for (text, needle) in [
            ("max-visible = \"x\"", "global"),
            ("colour = 1", "top level"),
            ("[[rule]]\nmatch = { nope = 1 }", "rule"),
            ("[[rule]]\nmatch = { summary = { regex = \"(\" } }", "rule"),
            ("[[rule]]\nbogus = 1", "rule"),
            ("= =", ""),
        ] {
            let err = Config::parse(text).unwrap_err();
            assert!(err.0.contains(needle), "{text}: {err}");
        }
    }

    #[test]
    fn max_visible_is_at_least_one() {
        assert_eq!(Config::parse("max-visible = 0").unwrap().globals.max_visible, 1);
    }

    #[test]
    fn group_keys() {
        let c = Config::parse("group-by = [\"app-name\"]").unwrap();
        assert_eq!(c.group_key(&notice("a", Urgency::Low, "1")), c.group_key(&notice("a", Urgency::Normal, "2")));
        assert_ne!(c.group_key(&notice("a", Urgency::Low, "1")), c.group_key(&notice("b", Urgency::Low, "1")));
        assert_eq!(Config::builtin().group_key(&notice("a", Urgency::Low, "1")), None);
    }

    #[test]
    fn the_sample_file_is_the_builtin_config() {
        let sample = Config::parse(include_str!("../../resources/notif.toml")).unwrap();
        let (a, b) = (Config::builtin(), sample);
        let m = modes(&["default", DND_MODE]);
        for urgency in [Urgency::Low, Urgency::Normal, Urgency::Critical] {
            for modes in [&m[..1], &m[..]] {
                let n = notice("x", urgency, "s");
                assert_eq!(a.resolve(&n, modes), b.resolve(&n, modes));
            }
        }
        assert_eq!(a.globals, b.globals);
    }

    #[test]
    fn missing_file_is_the_builtin() {
        assert_eq!(Config::load(Path::new("/nonexistent/notif.toml")).unwrap(), Config::builtin());
    }
}
