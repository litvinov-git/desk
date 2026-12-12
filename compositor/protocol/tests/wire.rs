use protocol::*;
use serde_json::{Value, json};

fn parse(text: &str) -> Result<Request, Reply> {
    parse_request(text.as_bytes())
}

fn error_code(reply: &Reply) -> ErrorCode {
    match &reply.outcome {
        Outcome::Err(error) => error.code,
        Outcome::Ok(_) => panic!("not an error: {reply:?}"),
    }
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}

#[test]
fn every_command_survives_the_wire() {
    let commands = [
        Command::Hello { v: 1 },
        Command::Monitors,
        Command::Workspaces,
        Command::Focused,
        Command::WindowAreas,
        Command::Locked,
        Command::Run {
            action: Action::Show("S".into()),
        },
        Command::Run {
            action: Action::Resize(Direction::Left),
        },
        Command::Run {
            action: Action::ToggleMonocle,
        },
        Command::Lock,
        Command::MonitorEnable {
            name: "DP-1".into(),
            enabled: false,
        },
        Command::MonitorRotate {
            name: "eDP-1".into(),
            rotation: 3,
        },
        Command::Subscribe {
            events: vec![EventKind::Workspace, EventKind::Lock],
        },
    ];
    for command in commands {
        let request = Request { id: 7, command };
        let line = encode(&request);
        assert_eq!(line.last(), Some(&b'\n'));
        assert_eq!(parse_request(&line).unwrap(), request);
    }
}

