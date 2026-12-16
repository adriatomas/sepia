//! Development-only: serves `POST /rpc {method, params}` on 127.0.0.1 so the real
//! UI can run in a plain browser (via the Vite proxy) against real repositories.
//! Never shipped in the app bundle.
//!
//! Terminal output has no event channel here: the UI long-polls `term.poll {id}`.
//!
//! Usage: cargo run -p gitocean-devbridge -- [initial-repo]   (port: GITOCEAN_BRIDGE_PORT, default 7777)

use gitocean_core::rpc::Core;
use gitocean_core::term::TermEvent;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Pending {
    out: String,
    exit: Option<Option<u32>>,
}

type Outbox = Arc<(Mutex<HashMap<u32, Pending>>, Condvar)>;

/// Wait (up to 25 s) for output or the exit of terminal `id`, then hand it over.
fn poll(outbox: &Outbox, id: u32) -> Value {
    let (lock, cv) = &**outbox;
    let deadline = Instant::now() + Duration::from_secs(25);
    let mut all = lock.lock().unwrap();
    loop {
        let ready = all.get(&id).is_some_and(|p| !p.out.is_empty() || p.exit.is_some());
        let left = deadline.saturating_duration_since(Instant::now());
        if ready || left.is_zero() {
            break;
        }
        all = cv.wait_timeout(all, left).unwrap().0;
    }
    let p = all.remove(&id).unwrap_or_default();
    if p.exit.is_none() && !p.out.is_empty() {
        all.insert(id, Pending::default());
    }
    json!({ "ok": { "data": p.out, "exit": p.exit.is_some(), "code": p.exit.flatten() } })
}

fn main() {
    let port: u16 = std::env::var("GITOCEAN_BRIDGE_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(7777);
    let initial = std::env::args().nth(1).map(std::path::PathBuf::from);
    let core = Arc::new(Core::with_default_dir(initial));
    let outbox: Outbox = Arc::default();
    let sink = outbox.clone();
    core.set_term_sink(Box::new(move |ev| {
        let (lock, cv) = &*sink;
        let mut all = lock.lock().unwrap();
        match ev {
            TermEvent::Output { id, data } => all.entry(id).or_default().out.push_str(&data),
            TermEvent::Exit { id, code } => all.entry(id).or_default().exit = Some(code),
        }
        cv.notify_all();
    }));
    let server = tiny_http::Server::http(("127.0.0.1", port)).expect("could not bind the dev bridge port");
    eprintln!("gitocean-devbridge listening on http://127.0.0.1:{port}/rpc");

    // one thread per request: terminal long-polls must not block the other calls
    for mut req in server.incoming_requests() {
        let (core, outbox) = (core.clone(), outbox.clone());
        std::thread::spawn(move || {
            let (status, body) = if req.method() == &tiny_http::Method::Post && req.url() == "/rpc" {
                let mut raw = String::new();
                match req.as_reader().read_to_string(&mut raw).ok().and_then(|_| serde_json::from_str::<Value>(&raw).ok()) {
                    Some(msg) => {
                        let method = msg.get("method").and_then(Value::as_str).unwrap_or_default().to_string();
                        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
                        if method == "term.poll" {
                            let id = params.get("id").and_then(Value::as_u64).unwrap_or(0) as u32;
                            (200, poll(&outbox, id))
                        } else {
                            let started = Instant::now();
                            let out = core.call_json(&method, params);
                            if method != "term.write" {
                                eprintln!("{method} {:?}{}", started.elapsed(), if out.get("error").is_some() { " ERROR" } else { "" });
                            }
                            (200, out)
                        }
                    }
                    None => (400, json!({ "error": { "code": "invalid_params", "message": "bad JSON" } })),
                }
            } else {
                (404, json!({ "error": { "code": "not_found", "message": "POST /rpc only" } }))
            };
            let response = tiny_http::Response::from_string(body.to_string())
                .with_status_code(status)
                .with_header("content-type: application/json".parse::<tiny_http::Header>().unwrap());
            let _ = req.respond(response);
        });
    }
}
