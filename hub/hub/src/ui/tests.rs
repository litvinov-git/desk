use super::*;
use deskkit::{system::ProcessOrder, widgets};
use egui::{Event, Key, Pos2, RawInput, Rect, Shape, vec2};

/// One frame of a 1920x1080 screen; says where the highlight is marked in the apps' column and in the processes'.
fn marks(ctx: &Context, hub: &mut Hub, events: Vec<Event>) -> (Option<Pos2>, Option<Pos2>) {
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0)));
    let input = RawInput { screen_rect, events, ..Default::default() };
    let mut raise = egui::Color32::TRANSPARENT;
    let mut output = ctx.run_ui(input, |ui| {
        raise = widgets::raise(ui);
        hub.show(ui);
    });
    output.textures_delta.clear();
    // A highlighted row is told from the other raised things by its height.
    let mark = |height: f32| {
        output.shapes.iter().find_map(|s| match &s.shape {
            Shape::Rect(r) if r.fill == raise && (r.rect.height() - height).abs() < 0.5 => Some(r.rect.min),
            _ => None,
        })
    };
    (mark(58.0), mark(36.0))
}

/// One frame; says where the app highlighted is marked.
fn frame(ctx: &Context, hub: &mut Hub, events: Vec<Event>) -> Option<Pos2> {
    marks(ctx, hub, events).0
}

/// A press of `key`, with what it types, as the Wayland side reports it.
fn stroke(key: Key, modifiers: egui::Modifiers, text: &str) -> Vec<Event> {
    let down = Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers };
    let typed = (!text.is_empty()).then(|| Event::Text(text.into()));
    [Some(down), typed].into_iter().flatten().collect()
}

/// One frame with `key` pressed.
fn press(ctx: &Context, hub: &mut Hub, key: Key) -> Option<Pos2> {
    frame(ctx, hub, stroke(key, Default::default(), ""))
}

/// Shift + `l` or `j`, typing what it would type.
fn shift(ctx: &Context, hub: &mut Hub, key: Key) {
    frame(ctx, hub, stroke(key, egui::Modifiers::SHIFT, key.name()));
}

#[test]
fn q_leaves_a_tool_that_has_nothing_open() {
    let ctx = Context::default();
    let mut hub = Hub::new(&ctx);
    let q = || stroke(Key::Q, Default::default(), "q");
    // The pictures start with no search: q leaves at once, and is not typed into the apps' search.
    hub.switch(Pane::Pic);
    frame(&ctx, &mut hub, q());
    assert_eq!((hub.pane(), hub.prompt.query.as_str()), (Pane::Apps, ""));
    // The windows start in their search: q types, until Esc has left the field.
    hub.switch(Pane::Wrk);
    // The field takes the keyboard as it is first drawn.
    frame(&ctx, &mut hub, Vec::new());
    frame(&ctx, &mut hub, q());
    assert_eq!((hub.pane(), hub.panes.wrk.widget.prompt.query.as_str()), (Pane::Wrk, "q"));
    hub.switch(Pane::Apps);
    hub.switch(Pane::Wrk);
    press(&ctx, &mut hub, Key::Escape);
    frame(&ctx, &mut hub, q());
    assert_eq!(hub.pane(), Pane::Apps);
    // A sort being picked is not left by it.
    hub.switch(Pane::Top);
    press(&ctx, &mut hub, Key::Escape);
    frame(&ctx, &mut hub, stroke(Key::S, Default::default(), "s"));
    frame(&ctx, &mut hub, q());
    assert_eq!(hub.pane(), Pane::Top);
}

/// A process of our own to end, and a hub listing it and no other.
fn hub_with_a_child() -> (Hub, std::process::Child) {
    let child = std::process::Command::new("sleep").arg("60").spawn().unwrap();
    let stat = std::fs::read_to_string(format!("/proc/{}/stat", child.id())).unwrap();
    let started = system::parse_process(&stat).unwrap().started;
    let mut hub = hub_of(3);
    hub.reading.processes =
        vec![system::Process { pid: child.id(), started, name: "sleep".into(), cpu: 0.0, memory: 1 }];
    // No reading of the real machine during the test.
    hub.read_at = Instant::now() + Duration::from_secs(600);
    (hub, child)
}

fn signal_of(child: &mut std::process::Child) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    child.wait().unwrap().signal()
}

/// A hub with `n` apps named `a`, `b`, ...
fn hub_of(n: u8) -> Hub {
    let mut hub = Hub::new(&Context::default());
    let app = |name: String| App {
        id: name.clone(),
        name,
        description: String::new(),
        keywords: String::new(),
        icon: String::new(),
        kind: "",
        exec: "true".into(),
        terminal: false,
        added: 0,
    };
    hub.apps = (0..n).map(|i| app(char::from(b'a' + i).to_string())).collect();
    // Nothing of the user's is read or written.
    hub.usage = Usage::default();
    // With the processes beside, as the tests of the columns want.
    hub.processes = true;
    hub
}

fn launched(hub: &mut Hub) -> Option<String> {
    hub.take_launch().map(|start| match start {
        Start::App(app) => app.name,
        Start::Command(command) => format!("$ {command}"),
        Start::System(action) => format!("{action:?}"),
        Start::Leave => "leave".into(),
    })
}

