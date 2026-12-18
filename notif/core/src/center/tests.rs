use super::*;
use crate::{
    config::DND_MODE,
    model::{Action, Urgency},
    wire::ModeOp,
};

fn at(ms: u64) -> Now {
    Now { mono: ms, unix: 1_000_000 + ms / 1000 }
}

fn notice(app: &str, summary: &str) -> Notice {
    Notice { app_name: app.into(), summary: summary.into(), expire_timeout: -1, ..Notice::default() }
}

fn center(toml: &str) -> Center {
    Center::new(Config::parse(toml).unwrap())
}

fn closed(effects: &[Effect]) -> Vec<(u32, CloseReason)> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Signal(Signal::Closed { id, reason }) => Some((*id, *reason)),
            _ => None,
        })
        .collect()
}

fn events(effects: &[Effect]) -> Vec<Event> {
    effects.iter().filter_map(|e| if let Effect::Event(e) = e { Some(e.clone()) } else { None }).collect()
}

fn ids(c: &Center) -> Vec<u32> {
    c.visible().ids()
}

#[test]
fn new_ones_go_on_top_with_fresh_ids() {
    let mut c = center("");
    let a = c.notify(notice("x", "a"), at(0));
    let b = c.notify(notice("x", "b"), at(1));
    assert_eq!((a, b), (1, 2));
    assert_eq!(ids(&c), [2, 1]);
    let effects = c.take_effects();
    assert!(matches!(events(&effects)[0], Event::Added { .. }));
    assert!(effects.iter().any(|e| matches!(e, Effect::Visible(_))));
    assert!(c.take_effects().is_empty());
}

#[test]
fn replaces_id_keeps_id_position_and_time_and_restarts_the_timer() {
    let mut c = center("");
    let a = c.notify(notice("x", "a"), at(0));
    c.notify(notice("x", "b"), at(1000));
    c.take_effects();
    let mut again = notice("x", "a2");
    again.replaces_id = a;
    assert_eq!(c.notify(again, at(3000)), a);
    assert_eq!(ids(&c), [2, 1]);
    let list = c.list();
    assert_eq!(list[1].summary, "a2");
    assert_eq!(list[1].time, 1_000_000);
    assert!(matches!(events(&c.take_effects())[0], Event::Replaced { .. }));
    // The old deadline was 5000; the new one is 8000. The other one's is 6000.
    c.tick(at(5500));
    assert_eq!(ids(&c), [2, 1]);
    c.tick(at(6000));
    assert_eq!(ids(&c), [1]);
}

#[test]
fn replacing_what_does_not_exist_is_a_new_one() {
    let mut c = center("");
    let mut n = notice("x", "a");
    n.replaces_id = 77;
    assert_eq!(c.notify(n, at(0)), 1);
}

#[test]
fn the_synchronous_hint_replaces_within_an_application() {
    let mut c = center("");
    let mut v = notice("vol", "30%");
    v.hints.synchronous = Some("volume".into());
    let a = c.notify(v.clone(), at(0));
    v.summary = "40%".into();
    assert_eq!(c.notify(v.clone(), at(10)), a);
    assert_eq!(c.list().len(), 1);
    let mut other = v.clone();
    other.app_name = "other".into();
    assert_ne!(c.notify(other, at(20)), a);
    assert_eq!(c.list().len(), 2);
}

#[test]
fn timeouts() {
    let mut c = center("");
    let d = c.notify(notice("x", "default"), at(0));
    let mut never = notice("x", "never");
    never.expire_timeout = 0;
    let n = c.notify(never, at(0));
    let mut short = notice("x", "short");
    short.expire_timeout = 1000;
    let s = c.notify(short, at(0));
    let mut crit = notice("x", "crit");
    crit.hints.urgency = Urgency::Critical;
    let k = c.notify(crit, at(0));
    assert_eq!(c.next_deadline(), Some(1000));
    c.take_effects();
    c.tick(at(999));
    assert!(c.take_effects().is_empty());
    c.tick(at(1000));
    assert_eq!(closed(&c.take_effects()), [(s, CloseReason::Expired)]);
    assert_eq!(c.next_deadline(), Some(5000));
    c.tick(at(1_000_000));
    assert_eq!(closed(&c.take_effects()), [(d, CloseReason::Expired)]);
    assert_eq!(c.next_deadline(), None);
    assert_eq!(ids(&c), [k, n]);
}

