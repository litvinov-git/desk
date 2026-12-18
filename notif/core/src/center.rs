//! The queue: what is on screen, what waits, what was closed. Pure state: it never reads a clock (the caller passes
//! `Now`), never sleeps (the caller asks [`Center::next_deadline`] and calls [`Center::tick`] when it comes) and never
//! talks to anything: what the outside must hear comes out as [`Effect`]s, collected by [`Center::take_effects`].
//!
//! Order: the newest is first. With `group-by`, notifications of one group are together, the groups in order of their
//! newest member. The first `max-visible` of those that are not invisible are shown, the rest wait.

use std::{collections::VecDeque, fmt, sync::Arc};

use crate::{
    config::{Config, DEFAULT_MODE},
    model::{CloseReason, Image, Millis, Notice, Notification, Now},
    wire::{Event, Info, Target},
};

/// What the application must be told, as D-Bus signals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signal {
    Closed { id: u32, reason: CloseReason },
    ActionInvoked { id: u32, key: String },
}

/// One shown notification, as the popups need it.
#[derive(Debug, Clone)]
pub struct Shown {
    pub notification: Arc<Notification>,
    /// Changes whenever the content does (a replacement); equal revisions are the same picture.
    pub rev: u64,
    /// Set with `group-by`; equal for the members of a group.
    pub group: Option<String>,
    /// Its place among the group's members that are not invisible, newest first, from 0.
    pub group_index: usize,
    pub group_size: usize,
    /// Read the tags of the body (`markup::parse`), or show it as it is (`markup::literal`).
    pub markup: bool,
    /// Show the actions as buttons.
    pub actions: bool,
    /// When it expires, if it does; for a line that runs out.
    pub timeout: Option<Timeout>,
}

/// When a notification expires, on the clock of [`Now::mono`] (the one of [`Visible::now`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeout {
    /// From its arrival (or its replacement) to its expiry.
    pub total: Millis,
    /// The moment it expires.
    pub deadline: Millis,
}

impl Timeout {
    /// How much of the time is left at `now`, 1 at the arrival to 0 at the expiry.
    pub fn left(&self, now: Millis) -> f32 {
        if self.total == 0 {
            return 0.0;
        }
        (self.deadline.saturating_sub(now) as f32 / self.total as f32).clamp(0.0, 1.0)
    }
}

/// What is to be on screen, in order from the first (the top).
#[derive(Debug, Clone, Default)]
pub struct Visible {
    pub items: Vec<Shown>,
    /// How many more would be shown if there were room (`max-visible`).
    pub waiting: usize,
    /// The time, as the clock of [`Timeout`] has it, when the list was handed to the presenter (0 until then).
    pub now: Millis,
}

impl Visible {
    pub fn ids(&self) -> Vec<u32> {
        self.items.iter().map(|s| s.notification.id).collect()
    }
}

/// What a call changed outside the center.
#[derive(Debug, Clone)]
// Effects are short lived, in a vector drained at once: boxing the events would only add allocations.
#[allow(clippy::large_enum_variant)]
pub enum Effect {
    /// A D-Bus signal to send.
    Signal(Signal),
    /// An event for the control socket's subscribers.
    Event(Event),
    /// What is shown changed: hand it to the presenter.
    Visible(Box<Visible>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CenterError {
    NotFound(u32),
    NoAction(String),
    /// Nothing is shown, so there is nothing to act on.
    Nothing,
    BadMode(String),
}

impl fmt::Display for CenterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CenterError::NotFound(id) => write!(f, "no notification {id}"),
            CenterError::NoAction(key) => write!(f, "no action \"{key}\""),
            CenterError::Nothing => f.write_str("no notification is shown"),
            CenterError::BadMode(name) => write!(f, "\"{name}\" is not a mode name"),
        }
    }
}

impl std::error::Error for CenterError {}

struct Entry {
    n: Arc<Notification>,
    deadline: Option<Millis>,
    /// When the timer was started.
    born: Millis,
    read: bool,
    rev: u64,
}

struct Kept {
    n: Arc<Notification>,
    read: bool,
    reason: CloseReason,
}