#[test]
fn a_typed_command_is_run() {
    let (ctx, mut hub) = (Context::default(), hub_of(3));
    frame(&ctx, &mut hub, Vec::new());
    // The search has the keyboard from the second frame.
    frame(&ctx, &mut hub, Vec::new());
    frame(&ctx, &mut hub, vec![Event::Text("sh -c true".into())]);
    assert_eq!(hub.prompt.query, "sh -c true");
    press(&ctx, &mut hub, Key::Enter);
    assert_eq!(launched(&mut hub), Some("$ sh -c true".into()));
    // An application whose name starts so stays first.
    hub.apps[0].name = "Shell".into();
    hub.prompt.query = "sh".into();
    assert_eq!(hub.results(), vec![Row::App(0), Row::Command]);
}

#[test]
fn the_search_field_is_shown_only_while_it_is_in_use() {
    let (ctx, mut hub) = (Context::default(), hub_of(3));
    let hint = |hub: &mut Hub, ctx: &Context| texts(ctx, hub, Vec::new()).iter().any(|t| t.starts_with("Search"));
    // Typed into at once, but not seen: no box and no room for it.
    frame(&ctx, &mut hub, Vec::new());
    frame(&ctx, &mut hub, Vec::new());
    assert!(hub.prompt.takes_text() && !hub.prompt.field_shown() && !hint(&mut hub, &ctx));
    // The first letter shows it, as typed.
    frame(&ctx, &mut hub, vec![Event::Text("b".into())]);
    assert!(hub.prompt.field_shown());
    assert_eq!(hub.prompt.query, "b");
    // Left empty by a backspace while typing, it stays.
    press(&ctx, &mut hub, Key::Backspace);
    assert!(hub.prompt.query.is_empty() && hub.prompt.field_shown());
    // Esc with nothing typed closes it, and it is gone; its key shows it again, empty, with its hint.
    press(&ctx, &mut hub, Key::Escape);
    assert!(!hub.prompt.field_shown() && !hint(&mut hub, &ctx));
    press(&ctx, &mut hub, Key::F);
    assert!(hub.prompt.field_shown() && hint(&mut hub, &ctx));
}

#[test]
fn the_search_is_open_at_first_and_the_sort_opens_by_its_key() {
    let (ctx, mut hub) = (Context::default(), hub_of(3));
    assert!(hub.prompt.takes_text());
    press(&ctx, &mut hub, Key::Escape);
    press(&ctx, &mut hub, Key::K);
    assert_eq!(hub.prompt.selected, 1);
    press(&ctx, &mut hub, Key::F);
    assert!(hub.prompt.takes_text());
    press(&ctx, &mut hub, Key::Escape);
    press(&ctx, &mut hub, Key::S);
    press(&ctx, &mut hub, Key::I);
    assert_eq!(hub.listed(), vec![2, 1, 0]);
    press(&ctx, &mut hub, Key::Enter);
    assert_eq!(launched(&mut hub), Some("c".into()));
}

#[test]
fn both_searches_are_open_and_the_focused_column_is_typed_into() {
    let (ctx, mut hub) = (Context::default(), hub_of(3));
    frame(&ctx, &mut hub, Vec::new());
    frame(&ctx, &mut hub, Vec::new());
    frame(&ctx, &mut hub, stroke(Key::B, Default::default(), "b"));
    assert_eq!((hub.prompt.query.as_str(), hub.tasks.prompt.query.as_str()), ("b", ""));
    shift(&ctx, &mut hub, Key::L);
    frame(&ctx, &mut hub, Vec::new());
    frame(&ctx, &mut hub, stroke(Key::Z, Default::default(), "z"));
    assert_eq!((hub.prompt.query.as_str(), hub.tasks.prompt.query.as_str()), ("b", "z"));
}

#[test]
fn shift_moves_between_the_columns_and_each_has_its_own_search_and_sort() {
    let (ctx, (mut hub, mut child)) = (Context::default(), hub_with_a_child());
    let at = marks(&ctx, &mut hub, Vec::new());
    assert!(at.0.is_some() && at.1.is_none(), "{at:?}");
    // The apps' search is being typed; Shift + L goes over all the same and types nothing.
    shift(&ctx, &mut hub, Key::L);
    assert_eq!((hub.focus, hub.prompt.query.as_str()), (Region::Tasks, ""));
    let at = marks(&ctx, &mut hub, Vec::new());
    assert!(at.0.is_none() && at.1.is_some(), "{at:?}");
    // Their search is being typed at once.
    assert!(hub.tasks.prompt.takes_text());
    press(&ctx, &mut hub, Key::Escape);
    press(&ctx, &mut hub, Key::S);
    press(&ctx, &mut hub, Key::C);
    assert_eq!(hub.tasks.order, ProcessOrder::Cpu);
    assert_eq!(hub.sort, Sort::Often);
    press(&ctx, &mut hub, Key::F);
    frame(&ctx, &mut hub, Vec::new());
    frame(&ctx, &mut hub, stroke(Key::Z, Default::default(), "z"));
    assert_eq!((hub.tasks.prompt.query.as_str(), hub.prompt.query.as_str()), ("z", ""));
    assert!(hub.tasks.listed(&hub.reading.processes).is_empty());
    // And back: the apps' search takes the keyboard again, the processes keep theirs.
    shift(&ctx, &mut hub, Key::J);
    frame(&ctx, &mut hub, Vec::new());
    frame(&ctx, &mut hub, stroke(Key::B, Default::default(), "b"));
    assert_eq!((hub.tasks.prompt.query.as_str(), hub.prompt.query.as_str()), ("z", "b"));
    child.kill().unwrap();
    child.wait().unwrap();
}

