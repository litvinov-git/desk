use super::*;
use crate::config;

/// A directory with `a` … `e` (`c` a directory holding `x`, `.h` hidden), and a session in it.
fn setup() -> (tempfile::TempDir, Session) {
    let dir = tempfile::tempdir().unwrap();
    for name in [".h", "a.txt", "b.rs", "d", "e"] {
        fs::write(dir.path().join(name), name).unwrap();
    }
    fs::create_dir(dir.path().join("c")).unwrap();
    fs::write(dir.path().join("c/x"), "x").unwrap();
    let session = Session::new(dir.path(), Config::default(), true).unwrap();
    (dir, session)
}

fn enter(session: &mut Session, line: &str) -> Effect {
    session.set_line(line);
    match session.submit() {
        Effect::Work(op) => session.perform(op, &mut || false),
        effect => effect,
    }
}

fn names(session: &Session) -> Vec<String> {
    session.shown().map(|(_, e)| printable(&e.name)).collect()
}

fn marked(session: &Session) -> Vec<String> {
    session.marks().iter().map(|m| name_of(m)).collect()
}

fn error(session: &Session) -> String {
    match session.status() {
        Status::Error(e) => e,
        other => panic!("{other:?}"),
    }
}

#[test]
fn labels_mark_and_feed_verbs() {
    let (dir, mut s) = setup();
    assert_eq!(names(&s), [".h", "a.txt", "b.rs", "c", "d", "e"]);
    enter(&mut s, "/bc f");
    assert_eq!(
        marked(&s),
        ["a.txt", "b.rs", "f"].map(String::from)[..2].iter().cloned().chain(["e".into()]).collect::<Vec<_>>()
    );
    enter(&mut s, "/bc:unmark");
    assert_eq!(marked(&s), ["e"]);
    // The verb takes what is marked and what is named.
    s.set_line("/b:rm");
    let Effect::Confirm(confirm) = s.submit() else { panic!() };
    assert_eq!(confirm.lines, ["a.txt", "e"]);
    assert!(dir.path().join("a.txt").exists());
    s.perform(confirm.op, &mut || false);
    assert_eq!(names(&s), [".h", "b.rs", "c", "d"]);
    assert!(marked(&s).is_empty());
    assert_eq!(s.line(), "");
}

#[test]
fn a_wrong_selection_runs_nothing() {
    let (_dir, mut s) = setup();
    for line in ["/ :rm", "/z:rm", "/ab z:rm", "/ba:rm", "/abc:rm", "/a rm:trash", "/"] {
        assert_eq!(enter(&mut s, line), Effect::None, "{line}");
        assert!(!error(&s).is_empty());
        assert_eq!((s.line(), s.count()), (line, 6));
        assert!(marked(&s).is_empty());
    }
    // A verb that destroys wants its whole name.
    assert_eq!(enter(&mut s, ":r"), Effect::None);
    assert_eq!(enter(&mut s, ":tras"), Effect::None);
}

#[test]
fn a_filter_keeps_the_labels_and_hides_from_ranges() {
    let (_dir, mut s) = setup();
    s.set_line(".");
    assert_eq!(names(&s), [".h", "a.txt", "b.rs"]);
    s.set_line("rs");
    assert_eq!(s.shown().map(|(i, _)| i).collect::<Vec<_>>(), [2]);
    enter(&mut s, "./af");
    assert_eq!(marked(&s), [".h", "a.txt", "b.rs"]);
    s.set_line("rs/a");
    assert!(error(&s).contains('a'));
}

#[test]
fn moving_about_and_escaping_one_step() {
    let (dir, mut s) = setup();
    s.set_line("c");
    s.submit();
    assert_eq!((s.dir().to_path_buf(), names(&s)), (dir.path().join("c"), vec!["x".to_string()]));
    s.parent();
    assert_eq!(s.highlighted().unwrap().name, "c");
    s.escape();
    assert_eq!(s.dir(), dir.path().join("c"));
    enter(&mut s, "/a");
    enter(&mut s, ":p");
    enter(&mut s, "/b");
    s.set_line("a /c :cp q");
    for line in ["a /c", "a", ""] {
        s.escape();
        assert_eq!(s.line(), line);
    }
    // The mark seen goes first, then back, and the mark left elsewhere last.
    s.escape();
    assert_eq!(marked(&s), ["x"]);
    assert_eq!(s.dir(), dir.path());
    let mut steps = 0;
    while !marked(&s).is_empty() {
        s.escape();
        steps += 1;
        assert!(steps < 10);
    }
}