pub struct Center {
    config: Config,
    modes: Vec<String>,
    next_id: u32,
    next_rev: u64,
    active: Vec<Entry>,
    history: VecDeque<Kept>,
    outbox: Vec<Effect>,
    /// What the presenter was last given: the signature of it.
    shown: Vec<(u32, u64, bool, bool, usize, usize)>,
    waiting: usize,
}

impl Center {
    pub fn new(config: Config) -> Center {
        Center {
            config,
            modes: vec![DEFAULT_MODE.to_string()],
            next_id: 1,
            next_rev: 1,
            active: Vec::new(),
            history: VecDeque::new(),
            outbox: Vec::new(),
            shown: Vec::new(),
            waiting: 0,
        }
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn modes(&self) -> &[String] {
        &self.modes
    }

    /// What happened since the last call.
    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.outbox)
    }

    /// The earliest time something expires, on the caller's clock.
    pub fn next_deadline(&self) -> Option<Millis> {
        self.active.iter().filter_map(|e| e.deadline).min()
    }

    fn fresh_id(&mut self) -> u32 {
        loop {
            let id = self.next_id;
            self.next_id = if id == u32::MAX { 1 } else { id + 1 };
            let taken = self.active.iter().any(|e| e.n.id == id) || self.history.iter().any(|k| k.n.id == id);
            if id != 0 && !taken {
                return id;
            }
        }
    }

    fn deadline(&self, notice: &Notice, now: Now) -> Option<Millis> {
        let set = self.config.resolve(notice, &self.modes);
        let ms = match notice.expire_timeout {
            t if t > 0 && !set.ignore_timeout => t as u32,
            0 if !set.ignore_timeout => 0,
            _ => set.default_timeout,
        };
        (ms > 0).then(|| now.mono.saturating_add(Millis::from(ms)))
    }

    fn rev(&mut self) -> u64 {
        self.next_rev += 1;
        self.next_rev
    }

    /// A notification arrives, new or replacing one (`replaces_id`, or the same `x-canonical-private-synchronous` of
    /// the same application). Gives its id.
    pub fn notify(&mut self, notice: Notice, now: Now) -> u32 {
        let set = self.config.resolve(&notice, &self.modes);
        let at = self.active.iter().position(|e| {
            let id_match = notice.replaces_id != 0 && e.n.id == notice.replaces_id;
            let same = notice.hints.synchronous.is_some()
                && e.n.notice.hints.synchronous == notice.hints.synchronous
                && e.n.notice.app_name == notice.app_name;
            id_match || same
        });
        let id = match at {
            Some(i) => self.active[i].n.id,
            None => self.fresh_id(),
        };
        if set.ignore {
            if let Some(i) = at {
                self.remove_at(i, CloseReason::Closed, false);
            }
            self.finish();
            return id;
        }
        let deadline = self.deadline(&notice, now);
        let rev = self.rev();
        match at {
            Some(i) => {
                let time = self.active[i].n.time;
                let n = Arc::new(Notification { id, time, notice });
                self.active[i] = Entry { n, deadline, born: now.mono, read: false, rev };
                let info = self.info_of(i);
                self.outbox.push(Effect::Event(Event::Replaced { notification: info }));
            }
            None => {
                let n = Arc::new(Notification { id, time: now.unix, notice });
                self.active.insert(0, Entry { n, deadline, born: now.mono, read: false, rev });
                let info = self.info_of(0);
                self.outbox.push(Effect::Event(Event::Added { notification: info }));
            }
        }
        self.finish();
        id
    }

    /// `CloseNotification`.
    pub fn close(&mut self, id: u32) -> Result<(), CenterError> {
        let at = self.position(id)?;
        self.remove_at(at, CloseReason::Closed, true);
        self.finish();
        Ok(())
    }

    /// Closes what `target` names, as dismissed by the user. Gives the ids closed.
    pub fn dismiss(&mut self, target: Target) -> Result<Vec<u32>, CenterError> {
        let ids: Vec<u32> = match target {
            Target::Id(id) => {
                self.position(id)?;
                vec![id]
            }
            Target::Latest => self.layout().0.first().map(|&i| vec![self.active[i].n.id]).unwrap_or_default(),
            Target::Group(id) => {
                let at = self.position(id)?;
                match self.config.group_key(&self.active[at].n.notice) {
                    None => vec![id],
                    Some(key) => self
                        .active
                        .iter()
                        .filter(|e| self.config.group_key(&e.n.notice).as_ref() == Some(&key))
                        .map(|e| e.n.id)
                        .collect(),
                }
            }
            Target::All => self.active.iter().map(|e| e.n.id).collect(),
        };
        // Oldest first, so that the history ends up with the newest on top.
        for &id in ids.iter().rev() {
            if let Ok(at) = self.position(id) {
                self.remove_at(at, CloseReason::Dismissed, true);
            }
        }
        self.finish();
        Ok(ids)
    }

    /// Runs an action: the application is told, then the notification is dismissed unless it is resident. `id`
    /// absent is the one on top; `key` absent is `default`. Gives the id.
    pub fn invoke(&mut self, id: Option<u32>, key: Option<&str>) -> Result<u32, CenterError> {
        let id = match id {
            Some(id) => id,
            None => self.layout().0.first().map(|&i| self.active[i].n.id).ok_or(CenterError::Nothing)?,
        };
        let at = self.position(id)?;
        let key = key.unwrap_or("default");
        let entry = &mut self.active[at];
        if !entry.n.notice.actions.iter().any(|a| a.key == key) {
            return Err(CenterError::NoAction(key.to_string()));
        }
        let resident = entry.n.notice.hints.resident;
        entry.read = true;
        self.outbox.push(Effect::Signal(Signal::ActionInvoked { id, key: key.to_string() }));
        self.outbox.push(Effect::Event(Event::Invoked { id, action: key.to_string() }));
        if !resident {
            self.remove_at(at, CloseReason::Dismissed, true);
        }
        self.finish();
        Ok(id)
    }

    /// Closes what ran out of time by `now`.
    pub fn tick(&mut self, now: Now) {
        let mut due: Vec<(Millis, std::cmp::Reverse<usize>, u32)> = (0..self.active.len())
            .filter_map(|i| {
                self.active[i]
                    .deadline
                    .filter(|d| *d <= now.mono)
                    .map(|d| (d, std::cmp::Reverse(i), self.active[i].n.id))
            })
            .collect();
        // In the order they ran out (the older first among equals), so that the history is in order.
        due.sort();
        for (.., id) in due {
            if let Ok(at) = self.position(id) {
                self.remove_at(at, CloseReason::Expired, true);
            }
        }
        self.finish();
    }

    /// Brings one back from the history (the newest if `id` is absent), at the top, with a new timer.
    pub fn restore(&mut self, id: Option<u32>, now: Now) -> Result<u32, CenterError> {
        let at = match id {
            Some(id) => self.history.iter().position(|k| k.n.id == id).ok_or(CenterError::NotFound(id))?,
            None => (!self.history.is_empty()).then_some(0).ok_or(CenterError::Nothing)?,
        };
        let kept = self.history.remove(at).expect("position is in range");
        let deadline = self.deadline(&kept.n.notice, now);
        let rev = self.rev();
        let id = kept.n.id;
        self.active.insert(0, Entry { n: kept.n, deadline, born: now.mono, read: kept.read, rev });
        let info = self.info_of(0);
        self.outbox.push(Effect::Event(Event::Added { notification: info }));
        self.finish();
        Ok(id)
    }

    /// Marks read: one (`id`) or all. Gives how many changed.
    pub fn mark_read(&mut self, id: Option<u32>) -> Result<usize, CenterError> {
        let mut changed = Vec::new();
        for e in &mut self.active {
            if id.is_none_or(|i| i == e.n.id) && !e.read {
                e.read = true;
                changed.push(e.n.id);
            }
        }
        let mut found = self.active.iter().any(|e| Some(e.n.id) == id);
        for k in &mut self.history {
            found |= Some(k.n.id) == id;
            if id.is_none_or(|i| i == k.n.id) && !k.read {
                k.read = true;
                changed.push(k.n.id);
            }
        }
        if let Some(id) = id
            && !found
        {
            return Err(CenterError::NotFound(id));
        }
        if !changed.is_empty() {
            self.outbox.push(Effect::Event(Event::Read { ids: changed.clone(), all: id.is_none() }));
        }
        Ok(changed.len())
    }

    pub fn clear_history(&mut self) {
        if !self.history.is_empty() {
            self.history.clear();
            self.outbox.push(Effect::Event(Event::HistoryCleared));
        }
    }

    /// Removes a notification from the history, closing it first (without keeping it) if it is active.
    pub fn forget(&mut self, id: u32) -> Result<u32, CenterError> {
        let mut found = false;
        if let Ok(at) = self.position(id) {
            found = true;
            self.remove_at(at, CloseReason::Dismissed, false);
            self.finish();
        }
        if let Some(at) = self.history.iter().position(|k| k.n.id == id) {
            found = true;
            self.history.remove(at);
            self.outbox.push(Effect::Event(Event::Forgotten { id }));
        }
        if found { Ok(id) } else { Err(CenterError::NotFound(id)) }
    }

    /// The modes that are on afterwards. A mode name is a word without spaces.
    pub fn mode(&mut self, op: crate::wire::ModeOp) -> Result<Vec<String>, CenterError> {
        use crate::wire::ModeOp::*;
        let valid = |n: &str| !n.is_empty() && !n.contains(char::is_whitespace);
        let before = self.modes.clone();
        match op {
            Get => {}
            Set(names) => {
                if let Some(bad) = names.iter().find(|n| !valid(n)) {
                    return Err(CenterError::BadMode(bad.clone()));
                }
                self.modes = names;
            }
            Add(name) | Toggle(name) if !valid(&name) => return Err(CenterError::BadMode(name)),
            Add(name) => {
                if !self.modes.contains(&name) {
                    self.modes.push(name);
                }
            }
            Remove(name) => self.modes.retain(|m| *m != name),
            Toggle(name) => match self.modes.iter().position(|m| *m == name) {
                Some(i) => {
                    self.modes.remove(i);
                }
                None => self.modes.push(name),
            },
        }
        let mut seen = Vec::new();
        self.modes.retain(|m| {
            let new = !seen.contains(m);
            seen.push(m.clone());
            new
        });
        if self.modes.is_empty() {
            self.modes.push(DEFAULT_MODE.to_string());
        }
        if self.modes != before {
            self.outbox.push(Effect::Event(Event::Mode { modes: self.modes.clone() }));
            self.finish();
        }
        Ok(self.modes.clone())
    }

    /// Takes a new config: what is shown is worked out again, the timers are left as they are.
    pub fn set_config(&mut self, config: Config) {
        self.config = config;
        self.history.truncate(self.config.globals.max_history);
        self.outbox.push(Effect::Event(Event::Reloaded));
        self.finish();
    }

    /// The active ones, newest first.
    pub fn list(&self) -> Vec<Info> {
        let shown = self.layout().0;
        (0..self.active.len()).map(|i| self.info_with(i, shown.contains(&i))).collect()
    }

    /// The closed ones, newest first.
    pub fn history(&self) -> Vec<Info> {
        self.history.iter().map(|k| self.info(&k.n, k.read, false, Some(k.reason))).collect()
    }

    pub fn image(&self, id: u32) -> Option<Arc<Image>> {
        let from_active = self.active.iter().find(|e| e.n.id == id).map(|e| &e.n);
        let from_history = self.history.iter().find(|k| k.n.id == id).map(|k| &k.n);
        from_active.or(from_history)?.notice.hints.image.clone()
    }

    /// What is to be on screen now.
    pub fn visible(&self) -> Visible {
        let (shown, waiting, groups) = self.layout();
        let items = shown
            .into_iter()
            .map(|i| {
                let e = &self.active[i];
                let set = self.config.resolve(&e.n.notice, &self.modes);
                let group = self.config.group_key(&e.n.notice);
                let (group_index, group_size) = groups[i];
                Shown {
                    notification: e.n.clone(),
                    rev: e.rev,
                    group,
                    group_index,
                    group_size,
                    markup: set.markup,
                    actions: set.actions,
                    timeout: e.deadline.map(|deadline| Timeout { total: deadline.saturating_sub(e.born), deadline }),
                }
            })
            .collect();
        Visible { items, waiting, now: 0 }
    }

    pub fn snapshot(&self) -> crate::wire::Snapshot {
        crate::wire::Snapshot { active: self.list(), history: self.history(), modes: self.modes.clone() }
    }

    fn position(&self, id: u32) -> Result<usize, CenterError> {
        self.active.iter().position(|e| e.n.id == id).ok_or(CenterError::NotFound(id))
    }

    /// The indices into `active` that are shown, in order; how many wait; and for every active one its place in its
    /// group and the group's size.
    fn layout(&self) -> (Vec<usize>, usize, Vec<(usize, usize)>) {
        let eligible: Vec<usize> = (0..self.active.len())
            .filter(|&i| !self.config.resolve(&self.active[i].n.notice, &self.modes).invisible)
            .collect();
        let keys: Vec<Option<String>> =
            eligible.iter().map(|&i| self.config.group_key(&self.active[i].n.notice)).collect();
        let mut order: Vec<usize> = Vec::new();
        let mut groups = vec![(0, 1); self.active.len()];
        if self.config.globals.group_by.is_empty() {
            order = (0..eligible.len()).collect();
        } else {
            let mut seen: Vec<&Option<String>> = Vec::new();
            for key in &keys {
                if seen.contains(&key) {
                    continue;
                }
                seen.push(key);
                let members: Vec<usize> = (0..eligible.len()).filter(|&j| &keys[j] == key).collect();
                for (n, &j) in members.iter().enumerate() {
                    groups[eligible[j]] = (n, members.len());
                }
                order.extend(members);
            }
        }
        let max = self.config.globals.max_visible;
        let shown: Vec<usize> = order.iter().take(max).map(|&j| eligible[j]).collect();
        (shown, order.len().saturating_sub(max), groups)
    }

    fn info_of(&self, at: usize) -> Info {
        let shown = self.layout().0;
        self.info_with(at, shown.contains(&at))
    }

    fn info_with(&self, at: usize, visible: bool) -> Info {
        let e = &self.active[at];
        self.info(&e.n, e.read, visible, None)
    }

    fn info(&self, n: &Notification, read: bool, visible: bool, reason: Option<CloseReason>) -> Info {
        let h = &n.notice.hints;
        Info {
            id: n.id,
            app_name: n.notice.app_name.clone(),
            app_icon: n.notice.app_icon.clone(),
            summary: n.notice.summary.clone(),
            body: n.notice.body.clone(),
            urgency: h.urgency,
            category: h.category.clone(),
            desktop_entry: h.desktop_entry.clone(),
            actions: n.notice.actions.clone(),
            time: n.time,
            read,
            value: h.value,
            group: self.config.group_key(&n.notice),
            has_image: h.image.is_some(),
            image_path: h.image_path.clone(),
            transient: h.transient,
            resident: h.resident,
            visible,
            reason,
        }
    }

    /// Takes one out of the active ones: to the history if its rules and the spec allow, and the signal and event.
    fn remove_at(&mut self, at: usize, reason: CloseReason, keep: bool) {
        let entry = self.active.remove(at);
        let id = entry.n.id;
        let read = entry.read || matches!(reason, CloseReason::Dismissed | CloseReason::Closed);
        let set = self.config.resolve(&entry.n.notice, &self.modes);
        let max = self.config.globals.max_history;
        if keep && set.history && !entry.n.notice.hints.transient && max > 0 {
            self.history.push_front(Kept { n: entry.n, read, reason });
            self.history.truncate(max);
        }
        self.outbox.push(Effect::Signal(Signal::Closed { id, reason }));
        self.outbox.push(Effect::Event(Event::Closed { id, reason }));
    }

    /// Says what is shown if it changed.
    fn finish(&mut self) {
        let visible = self.visible();
        let signature: Vec<_> = visible
            .items
            .iter()
            .map(|s| (s.notification.id, s.rev, s.markup, s.actions, s.group_index, s.group_size))
            .collect();
        if signature != self.shown || visible.waiting != self.waiting {
            self.shown = signature;
            self.waiting = visible.waiting;
            self.outbox.push(Effect::Event(Event::Shown { ids: visible.ids(), waiting: visible.waiting }));
            self.outbox.push(Effect::Visible(Box::new(visible)));
        }
    }
}

#[cfg(test)]
mod tests;