/// Every text one frame of the hub draws.
fn texts(ctx: &Context, hub: &mut Hub, events: Vec<Event>) -> Vec<String> {
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0)));
    let input = RawInput { screen_rect, events, ..Default::default() };
    let mut raise = egui::Color32::TRANSPARENT;
    let mut output = ctx.run_ui(input, |ui| {
        raise = widgets::raise(ui);
        hub.show(ui);
    });
    output.textures_delta.clear();
    let text = |s: &egui::epaint::ClippedShape| match &s.shape {
        Shape::Text(t) => Some(t.galley.text().to_string()),
        _ => None,
    };
    output.shapes.iter().filter_map(text).collect()
}

#[test]
fn a_key_is_hinted_once_and_only_where_it_works() {
    let (ctx, mut hub) = (Context::default(), hub_of(3));
    let hinted =
        |texts: &[String]| ["Find", "Sort", "? Help", "F", "S"].map(|h| texts.iter().filter(|t| *t == h).count());
    // While the search is typed, letters type.
    assert_eq!(hinted(&texts(&ctx, &mut hub, Vec::new())), [0, 0, 0, 0, 0]);
    texts(&ctx, &mut hub, stroke(Key::Escape, Default::default(), ""));
    assert_eq!(hinted(&texts(&ctx, &mut hub, Vec::new())), [1, 1, 1, 0, 0]);
    // The order being picked has its keys on the chips and none at the foot.
    texts(&ctx, &mut hub, stroke(Key::S, Default::default(), ""));
    let drawn = texts(&ctx, &mut hub, Vec::new());
    assert_eq!(hinted(&drawn), [0, 0, 0, 0, 0]);
    assert_eq!(drawn.iter().filter(|t| *t == "Invert").count(), 1);
}

#[test]
fn a_key_hint_does_on_a_click_what_its_key_does() {
    let (ctx, mut hub) = (Context::default(), hub_of(3));
    texts(&ctx, &mut hub, Vec::new());
    texts(&ctx, &mut hub, stroke(Key::Escape, Default::default(), ""));
    let click = |hub: &mut Hub, name: &str| {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0)));
        let input = RawInput { screen_rect, ..Default::default() };
        let mut raise = egui::Color32::TRANSPARENT;
        let mut output = ctx.run_ui(input, |ui| {
            raise = widgets::raise(ui);
            hub.show(ui);
        });
        output.textures_delta.clear();
        let at = output.shapes.iter().find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == name => Some(t.pos + t.galley.size() / 2.0),
            _ => None,
        });
        let pos = at.unwrap_or_else(|| panic!("no hint {name}"));
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        for events in [vec![Event::PointerMoved(pos)], vec![button(true)], vec![button(false)], Vec::new()] {
            texts(&ctx, hub, events);
        }
    };
    click(&mut hub, "Sort");
    assert!(hub.prompt.mode == Mode::Sort);
    texts(&ctx, &mut hub, stroke(Key::Escape, Default::default(), ""));
    click(&mut hub, "Find");
    assert!(hub.prompt.takes_text());
    texts(&ctx, &mut hub, stroke(Key::Escape, Default::default(), ""));
    click(&mut hub, "? Help");
    assert!(hub.help);
}

#[test]
fn without_the_processes_there_is_no_column_to_go_to() {
    let (ctx, mut hub) = (Context::default(), hub_of(3));
    // The processes' column is told by the name of its first column (its search is not shown before it is used).
    let searches = |t: &String| t == "Name";
    assert!(texts(&ctx, &mut hub, Vec::new()).iter().any(searches));
    hub.focus = Region::Tasks;
    hub.processes = false;
    assert!(!texts(&ctx, &mut hub, Vec::new()).iter().any(searches));
    assert_eq!(hub.focus, Region::Apps);
    shift(&ctx, &mut hub, Key::L);
    assert_eq!(hub.focus, Region::Apps);
}

#[test]
fn a_process_is_chosen_and_ended_by_two_keys() {
    for (letter, signal) in [(Key::T, libc::SIGTERM), (Key::X, libc::SIGKILL)] {
        let (ctx, (mut hub, mut child)) = (Context::default(), hub_with_a_child());
        frame(&ctx, &mut hub, Vec::new());
        shift(&ctx, &mut hub, Key::L);
        press(&ctx, &mut hub, Key::Enter);
        assert_eq!(hub.tasks.asking().map(|t| t.pid), Some(child.id()));
        assert!(child.try_wait().unwrap().is_none());
        press(&ctx, &mut hub, letter);
        assert_eq!(signal_of(&mut child), Some(signal));
        assert_eq!(launched(&mut hub), None);
    }
}