#[test]
fn copy_and_move_take_the_whole_selection_or_nothing() {
    let (dir, mut s) = setup();
    fs::write(dir.path().join("c/d"), "old").unwrap();
    assert_eq!(enter(&mut s, "/bf:cp c"), Effect::None);
    assert!(error(&s).contains("exists"), "{}", error(&s));
    assert!(!dir.path().join("c/a.txt").exists());
    assert_eq!(enter(&mut s, "/bd:cp c"), Effect::None);
    assert!(error(&s).contains("into itself"), "{}", error(&s));
    assert!(!dir.path().join("c/a.txt").exists());
    enter(&mut s, "/bc:cp c");
    assert_eq!(fs::read_to_string(dir.path().join("c/a.txt")).unwrap(), "a.txt");
    assert!(dir.path().join("a.txt").exists());
    enter(&mut s, "/bc:mv new/");
    assert!(dir.path().join("new/b.rs").exists() && !dir.path().join("b.rs").exists());
    assert_eq!(enter(&mut s, "/ab:mv one"), Effect::None);
    assert!(error(&s).contains("not a directory"));
    // Marks from one directory go to the one shown.
    enter(&mut s, "/a");
    enter(&mut s, ":focus new");
    enter(&mut s, ":cp .");
    assert!(dir.path().join("new/.h").exists(), "{}", error(&s));
    assert!(marked(&s).is_empty());
}

#[test]
fn rename_create_mkdir() {
    let (dir, mut s) = setup();
    s.set_cursor(1);
    let rename = s.config().verbs.by_key(crate::key::Key::parse("f2").unwrap()).unwrap().clone();
    assert_eq!(s.press(&rename), Effect::Line { cursor: ":rename a".len() });
    assert_eq!(s.line(), ":rename a.txt");
    enter(&mut s, ":rename z.txt");
    assert_eq!(s.highlighted().unwrap().name, "z.txt");
    assert_eq!(enter(&mut s, ":rename d"), Effect::None);
    assert_eq!(enter(&mut s, "/ab:rename q"), Effect::None);
    enter(&mut s, ":mkdir m/n");
    assert!(dir.path().join("m/n").is_dir());
    assert_eq!(s.highlighted().unwrap().name, "m");
    enter(&mut s, ":touch t");
    assert!(dir.path().join("t").is_file());
    assert!(matches!(enter(&mut s, ":create made"), Effect::Run(p) if p[0].argv[1] == dir.path().join("made")));
}

#[test]
fn leaving_for_the_shell() {
    let (dir, mut s) = setup();
    let Effect::Quit(exit) = enter(&mut s, ":cd") else { panic!() };
    assert_eq!(exit.shell, format!("cd -- '{}'\n", dir.path().display()).into_bytes());
    s.set_line("c");
    let Effect::Quit(exit) = s.leave_at_highlight() else { panic!() };
    assert!(String::from_utf8(exit.shell).unwrap().ends_with("/c'\n"));
    let mut without = Session::new(dir.path(), Config::default(), false).unwrap();
    assert_eq!(enter(&mut without, ":cd"), Effect::None);
}

#[test]
fn a_users_verb_takes_the_selection_at_once_or_one_by_one() {
    let (dir, _) = setup();
    let config = config::parse(
        "[[verbs]]\ninvocation='all {name}'\nexternal='zip {name} {file:space-separated}'\nleave=false\n\
         [[verbs]]\ninvocation='one'\nexternal='cat {file}'\n\
         [[verbs]]\ninvocation='sh'\nexternal='echo {file} | wc'\nrun_in_parent_shell=true",
    )
    .unwrap();
    let mut s = Session::new(dir.path(), config, true).unwrap();
    let Effect::Run(programs) = enter(&mut s, "/bc:all x") else { panic!() };
    assert_eq!(programs.len(), 1);
    assert_eq!(programs[0].argv.len(), 4);
    let Effect::Quit(exit) = enter(&mut s, "/bc:one") else { panic!() };
    assert_eq!(exit.run.len(), 2);
    let Effect::Quit(exit) = enter(&mut s, "/b:sh") else { panic!() };
    assert_eq!(exit.shell, format!("echo '{}/a.txt' | wc\n", dir.path().display()).into_bytes());
}

#[test]
fn typed_labels_go_when_the_list_changes_and_marks_are_listed() {
    let (dir, mut s) = setup();
    enter(&mut s, "/bc");
    enter(&mut s, ":marks");
    assert!(s.showing_marks());
    assert_eq!(names(&s), ["a.txt", "b.rs"]);
    s.escape();
    assert!(!s.showing_marks());
    s.set_line("b /a :rm");
    s.refresh();
    assert_eq!(s.line(), "b /a :rm");
    fs::write(dir.path().join("0"), "").unwrap();
    s.refresh();
    // The labels would now name others: they go, and the verb with them.
    assert_eq!(s.line(), "b");
    s.set_line("");
    enter(&mut s, ":ss");
    assert_eq!(names(&s).last().unwrap(), "c");
}

#[test]
fn completion() {
    let (_dir, mut s) = setup();
    s.set_line(":mk");
    s.complete();
    assert_eq!(s.line(), ":mkdir ");
    s.set_line(":cp a");
    s.complete();
    assert_eq!(s.line(), ":cp a.txt");
    s.set_line(":focus c");
    s.complete();
    assert_eq!(s.line(), ":focus c/");
    s.set_line("abc");
    assert!(!s.complete());
}