#[test]
fn the_names_list_matches_the_commands() {
    // Each name must be accepted as a command (its arguments may be missing,
    // but then it is bad arguments, never an unknown command).
    for name in [
        "hello",
        "monitors",
        "workspaces",
        "focused",
        "locked",
        "run",
        "lock",
        "monitor-enable",
        "monitor-rotate",
        "subscribe",
    ] {
        let line = json!({"id": 1, "cmd": name}).to_string();
        if let Err(reply) = parse(&line) {
            assert_eq!(error_code(&reply), ErrorCode::BadArguments, "{name}");
        }
    }
    let unknown = parse(r#"{"id":1,"cmd":"reboot"}"#).unwrap_err();
    assert_eq!(error_code(&unknown), ErrorCode::UnknownCommand);
}

#[test]
fn requests_look_as_documented() {
    let request = parse(r#"{"id":3,"cmd":"run","action":{"show":"S"}}"#).unwrap();
    assert_eq!(request.id, 3);
    assert_eq!(
        request.command,
        Command::Run {
            action: Action::Show("S".into())
        }
    );
    let request = parse(r#"{"id":4,"cmd":"run","action":"close"}"#).unwrap();
    assert_eq!(
        request.command,
        Command::Run {
            action: Action::Close
        }
    );
    let request = parse(r#"{"id":5,"cmd":"subscribe","events":["workspace","lock"]}"#).unwrap();
    assert_eq!(
        request.command,
        Command::Subscribe {
            events: vec![EventKind::Workspace, EventKind::Lock]
        }
    );
}

#[test]
fn unknown_fields_are_ignored() {
    let request = parse(r#"{"id":1,"cmd":"locked","later":[1,2],"v":9}"#).unwrap();
    assert_eq!(request.command, Command::Locked);
}

#[test]
fn replies_look_as_documented() {
    let done = text(encode(&Reply::done(2)));
    assert_eq!(done, "{\"id\":2,\"ok\":null}\n");

    let hello = Reply::ok(
        1,
        &Hello {
            v: VERSION,
            name: "compositor".into(),
        },
    );
    // Key order inside a payload is not part of the format.
    assert_eq!(
        serde_json::to_value(&hello).unwrap(),
        json!({"id": 1, "ok": {"v": 1, "name": "compositor"}})
    );

    let error = Reply::err(9, ErrorCode::UnknownCommand, "no");
    assert_eq!(
        text(encode(&error)),
        "{\"id\":9,\"err\":{\"code\":\"unknown-command\",\"msg\":\"no\"}}\n"
    );
}

#[test]
fn replies_read_back() {
    for reply in [
        Reply::done(1),
        Reply::ok(2, &vec![1, 2, 3]),
        Reply::err(3, ErrorCode::NotFound, "no such monitor"),
    ] {
        let line = encode(&reply);
        assert_eq!(serde_json::from_slice::<Reply>(&line).unwrap(), reply);
    }
}

#[test]
fn state_payloads_look_as_documented() {
    let workspaces = vec![Workspace {
        name: "A".into(),
        mode: Mode::Dwindle,
        monitor: Some("eDP-1".into()),
        windows: 2,
    }];
    let reply = Reply::ok(1, &workspaces);
    assert_eq!(
        serde_json::to_value(&reply).unwrap(),
        json!({"id": 1, "ok": [{"name": "A", "mode": "dwindle", "monitor": "eDP-1", "windows": 2}]})
    );
    let none = Reply::ok(2, &Option::<Focused>::None);
    assert_eq!(text(encode(&none)), "{\"id\":2,\"ok\":null}\n");
}

#[test]
fn events_look_as_documented() {
    let event = Event::Workspace {
        monitor: "eDP-1".into(),
        from: "A".into(),
        to: "S".into(),
    };
    assert_eq!(
        text(encode(&event)),
        "{\"event\":\"workspace\",\"monitor\":\"eDP-1\",\"from\":\"A\",\"to\":\"S\"}\n"
    );
    assert_eq!(event.kind(), EventKind::Workspace);

    let switch = Event::Switch {
        switch: Switch::TabletMode,
        on: true,
    };
    assert_eq!(
        serde_json::to_value(&switch).unwrap(),
        json!({"event": "switch", "switch": "tablet-mode", "on": true})
    );
    assert_eq!(
        serde_json::from_value::<Event>(serde_json::to_value(&switch).unwrap()).unwrap(),
        switch
    );
    // The name a client subscribes with is the name the event carries.
    let kind = serde_json::to_value(switch.kind()).unwrap();
    assert_eq!(kind, serde_json::to_value(&switch).unwrap()["event"]);
}

#[test]
fn bad_requests_get_an_error_to_send_back() {
    let cases = [
        ("", ErrorCode::BadJson, 0),
        ("not json", ErrorCode::BadJson, 0),
        ("[1,2]", ErrorCode::BadJson, 0),
        ("{}", ErrorCode::BadJson, 0),
        (r#"{"id":"1","cmd":"locked"}"#, ErrorCode::BadJson, 0),
        (r#"{"id":-1,"cmd":"locked"}"#, ErrorCode::BadJson, 0),
        (r#"{"id":5}"#, ErrorCode::BadJson, 5),
        (r#"{"id":5,"cmd":7}"#, ErrorCode::BadJson, 5),
        (r#"{"id":5,"cmd":"nope"}"#, ErrorCode::UnknownCommand, 5),
        (r#"{"id":5,"cmd":"run"}"#, ErrorCode::BadArguments, 5),
        (
            r#"{"id":5,"cmd":"run","action":{"spawn":"rm -rf ~"}}"#,
            ErrorCode::BadArguments,
            5,
        ),
        (
            r#"{"id":5,"cmd":"monitor-rotate","name":"x","rotation":300}"#,
            ErrorCode::BadArguments,
            5,
        ),
        (
            r#"{"id":5,"cmd":"subscribe","events":["nothing"]}"#,
            ErrorCode::BadArguments,
            5,
        ),
    ];
    for (line, code, id) in cases {
        let reply = parse(line).unwrap_err();
        assert_eq!((error_code(&reply), reply.id), (code, id), "{line:?}");
    }
}

#[test]
fn there_is_no_way_to_spawn_or_quit() {
    for action in [
        json!({"spawn": "x"}),
        json!("quit"),
        json!("unlock"),
        json!({"custom": 1}),
    ] {
        let line = json!({"id": 1, "cmd": "run", "action": action}).to_string();
        assert!(parse(&line).is_err(), "{line}");
    }
    for cmd in ["unlock", "exec", "quit", "screenshot", "type"] {
        let line = json!({"id": 1, "cmd": cmd}).to_string();
        let reply = parse(&line).unwrap_err();
        assert_eq!(error_code(&reply), ErrorCode::UnknownCommand, "{cmd}");
    }
}

#[test]
fn garbage_never_panics() {
    let nested = "[".repeat(100_000);
    let mut inputs: Vec<Vec<u8>> = vec![
        nested.into_bytes(),
        vec![0xff, 0xfe, 0x00, b'{'],
        b"{\"id\":1,\"cmd\":\"run\",\"action\":".to_vec(),
        format!("{{\"id\":1,\"cmd\":\"{}\"}}", "x".repeat(10_000)).into_bytes(),
        b"{\"id\":18446744073709551616,\"cmd\":\"locked\"}".to_vec(),
    ];
    // A cheap pseudo-random sweep, so no new dependency is needed.
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    for length in 0..200 {
        let bytes = (0..length)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                (seed & 0xff) as u8
            })
            .collect();
        inputs.push(bytes);
    }
    for input in inputs {
        assert!(parse_request(&input).is_err() || input.starts_with(b"{\"id\""));
    }
}

fn complete(text: &str) -> Line {
    Line::Complete(text.as_bytes().to_vec())
}

#[test]
fn lines_are_cut_from_pieces() {
    let mut lines = Lines::default();
    assert!(lines.push(b"{\"id\":1,").is_empty());
    assert!(lines.is_partial());
    assert_eq!(
        lines.push(b"\"cmd\":\"locked\"}\n{\"id\":2"),
        [complete(r#"{"id":1,"cmd":"locked"}"#)]
    );
    assert_eq!(lines.push(b"}\n\n\n"), [complete(r#"{"id":2}"#)]);
    assert!(!lines.is_partial());
    assert_eq!(lines.push(b"a\nb\n"), [complete("a"), complete("b")]);
}

#[test]
fn a_line_at_the_limit_is_accepted_and_one_past_it_is_not() {
    let mut lines = Lines::default();
    let mut exact = vec![b'a'; MAX_LINE];
    exact.push(b'\n');
    assert_eq!(lines.push(&exact), [Line::Complete(vec![b'a'; MAX_LINE])]);

    let mut over = vec![b'a'; MAX_LINE + 1];
    over.push(b'\n');
    assert_eq!(lines.push(&over), [Line::TooLong]);
    assert!(!lines.is_partial());
}

#[test]
fn a_long_line_is_dropped_whatever_the_piece_sizes() {
    let mut lines = Lines::default();
    let mut found = Vec::new();
    // Far past the limit, in pieces, with no newline.
    for _ in 0..(MAX_LINE / 1000 + 20) {
        found.extend(lines.push(&[b'x'; 1000]));
        assert!(lines.buffer_len() <= MAX_LINE);
    }
    assert_eq!(found, [Line::TooLong]);
    assert!(lines.is_partial());
    // The next line after the long one is read normally.
    assert_eq!(lines.push(b"yyy\nok\n"), [complete("ok")]);
    assert!(!lines.is_partial());
}

#[test]
fn replies_to_bad_lines_can_be_sent_as_they_are() {
    let reply = parse_request(b"not json").unwrap_err();
    let line = encode(&reply);
    let value: Value = serde_json::from_slice(&line).unwrap();
    assert_eq!(value["err"]["code"], "bad-json");
    assert_eq!(value["id"], 0);
}

#[test]
fn grant_commands_parse() {
    for line in [
        json!({"id": 1, "cmd": "grants"}),
        json!({"id": 1, "cmd": "grant", "scopes": ["inspect", "capture"], "pid": 5}),
        json!({"id": 1, "cmd": "grant", "scopes": ["input"], "pid": 5, "ttl": 60, "descendants": true}),
        json!({"id": 1, "cmd": "delegate", "pid": 5, "scopes": ["inspect"]}),
        json!({"id": 1, "cmd": "revoke"}),
        json!({"id": 1, "cmd": "revoke", "grant": 3}),
        json!({"id": 1, "cmd": "can", "scope": "capture"}),
        json!({"id": 1, "cmd": "windows"}),
        json!({"id": 1, "cmd": "focus-window", "window": 7}),
        json!({"id": 1, "cmd": "spawn", "argv": ["true"]}),
        json!({"id": 1, "cmd": "key", "keys": [29, 30]}),
    ] {
        assert!(parse(&line.to_string()).is_ok(), "{line}");
    }
    for line in [
        json!({"id": 1, "cmd": "grant", "scopes": ["root"], "pid": 5}),
        json!({"id": 1, "cmd": "grant", "scopes": ["input"]}),
        json!({"id": 1, "cmd": "spawn", "argv": "true"}),
    ] {
        let reply = parse(&line.to_string()).unwrap_err();
        assert_eq!(error_code(&reply), ErrorCode::BadArguments, "{line}");
    }
}

#[test]
fn rings_are_subsets_of_each_other() {
    use protocol::Ring;
    for scope in Ring::Observe.scopes() {
        assert!(Ring::Interact.scopes().contains(scope));
    }
    for scope in Ring::Interact.scopes() {
        assert!(Ring::Control.scopes().contains(scope));
    }
    assert_eq!(Ring::parse("control"), Some(Ring::Control));
}