#[test]
fn a_click_on_a_process_takes_the_focus_and_opens_its_actions() {
    let (ctx, (mut hub, mut child)) = (Context::default(), hub_with_a_child());
    frame(&ctx, &mut hub, Vec::new());
    // The first row of the third column (its search is not shown, so the list starts higher).
    let at = egui::pos2(1400.0, 99.0);
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    for events in [vec![Event::PointerMoved(at)], vec![button(true)], vec![button(false)]] {
        frame(&ctx, &mut hub, events);
    }
    assert_eq!(hub.focus, Region::Tasks);
    assert_eq!(hub.tasks.asking().map(|t| t.pid), Some(child.id()));
    press(&ctx, &mut hub, Key::Escape);
    assert!(hub.tasks.asking().is_none());
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn the_apps_and_the_processes_scroll_apart() {
    let (ctx, mut hub) = (Context::default(), hub_of(26));
    hub.reading.processes = (0..60)
        .map(|i| system::Process { pid: 100 + i, name: format!("p{i:02}"), memory: 1, ..Default::default() })
        .collect();
    hub.read_at = Instant::now() + Duration::from_secs(600);
    // Whether the first app and the first process are on the screen.
    let firsts = |hub: &mut Hub, events| {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0)));
        let input = RawInput { screen_rect, events, ..Default::default() };
        let mut raise = egui::Color32::TRANSPARENT;
        let mut output = ctx.run_ui(input, |ui| {
            raise = widgets::raise(ui);
            hub.show(ui);
        });
        output.textures_delta.clear();
        let drawn =
            |text: &str| output.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == text));
        (drawn("a"), drawn("p00"))
    };
    assert_eq!(firsts(&mut hub, Vec::new()), (true, true));
    for _ in 0..25 {
        firsts(&mut hub, stroke(Key::ArrowDown, Default::default(), ""));
    }
    for _ in 0..30 {
        firsts(&mut hub, Vec::new());
    }
    assert_eq!(firsts(&mut hub, Vec::new()), (false, true), "the apps scrolled alone");
}

#[test]
fn another_process_with_the_same_pid_is_left_alone() {
    let (mut hub, mut child) = hub_with_a_child();
    hub.tasks.ask(&hub.reading.processes[0]);
    let mut target = hub.tasks.asking().unwrap().clone();
    target.started += 1;
    hub.carry_out(Act { target, signal: Signal::Kill });
    assert!(child.try_wait().unwrap().is_none());
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn the_most_used_applications_come_first() {
    let (ctx, mut hub) = (Context::default(), hub_of(3));
    for name in ["c", "b", "c"] {
        hub.usage.launched(name);
    }
    press(&ctx, &mut hub, Key::Escape);
    press(&ctx, &mut hub, Key::S);
    press(&ctx, &mut hub, Key::O);
    assert_eq!(hub.listed(), vec![2, 1, 0]);
    // A launch counts.
    press(&ctx, &mut hub, Key::K);
    press(&ctx, &mut hub, Key::Enter);
    assert_eq!((launched(&mut hub), hub.usage.count("b")), (Some("b".into()), 2));
}

#[test]
fn new_applications_come_first() {
    let (ctx, mut hub) = (Context::default(), hub_of(3));
    (hub.apps[0].added, hub.apps[1].added, hub.apps[2].added) = (1, 3, 2);
    press(&ctx, &mut hub, Key::Escape);
    press(&ctx, &mut hub, Key::S);
    press(&ctx, &mut hub, Key::N);
    assert_eq!(hub.listed(), vec![1, 2, 0]);
}

#[test]
fn the_keys_move_down_and_up_the_list() {
    let (ctx, mut hub) = (Context::default(), hub_of(20));
    press(&ctx, &mut hub, Key::Escape);
    let mut after = |key| {
        press(&ctx, &mut hub, key);
        hub.prompt.selected
    };
    assert_eq!([Key::K, Key::K, Key::I, Key::ArrowDown, Key::ArrowUp].map(&mut after), [1, 2, 1, 2, 1]);
    // While typing too: the letters are typed, the arrows move.
    press(&ctx, &mut hub, Key::F);
    press(&ctx, &mut hub, Key::ArrowDown);
    assert_eq!(hub.prompt.selected, 2);
}

#[test]
fn escape_drops_the_highlight_from_the_screen() {
    let (ctx, mut hub) = (Context::default(), hub_of(3));
    assert!(frame(&ctx, &mut hub, Vec::new()).is_some());
    // The empty search closes, then the highlight goes.
    assert!(press(&ctx, &mut hub, Key::Escape).is_some());
    assert_eq!(press(&ctx, &mut hub, Key::Escape), None);
    // Enter only brings it back.
    assert!(press(&ctx, &mut hub, Key::Enter).is_some());
    assert_eq!(launched(&mut hub), None);
    press(&ctx, &mut hub, Key::Enter);
    assert_eq!(launched(&mut hub), Some("a".into()));
}

#[test]
fn a_resting_pointer_does_not_take_the_highlight() {
    let (ctx, mut hub) = (Context::default(), hub_of(3));
    let first = frame(&ctx, &mut hub, Vec::new()).unwrap();
    // Over the second row.
    let at = first + vec2(200.0, 70.0);
    hub.pointer_entered();
    frame(&ctx, &mut hub, vec![Event::PointerMoved(at)]);
    frame(&ctx, &mut hub, Vec::new());
    assert_eq!(hub.prompt.selected, 0);
    frame(&ctx, &mut hub, vec![Event::PointerMoved(at + vec2(1.0, 0.0))]);
    assert_eq!(hub.prompt.selected, 1);
}

/// Let go again, or egui takes the next press for a repeat.
fn space_bar(ctx: &Context, hub: &mut Hub) {
    frame(ctx, hub, stroke(Key::Space, Default::default(), " "));
    let (key, modifiers) = (Key::Space, Default::default());
    let up = Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers };
    frame(ctx, hub, vec![up]);
}