#[test]
fn ignore_timeout_uses_the_default() {
    let mut c = center("default-timeout = 2000\nignore-timeout = true");
    let mut n = notice("x", "a");
    n.expire_timeout = 60_000;
    c.notify(n, at(0));
    assert_eq!(c.next_deadline(), Some(2000));
    let mut c = center("default-timeout = 0");
    c.notify(notice("x", "a"), at(0));
    assert_eq!(c.next_deadline(), None);
}

#[test]
fn max_visible_and_waiting() {
    let mut c = center("max-visible = 2");
    for i in 0..4 {
        c.notify(notice("x", &i.to_string()), at(i));
    }
    let v = c.visible();
    assert_eq!(v.ids(), [4, 3]);
    assert_eq!(v.waiting, 2);
    let list = c.list();
    assert_eq!(list.iter().filter(|i| i.visible).count(), 2);
    c.take_effects();
    c.dismiss(Target::Id(4)).unwrap();
    assert_eq!(ids(&c), [3, 2]);
    let effects = c.take_effects();
    assert!(events(&effects).iter().any(|e| matches!(e, Event::Shown { ids, waiting: 1 } if ids == &[3, 2])));
}

#[test]
fn closing_goes_to_the_history_with_its_reason() {
    let mut c = center("");
    let a = c.notify(notice("x", "a"), at(0));
    let b = c.notify(notice("x", "b"), at(0));
    let d = c.notify(notice("x", "d"), at(0));
    c.take_effects();
    c.dismiss(Target::Id(a)).unwrap();
    assert_eq!(closed(&c.take_effects()), [(a, CloseReason::Dismissed)]);
    c.close(b).unwrap();
    assert_eq!(closed(&c.take_effects()), [(b, CloseReason::Closed)]);
    c.tick(at(10_000));
    assert_eq!(closed(&c.take_effects()), [(d, CloseReason::Expired)]);
    let h = c.history();
    assert_eq!(
        h.iter().map(|i| (i.id, i.reason, i.read)).collect::<Vec<_>>(),
        [
            (d, Some(CloseReason::Expired), false),
            (b, Some(CloseReason::Closed), true),
            (a, Some(CloseReason::Dismissed), true),
        ]
    );
    assert_eq!(c.close(a), Err(CenterError::NotFound(a)));
}

#[test]
fn history_is_bounded_and_respects_transient_and_the_rules() {
    let mut c = center("max-history = 2\n[[rule]]\nmatch = { app-name = \"quiet\" }\nhistory = false");
    for app in ["a", "b", "c", "quiet"] {
        c.notify(notice(app, app), at(0));
    }
    let mut t = notice("a", "transient");
    t.hints.transient = true;
    c.notify(t, at(0));
    c.dismiss(Target::All).unwrap();
    let h = c.history();
    assert_eq!(h.len(), 2);
    assert_eq!(h[0].summary, "c");
    assert_eq!(h[1].summary, "b");
    let mut none = center("max-history = 0");
    none.notify(notice("a", "a"), at(0));
    none.dismiss(Target::All).unwrap();
    assert!(none.history().is_empty());
}

#[test]
fn ignored_notifications_leave_no_trace() {
    let mut c = center("[[rule]]\nmatch = { app-name = \"spam\" }\nignore = true");
    let id = c.notify(notice("spam", "x"), at(0));
    assert_eq!(id, 1);
    assert!(c.take_effects().is_empty());
    assert!(c.list().is_empty() && c.history().is_empty());
    assert_eq!(c.notify(notice("ok", "x"), at(0)), 2);
}

