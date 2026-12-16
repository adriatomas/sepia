//! Integrated terminal against a real PTY (`/bin/sh`, so the user's shell config
//! never runs in tests).

use gitocean_core::term::{TermEvent, Terminals};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn collector(t: &Terminals) -> Arc<Mutex<Vec<TermEvent>>> {
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = events.clone();
    t.set_sink(Box::new(move |e| sink.lock().unwrap().push(e)));
    events
}

fn output(events: &Mutex<Vec<TermEvent>>, id: u32) -> String {
    events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            TermEvent::Output { id: i, data } if *i == id => Some(data.as_str()),
            _ => None,
        })
        .collect()
}

fn wait_for(what: &str, mut ok: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ok() {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn sh() -> Vec<String> {
    vec!["/bin/sh".into()]
}

#[test]
fn runs_commands_in_the_folder_and_reports_exit() {
    let dir = tempfile::tempdir().unwrap();
    let t = Terminals::default();
    let events = collector(&t);
    let opened = t.open(dir.path(), 80, 24, Some(&sh())).unwrap();
    assert_eq!(opened.shell, "sh");

    t.write(opened.id, "echo suma=$((40+2)); pwd; printf 'ñ🌊\\n'\n").unwrap();
    let real = dir.path().canonicalize().unwrap().display().to_string();
    wait_for("output", || {
        let o = output(&events, opened.id);
        o.contains("suma=42") && o.contains(&real) && o.contains("ñ🌊")
    });

    t.write(opened.id, "exit 3\n").unwrap();
    wait_for("exit", || events.lock().unwrap().iter().any(|e| matches!(e, TermEvent::Exit { .. })));
    let exit = events.lock().unwrap().iter().find_map(|e| match e {
        TermEvent::Exit { id, code } => Some((*id, *code)),
        _ => None,
    });
    assert_eq!(exit, Some((opened.id, Some(3))));
    assert_eq!(t.count(), 0, "an exited shell frees its session");
    assert!(t.write(opened.id, "x").is_err());
}

#[test]
fn resize_reaches_the_shell() {
    let dir = tempfile::tempdir().unwrap();
    let t = Terminals::default();
    let events = collector(&t);
    let id = t.open(dir.path(), 80, 24, Some(&sh())).unwrap().id;
    t.resize(id, 132, 40).unwrap();
    t.write(id, "stty size\n").unwrap();
    wait_for("new size", || output(&events, id).contains("40 132"));
    t.close(id);
}

#[test]
fn close_kills_the_shell_and_several_can_coexist() {
    let dir = tempfile::tempdir().unwrap();
    let t = Terminals::default();
    let events = collector(&t);
    let a = t.open(dir.path(), 80, 24, Some(&sh())).unwrap().id;
    let b = t.open(dir.path(), 80, 24, Some(&sh())).unwrap().id;
    assert_ne!(a, b);
    assert_eq!(t.count(), 2);
    t.close(a);
    assert_eq!(t.count(), 1);
    wait_for("exit of a", || events.lock().unwrap().iter().any(|e| matches!(e, TermEvent::Exit { id, .. } if *id == a)));
    t.write(b, "echo sigo\n").unwrap();
    wait_for("b alive", || output(&events, b).contains("sigo"));
}

#[test]
fn rejects_a_missing_folder() {
    let t = Terminals::default();
    let err = t.open(std::path::Path::new("/no/existe/gitocean"), 80, 24, Some(&sh())).unwrap_err();
    assert_eq!(err.code(), "invalid_params");
}