fn typed(ctx: &Context, hub: &mut Hub, key: Key, text: &str) {
    frame(ctx, hub, stroke(key, Default::default(), text));
}

/// A shown hub with its search taking keys.
fn shown() -> (Context, Hub) {
    let (ctx, mut hub) = (Context::default(), hub_of(3));
    frame(&ctx, &mut hub, Vec::new());
    frame(&ctx, &mut hub, Vec::new());
    (ctx, hub)
}

/// Lets the time pass in which the rest of a typed name may still come.
fn wait(ctx: &Context, hub: &mut Hub) {
    for _ in 0..60 {
        frame(ctx, hub, Vec::new());
    }
}

/// Picks the action named, from the apps: by its name, and Enter for the ones that wait for it.
fn run_action(ctx: &Context, hub: &mut Hub, name: &str) {
    space_bar(ctx, hub);
    frame(ctx, hub, vec![Event::Text(name.into())]);
    frame(ctx, hub, Vec::new());
    if matches!(name, "lock" | "logout" | "reboot" | "shut") {
        assert_eq!((hub.panes.shown, hub.panes.menu.prompt.query.as_str()), (Pane::Menu, name));
        press(ctx, hub, Key::Enter);
    }
    wait(ctx, hub);
}

#[test]
fn a_tool_opens_by_its_name_and_the_rest_of_it_goes_nowhere() {
    let (ctx, mut hub) = shown();
    space_bar(&ctx, &mut hub);
    typed(&ctx, &mut hub, Key::T, "t");
    frame(&ctx, &mut hub, Vec::new());
    assert_eq!(hub.panes.shown, Pane::Top);
    typed(&ctx, &mut hub, Key::O, "o");
    typed(&ctx, &mut hub, Key::P, "p");
    press(&ctx, &mut hub, Key::Enter);
    assert_eq!((hub.tasks.prompt.query.as_str(), hub.tasks.asking()), ("", None));
    // Anything else is the tool's.
    typed(&ctx, &mut hub, Key::Z, "z");
    assert_eq!(hub.tasks.prompt.query, "z");
}

#[test]
fn a_screenshot_waits_until_its_name_is_typed_out() {
    let (ctx, mut hub) = shown();
    space_bar(&ctx, &mut hub);
    typed(&ctx, &mut hub, Key::S, "s");
    typed(&ctx, &mut hub, Key::C, "c");
    for (key, text) in [(Key::R, "r"), (Key::E, "e"), (Key::E, "e"), (Key::N, "n")] {
        typed(&ctx, &mut hub, key, text);
        assert!(hub.launch.is_none());
    }
    wait(&ctx, &mut hub);
    assert!(matches!(hub.take_launch(), Some(Start::System(Action::Screen))));
}

#[test]
fn escape_in_a_tool_first_leaves_the_search_so_that_the_keys_move() {
    use deskkit::networks::{Event as Got, Network};
    let (ctx, mut hub) = shown();
    run_action(&ctx, &mut hub, "net");
    let net = |ssid: &str, active| Network { ssid: ssid.into(), signal: 50, secured: false, saved: true, active };
    hub.panes.net.widget.got(Got::Listed { networks: vec![net("a", false), net("b", false)], scanning: false });
    frame(&ctx, &mut hub, Vec::new());
    // Not connected: the search is open.
    assert!(hub.panes.net.widget.prompt.takes_text());
    press(&ctx, &mut hub, Key::Escape);
    assert_eq!(hub.panes.shown, Pane::Net);
    press(&ctx, &mut hub, Key::K);
    assert_eq!((hub.panes.net.widget.prompt.selected, hub.panes.net.widget.prompt.query.as_str()), (1, ""));
    press(&ctx, &mut hub, Key::Escape);
    assert_eq!(hub.panes.shown, Pane::Apps);
    // Connected: the keys are the list's at once.
    run_action(&ctx, &mut hub, "net");
    hub.panes.net.widget.got(Got::Listed { networks: vec![net("a", true), net("b", false)], scanning: false });
    frame(&ctx, &mut hub, Vec::new());
    assert!(!hub.panes.net.widget.prompt.takes_text());
}