#[test]
fn dismiss_targets() {
    let mut c = center("group-by = [\"app-name\"]");
    let a1 = c.notify(notice("a", "1"), at(0));
    let b1 = c.notify(notice("b", "1"), at(1));
    let a2 = c.notify(notice("a", "2"), at(2));
    // Grouped: a's together, ordered by their newest member.
    assert_eq!(ids(&c), [a2, a1, b1]);
    let v = c.visible();
    assert_eq!((v.items[0].group_index, v.items[0].group_size), (0, 2));
    assert_eq!((v.items[1].group_index, v.items[1].group_size), (1, 2));
    assert_eq!(v.items[2].group_size, 1);
    assert_eq!(c.dismiss(Target::Group(a1)).unwrap(), [a2, a1]);
    assert_eq!(ids(&c), [b1]);
    assert_eq!(c.dismiss(Target::Latest).unwrap(), [b1]);
    assert_eq!(c.dismiss(Target::Latest).unwrap(), Vec::<u32>::new());
    assert_eq!(c.dismiss(Target::Id(9)), Err(CenterError::NotFound(9)));
    c.notify(notice("a", "x"), at(0));
    c.notify(notice("b", "x"), at(0));
    assert_eq!(c.dismiss(Target::All).unwrap().len(), 2);
}

#[test]
fn group_dismiss_without_group_by_is_one() {
    let mut c = center("");
    let a = c.notify(notice("a", "1"), at(0));
    c.notify(notice("a", "2"), at(0));
    assert_eq!(c.dismiss(Target::Group(a)).unwrap(), [a]);
}

fn with_actions() -> Notice {
    let mut n = notice("x", "act");
    n.actions = vec![
        Action { key: "default".into(), label: "Open".into() },
        Action { key: "reply".into(), label: "Reply".into() },
    ];
    n
}

#[test]
fn invoking_an_action_signals_then_dismisses() {
    let mut c = center("");
    let id = c.notify(with_actions(), at(0));
    c.take_effects();
    assert_eq!(c.invoke(None, None), Ok(id));
    let effects = c.take_effects();
    let signals: Vec<_> =
        effects.iter().filter_map(|e| if let Effect::Signal(s) = e { Some(s.clone()) } else { None }).collect();
    assert_eq!(
        signals,
        [Signal::ActionInvoked { id, key: "default".into() }, Signal::Closed { id, reason: CloseReason::Dismissed },]
    );
    assert!(c.list().is_empty());
    assert_eq!(c.invoke(None, None), Err(CenterError::Nothing));
    assert_eq!(c.invoke(Some(id), None), Err(CenterError::NotFound(id)));
}

#[test]
fn invoking_what_does_not_exist_changes_nothing() {
    let mut c = center("");
    let id = c.notify(with_actions(), at(0));
    c.take_effects();
    assert_eq!(c.invoke(Some(id), Some("nope")), Err(CenterError::NoAction("nope".into())));
    assert!(c.take_effects().is_empty());
    let plain = c.notify(notice("x", "plain"), at(0));
    assert_eq!(c.invoke(Some(plain), None), Err(CenterError::NoAction("default".into())));
}

#[test]
fn resident_notifications_stay_after_an_action() {
    let mut c = center("");
    let mut n = with_actions();
    n.hints.resident = true;
    let id = c.notify(n, at(0));
    c.take_effects();
    c.invoke(Some(id), Some("reply")).unwrap();
    assert!(closed(&c.take_effects()).is_empty());
    assert_eq!(c.list().len(), 1);
    assert!(c.list()[0].read);
}