#[test]
fn space_asks_for_the_actions_only_with_nothing_searched_for() {
    let (ctx, mut hub) = shown();
    space_bar(&ctx, &mut hub);
    assert_eq!((hub.panes.shown, hub.panes.menu.prompt.query.as_str()), (Pane::Menu, ""));
    assert!(hub.panes.menu.prompt.takes_text());
    space_bar(&ctx, &mut hub);
    assert_eq!((hub.panes.shown, hub.prompt.query.as_str()), (Pane::Apps, ""));
    // Typed into, it types: a command keeps its spaces. Also when the letter came with it.
    frame(&ctx, &mut hub, vec![Event::Text("sh".into())]);
    space_bar(&ctx, &mut hub);
    assert_eq!((hub.panes.shown, hub.prompt.query.as_str()), (Pane::Apps, "sh "));
    hub.shown();
    frame(&ctx, &mut hub, Vec::new());
    frame(&ctx, &mut hub, Vec::new());
    let mut both = stroke(Key::A, Default::default(), "a");
    both.extend(stroke(Key::Space, Default::default(), " "));
    frame(&ctx, &mut hub, both);
    assert_eq!((hub.panes.shown, hub.prompt.query.as_str()), (Pane::Apps, "a "));
}

#[test]
fn escape_leaves_the_actions_and_a_shown_hub_starts_on_the_apps() {
    let (ctx, mut hub) = shown();
    space_bar(&ctx, &mut hub);
    // Two start so: nothing opens yet.
    typed(&ctx, &mut hub, Key::S, "s");
    // What is typed goes first, then the menu.
    press(&ctx, &mut hub, Key::Escape);
    press(&ctx, &mut hub, Key::Escape);
    assert_eq!((hub.panes.shown, hub.panes.menu.prompt.query.as_str()), (Pane::Menu, ""));
    press(&ctx, &mut hub, Key::Escape);
    assert_eq!(hub.panes.shown, Pane::Apps);
    run_action(&ctx, &mut hub, "aud");
    assert_eq!(hub.panes.shown, Pane::Aud);
    hub.shown();
    assert_eq!(hub.panes.shown, Pane::Apps);
}

#[test]
fn the_actions_that_leave_the_hub_are_asked_of_the_outside() {
    for (name, action) in [
        ("screen", Action::Screen),
        ("lock", Action::Lock),
        ("logout", Action::Logout),
        ("reboot", Action::Reboot),
        ("shut", Action::Shut),
    ] {
        let (ctx, mut hub) = shown();
        run_action(&ctx, &mut hub, name);
        // Not launched: only what `launch` would do is looked at.
        assert!(matches!(hub.take_launch(), Some(Start::System(a)) if a == action), "{name}");
        assert_eq!(hub.panes.shown, Pane::Apps);
    }
    // Enter on a fresh menu only shows the processes.
    let (ctx, mut hub) = shown();
    space_bar(&ctx, &mut hub);
    press(&ctx, &mut hub, Key::Enter);
    assert_eq!(hub.panes.shown, Pane::Top);
    assert!(hub.take_launch().is_none());
}

#[test]
fn top_puts_the_processes_in_the_apps_place_with_or_without_their_column() {
    for beside in [false, true] {
        let (ctx, mut hub) = shown();
        hub.processes = beside;
        run_action(&ctx, &mut hub, "top");
        assert_eq!((hub.panes.shown, hub.focus), (Pane::Top, Region::Apps));
        typed(&ctx, &mut hub, Key::Z, "z");
        assert_eq!((hub.tasks.prompt.query.as_str(), hub.prompt.query.as_str()), ("z", ""));
        // The column beside is not drawn as well.
        shift(&ctx, &mut hub, Key::L);
        assert_eq!(hub.focus, Region::Apps);
        for _ in 0..3 {
            press(&ctx, &mut hub, Key::Escape);
        }
        assert_eq!(hub.panes.shown, Pane::Apps);
    }
}

/// One frame of the mini hub; says every text it draws.
fn card(ctx: &Context, hub: &mut Hub, events: Vec<Event>) -> Vec<String> {
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, deskkit::mini::SIZE));
    let input = RawInput { screen_rect, events, ..Default::default() };
    let mut raise = egui::Color32::TRANSPARENT;
    let mut output = ctx.run_ui(input, |ui| {
        raise = widgets::raise(ui);
        hub.show(ui);
    });
    output.textures_delta.clear();
    let text = |s: &egui::epaint::ClippedShape| match &s.shape {
        Shape::Text(t) => Some(t.galley.text().to_string()),
        _ => None,
    };
    output.shapes.iter().filter_map(text).collect()
}

/// A mini hub with apps `a`, `b`, `c`, drawn twice so that its search takes keys.
fn mini_hub() -> (Context, Hub) {
    let (ctx, mut hub) = (Context::default(), hub_of(3));
    hub.mini = true;
    hub.processes = false;
    hub.read_at = Instant::now() + Duration::from_secs(600);
    card(&ctx, &mut hub, Vec::new());
    card(&ctx, &mut hub, Vec::new());
    (ctx, hub)
}

fn key(ctx: &Context, hub: &mut Hub, key: Key, text: &str) -> Vec<String> {
    let mut drawn = card(ctx, hub, stroke(key, Default::default(), text));
    let up = Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers: Default::default() };
    drawn.extend(card(ctx, hub, vec![up]));
    drawn
}