#[test]
fn do_not_disturb_hides_and_shows_again() {
    let mut c = center("");
    let a = c.notify(notice("x", "a"), at(0));
    c.take_effects();
    assert_eq!(c.mode(ModeOp::Toggle(DND_MODE.into())).unwrap(), ["default", DND_MODE]);
    assert!(ids(&c).is_empty());
    assert!(events(&c.take_effects()).iter().any(|e| matches!(e, Event::Mode { .. })));
    let b = c.notify(notice("x", "b"), at(0));
    let mut crit = notice("x", "crit");
    crit.hints.urgency = Urgency::Critical;
    let k = c.notify(crit, at(0));
    assert_eq!(ids(&c), [k]);
    // The hidden ones are still there, unread, and expire into the history.
    assert_eq!(c.list().len(), 3);
    c.tick(at(5000));
    assert_eq!(c.history().iter().map(|i| i.id).collect::<Vec<_>>(), [b, a]);
    assert!(c.history().iter().all(|i| !i.read));
    c.mode(ModeOp::Toggle(DND_MODE.into())).unwrap();
    assert_eq!(ids(&c), [k]);
    assert_eq!(c.mode(ModeOp::Get).unwrap(), ["default"]);
}

#[test]
fn modes_are_a_set_with_a_default() {
    let mut c = center("");
    assert_eq!(c.mode(ModeOp::Add("a".into())).unwrap(), ["default", "a"]);
    assert_eq!(c.mode(ModeOp::Add("a".into())).unwrap(), ["default", "a"]);
    assert_eq!(c.mode(ModeOp::Set(vec!["b".into(), "b".into()])).unwrap(), ["b"]);
    assert_eq!(c.mode(ModeOp::Remove("b".into())).unwrap(), ["default"]);
    assert_eq!(c.mode(ModeOp::Set(vec![])).unwrap(), ["default"]);
    assert_eq!(c.mode(ModeOp::Add("bad name".into())), Err(CenterError::BadMode("bad name".into())));
    c.take_effects();
    c.mode(ModeOp::Get).unwrap();
    assert!(c.take_effects().is_empty());
}

#[test]
fn restore_brings_the_newest_back_with_its_id() {
    let mut c = center("");
    let a = c.notify(notice("x", "a"), at(0));
    let b = c.notify(notice("x", "b"), at(0));
    c.dismiss(Target::All).unwrap();
    c.take_effects();
    assert_eq!(c.history().len(), 2);
    assert_eq!(c.restore(None, at(100)), Ok(b));
    assert_eq!(c.restore(Some(a), at(100)), Ok(a));
    assert_eq!(ids(&c), [a, b]);
    assert!(c.history().is_empty());
    assert!(matches!(events(&c.take_effects())[0], Event::Added { .. }));
    assert_eq!(c.restore(None, at(0)), Err(CenterError::Nothing));
    assert_eq!(c.restore(Some(9), at(0)), Err(CenterError::NotFound(9)));
    assert_eq!(c.next_deadline(), Some(5100));
}

#[test]
fn read_marks_and_clearing() {
    let mut c = center("");
    let a = c.notify(notice("x", "a"), at(0));
    let b = c.notify(notice("x", "b"), at(0));
    c.tick(at(5000));
    assert_eq!(c.history().iter().filter(|i| !i.read).count(), 2);
    c.take_effects();
    assert_eq!(c.mark_read(Some(a)), Ok(1));
    assert_eq!(events(&c.take_effects()), [Event::Read { ids: vec![a], all: false }]);
    assert_eq!(c.mark_read(Some(a)), Ok(0));
    assert!(c.take_effects().is_empty());
    assert_eq!(c.mark_read(None), Ok(1));
    assert_eq!(events(&c.take_effects()), [Event::Read { ids: vec![b], all: true }]);
    assert_eq!(c.mark_read(Some(99)), Err(CenterError::NotFound(99)));
    c.clear_history();
    assert!(c.history().is_empty());
    assert_eq!(events(&c.take_effects()), [Event::HistoryCleared]);
    c.clear_history();
    assert!(c.take_effects().is_empty());
}

#[test]
fn reload_re_evaluates_what_is_shown() {
    let mut c = center("");
    c.notify(notice("noisy", "a"), at(0));
    assert_eq!(ids(&c).len(), 1);
    c.take_effects();
    c.set_config(Config::parse("[[rule]]\nmatch = { app-name = \"noisy\" }\ninvisible = true").unwrap());
    assert!(ids(&c).is_empty());
    let effects = c.take_effects();
    assert!(events(&effects).contains(&Event::Reloaded));
    assert!(effects.iter().any(|e| matches!(e, Effect::Visible(v) if v.items.is_empty())));
}