#[test]
fn a_summoned_card_reads_after_it_is_drawn_and_processes_only_to_list_them() {
    let (_, mut hub) = mini_hub();
    hub.refresh();
    hub.apps.clear();
    hub.summoned(Pane::Apps);
    assert!(hub.apps.is_empty() && hub.due(), "nothing is read before the first frame");
    assert!(hub.refresh() && !hub.due() && !hub.refresh());
    assert!(hub.reading.processes.is_empty() && hub.reading.ram_total > 0);
    hub.switch(Pane::Top);
    assert!(hub.refresh());
    assert!(!hub.reading.processes.is_empty());
}

#[test]
fn a_card_that_is_away_is_read_for_only_if_the_config_asks() {
    let (_, mut hub) = mini_hub();
    hub.read_at = Instant::now() - STATS_EVERY;
    hub.reading = Reading::default();
    hub.read_unseen();
    assert_eq!(hub.reading.ram_total, 0);
    hub.background = true;
    hub.locked.store(true, Ordering::Relaxed);
    hub.read_unseen();
    assert_eq!(hub.reading.ram_total, 0, "locked");
    hub.locked.store(false, Ordering::Relaxed);
    hub.read_unseen();
    assert!(hub.reading.ram_total > 0 && hub.reading.processes.is_empty() && !hub.sample_due());
}

#[test]
fn the_mini_hub_is_one_card_with_the_machine_in_brief_over_the_apps() {
    let (ctx, mut hub) = mini_hub();
    let drawn = card(&ctx, &mut hub, Vec::new());
    for text in ["CPU", "MEMORY", "NETWORK", "a", "b"] {
        assert!(drawn.iter().any(|t| t == text), "{text}: {drawn:?}");
    }
    // The search is typed into at once but not shown until it takes a letter.
    assert!(!drawn.iter().any(|t| t.starts_with("Search")), "{drawn:?}");
    assert!(!drawn.iter().any(|t| t.contains("task") || t == "SYSTEM"));
    key(&ctx, &mut hub, Key::B, "b");
    assert_eq!(hub.prompt.query, "b");
    key(&ctx, &mut hub, Key::Enter, "");
    assert_eq!(launched(&mut hub), Some("b".into()));
}

#[test]
fn escape_unwinds_the_mini_hub_and_then_puts_it_away() {
    let (ctx, mut hub) = mini_hub();
    // A fresh one: out of the search field, where the sort key works, then the card.
    key(&ctx, &mut hub, Key::Escape, "");
    assert!(!hub.take_close() && !hub.prompt.takes_text());
    key(&ctx, &mut hub, Key::S, "s");
    key(&ctx, &mut hub, Key::N, "n");
    assert_eq!(hub.sort, Sort::New);
    key(&ctx, &mut hub, Key::Escape, "");
    assert!(hub.take_close());
    hub.dismissed();
    card(&ctx, &mut hub, Vec::new());
    card(&ctx, &mut hub, Vec::new());
    key(&ctx, &mut hub, Key::B, "b");
    assert_eq!(hub.prompt.query, "b");
    // Out of the field, then the search, then the card.
    for _ in 0..2 {
        key(&ctx, &mut hub, Key::Escape, "");
        assert!(!hub.take_close());
    }
    assert_eq!(hub.prompt.query, "");
    key(&ctx, &mut hub, Key::Escape, "");
    assert!(hub.take_close());
    // From a pane: back to the apps first.
    hub.switch(Pane::Aud);
    card(&ctx, &mut hub, Vec::new());
    card(&ctx, &mut hub, Vec::new());
    key(&ctx, &mut hub, Key::Escape, "");
    assert_eq!((hub.pane(), hub.take_close()), (Pane::Apps, false));
    key(&ctx, &mut hub, Key::Escape, "");
    assert!(!hub.take_close());
    key(&ctx, &mut hub, Key::Escape, "");
    assert!(hub.take_close());
}

#[test]
fn the_mini_hub_has_the_actions_and_is_put_away_clean() {
    let (ctx, mut hub) = mini_hub();
    key(&ctx, &mut hub, Key::Space, " ");
    assert_eq!(hub.pane(), Pane::Menu);
    key(&ctx, &mut hub, Key::Enter, "");
    assert_eq!(hub.pane(), Pane::Top);
    key(&ctx, &mut hub, Key::Z, "z");
    hub.dismissed();
    assert_eq!((hub.pane(), hub.tasks.prompt.query.as_str(), hub.prompt.query.as_str()), (Pane::Apps, "", ""));
}

#[test]
fn the_clipboard_is_with_the_hub_that_shows_it() {
    let ((_, mut mini), (_, mut hub)) = (mini_hub(), shown());
    mini.has_clipboard = false;
    hub.switch(Pane::Clp);
    assert!(!mini.borrow_clipboard(&mut hub), "the mini hub is not showing it");
    mini.switch(Pane::Clp);
    assert!(mini.borrow_clipboard(&mut hub));
    assert_eq!((mini.has_clipboard, hub.has_clipboard, hub.pane(), mini.pane()), (true, false, Pane::Apps, Pane::Clp));
    hub.switch(Pane::Clp);
    assert!(hub.borrow_clipboard(&mut mini));
    assert_eq!((hub.has_clipboard, mini.pane()), (true, Pane::Apps));
}