#[test]
fn ids_skip_zero_and_taken() {
    let mut c = center("");
    c.next_id = u32::MAX;
    assert_eq!(c.notify(notice("x", "a"), at(0)), u32::MAX);
    let next = c.notify(notice("x", "b"), at(0));
    assert_eq!(next, 1);
    c.next_id = 1;
    assert_eq!(c.notify(notice("x", "c"), at(0)), 2);
}

#[test]
fn markup_and_actions_flags_follow_the_rules() {
    let mut c = center("[[rule]]\nmatch = { app-name = \"raw\" }\nmarkup = false\nactions = false");
    c.notify(notice("raw", "a"), at(0));
    c.notify(notice("other", "a"), at(0));
    let v = c.visible();
    assert!(v.items[0].markup && v.items[0].actions);
    assert!(!v.items[1].markup && !v.items[1].actions);
}

#[test]
fn a_replacement_that_is_ignored_removes_the_old_one() {
    let mut c = center("[[rule]]\nmatch = { summary = \"drop\" }\nignore = true");
    let a = c.notify(notice("x", "keep"), at(0));
    let mut n = notice("x", "drop");
    n.replaces_id = a;
    assert_eq!(c.notify(n, at(1)), a);
    assert!(c.list().is_empty() && c.history().is_empty());
}

#[test]
fn images_are_found_in_the_history_too() {
    let mut c = center("");
    let mut n = notice("x", "pic");
    n.hints.image = Some(Arc::new(Image { width: 1, height: 1, rgba: vec![1, 2, 3, 4] }));
    let id = c.notify(n, at(0));
    assert!(c.list()[0].has_image);
    assert!(c.image(id).is_some());
    c.dismiss(Target::All).unwrap();
    assert!(c.image(id).is_some());
    assert!(c.image(id + 1).is_none());
}

#[test]
fn forgetting_removes_from_the_history_and_closes_an_active_one_without_keeping_it() {
    let mut c = center("");
    let a = c.notify(notice("x", "a"), at(0));
    let b = c.notify(notice("x", "b"), at(0));
    c.tick(at(5000));
    assert_eq!(c.history().len(), 2);
    c.take_effects();
    assert_eq!(c.forget(a), Ok(a));
    assert_eq!(events(&c.take_effects()), [Event::Forgotten { id: a }]);
    assert_eq!(c.history().iter().map(|i| i.id).collect::<Vec<_>>(), [b]);
    assert_eq!(c.forget(a), Err(CenterError::NotFound(a)));
    // An active one is closed, and is not in the history afterwards.
    let d = c.notify(notice("x", "d"), at(6000));
    c.take_effects();
    assert_eq!(c.forget(d), Ok(d));
    let seen = events(&c.take_effects());
    assert!(matches!(seen.first(), Some(Event::Closed { id, .. }) if *id == d), "{seen:?}");
    assert!(c.list().is_empty());
    assert!(c.history().iter().all(|i| i.id != d));
}

#[test]
fn what_is_shown_says_when_it_expires() {
    let mut c = center("default-timeout = 5000");
    let mut kept = notice("a", "stays");
    kept.expire_timeout = 0;
    let mut timed = notice("b", "goes");
    timed.expire_timeout = 2000;
    c.notify(kept, at(100));
    c.notify(timed, at(1000));
    c.notify(notice("c", "default"), at(2000));
    let v = c.visible();
    // Newest first: the default timeout, the 2 s one, the one that stays.
    assert_eq!(v.items[0].timeout, Some(Timeout { total: 5000, deadline: 7000 }));
    assert_eq!(v.items[1].timeout, Some(Timeout { total: 2000, deadline: 3000 }));
    assert_eq!(v.items[2].timeout, None);
    let line = v.items[1].timeout.unwrap();
    assert_eq!(line.left(1000), 1.0);
    assert_eq!(line.left(2000), 0.5);
    assert_eq!(line.left(9000), 0.0);
}