#[test]
fn a_network_is_asked_for_with_its_password_and_nothing_runs() {
    use deskkit::networks::{Act, Event as Got, Network};
    let (ctx, mut hub) = shown();
    run_action(&ctx, &mut hub, "net");
    assert_eq!(hub.panes.net.link.sent, [Act::Rescan]);
    let cafe = Network { ssid: "cafe".into(), signal: 50, secured: true, saved: false, active: false };
    hub.panes.net.widget.got(Got::Listed { networks: vec![cafe], scanning: false });
    frame(&ctx, &mut hub, Vec::new());
    press(&ctx, &mut hub, Key::Enter);
    let connect = |password| Act::Connect { ssid: "cafe".into(), password };
    assert_eq!(hub.panes.net.link.sent.last(), Some(&connect(None)));
    hub.panes.net.widget.got(Got::Password { ssid: "cafe".into(), rejected: false });
    frame(&ctx, &mut hub, Vec::new());
    // Space, capitals and `?` are all part of it.
    space_bar(&ctx, &mut hub);
    shift(&ctx, &mut hub, Key::L);
    typed(&ctx, &mut hub, Key::Questionmark, "?");
    assert_eq!((hub.panes.shown, hub.focus, hub.help), (Pane::Net, Region::Apps, false));
    press(&ctx, &mut hub, Key::Enter);
    assert_eq!(hub.panes.net.link.sent.last(), Some(&connect(Some(" L?".into()))));
    assert_eq!(hub.panes.net.widget.prompt.query, "");
}

#[test]
fn an_output_is_made_the_default() {
    use deskkit::outputs::{Act, Event as Got, Output};
    let (ctx, mut hub) = shown();
    run_action(&ctx, &mut hub, "aud");
    let output = |name: &str, default| Output {
        name: name.into(),
        description: name.into(),
        default,
        input: false,
        level: None,
        muted: false,
    };
    hub.panes.aud.widget.got(Got::Listed(vec![output("speakers", true), output("headset", false)]));
    frame(&ctx, &mut hub, Vec::new());
    press(&ctx, &mut hub, Key::ArrowDown);
    press(&ctx, &mut hub, Key::Enter);
    assert_eq!(hub.panes.aud.link.sent.last(), Some(&Act::Set("headset".into())));
}

/// A `Fake` the test can look into while the hub owns it.
struct Shared(std::rc::Rc<std::cell::RefCell<crate::notifs::Fake>>);

impl Source for Shared {
    fn poll(&mut self) -> Option<deskkit::notification::Event> {
        self.0.borrow_mut().poll()
    }

    fn ask(&mut self, act: deskkit::notification::Act) {
        self.0.borrow_mut().ask(act);
    }
}

fn a_hub_with_notifications(count: u64) -> (Hub, std::rc::Rc<std::cell::RefCell<crate::notifs::Fake>>) {
    use deskkit::notification::Notification;
    let items = (1..=count)
        .map(|id| Notification {
            id,
            app: "App".into(),
            title: format!("Title {id}"),
            unread: true,
            ..Default::default()
        })
        .collect();
    let source = std::rc::Rc::new(std::cell::RefCell::new(crate::notifs::Fake::new(items)));
    let mut hub = Hub::new(&Context::default());
    hub.notifications = true;
    hub.use_notifications(Box::new(Shared(source.clone())));
    (hub, source)
}

#[test]
fn the_center_is_a_column_that_takes_the_focus_and_asks_its_source() {
    use deskkit::notification::Act;
    let ctx = Context::default();
    let (mut hub, source) = a_hub_with_notifications(3);
    frame(&ctx, &mut hub, Vec::new());
    assert_eq!(hub.focus, Region::Apps);
    // Shift + l goes right, to the center, whose letters are then keys and not typed into the apps' search.
    shift(&ctx, &mut hub, Key::L);
    assert_eq!(hub.focus, Region::Center);
    assert_eq!(hub.prompt.query, "");
    frame(&ctx, &mut hub, stroke(Key::X, Default::default(), "x"));
    frame(&ctx, &mut hub, stroke(Key::D, Default::default(), "d"));
    assert_eq!(source.borrow().asked, [Act::Dismiss(1), Act::Dnd(true)]);
    // Back to the apps with Shift + j.
    shift(&ctx, &mut hub, Key::J);
    assert_eq!(hub.focus, Region::Apps);
}

#[test]
fn a_hub_without_the_center_has_no_column_for_the_focus_to_go_to() {
    let ctx = Context::default();
    let (mut hub, _) = a_hub_with_notifications(1);
    hub.notifications = false;
    frame(&ctx, &mut hub, Vec::new());
    shift(&ctx, &mut hub, Key::L);
    assert_eq!(hub.focus, Region::Apps);
}

#[test]
fn the_center_is_on_by_default_in_the_config_and_the_hub_says_no_service_without_a_source() {
    assert!(paper::Settings::default().notifications);
    let ctx = Context::default();
    let mut hub = Hub::new(&ctx);
    hub.notifications = true;
    frame(&ctx, &mut hub, Vec::new());
    assert_eq!(hub.center.unread(), 0);
}
