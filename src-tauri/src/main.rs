// GitOcean desktop shell: one window, one RPC command, one file watcher.
// No telemetry, no updater. Network: only git remotes and their GitHub/GitLab API.

use gitocean_core::rpc::Core;
use notify_debouncer_mini::{new_debouncer, notify::RecursiveMode, DebounceEventResult, DebouncedEventBatch, Debouncer};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{Emitter, State};

type Watcher = Debouncer<notify_debouncer_mini::notify::RecommendedWatcher>;

struct AppState {
    core: Arc<Core>,
    /// The repo being watched and its watcher.
    watcher: Mutex<Option<(String, Watcher)>>,
}

/// Every UI call goes through here; git work runs off the main thread.
#[tauri::command]
async fn rpc(state: State<'_, AppState>, method: String, params: Value) -> Result<Value, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.call_json(&method, params))
        .await
        .map_err(|e| e.to_string())
}

/// Watch one repository and emit `repo-changed`. `path: None` stops watching, but
/// only if `unwatch` (the caller's repo) is still the one watched: a tab that is
/// closing must not stop the watcher the next tab has just started.
#[tauri::command]
fn watch_repo(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    path: Option<String>,
    unwatch: Option<String>,
) -> Result<(), String> {
    let mut slot = state.watcher.lock().map_err(|e| e.to_string())?;
    let Some(path) = path else {
        let mine = match (&*slot, &unwatch) {
            (Some((watched, _)), Some(u)) => watched == u,
            _ => unwatch.is_none(),
        };
        if mine {
            *slot = None; // dropping the debouncer stops it
        }
        return Ok(());
    };
    *slot = None;
    let emit_path = path.clone();
    let watcher = start_watcher(Path::new(&path), move || {
        let _ = app.emit("repo-changed", &emit_path);
    })?;
    *slot = Some((path, watcher));
    Ok(())
}

fn start_watcher(root: &Path, on_change: impl Fn() + Send + 'static) -> Result<Watcher, String> {
    let root_dir = root.to_path_buf();
    let mut debouncer = new_debouncer(Duration::from_millis(350), move |res: DebounceEventResult| {
        let changed = match res {
            Ok(DebouncedEventBatch::Events(events)) => {
                let paths: Vec<PathBuf> = events.iter().map(|e| e.path.clone()).filter(|p| is_relevant(p)).collect();
                !paths.is_empty() && !all_ignored(&root_dir, &paths)
            }
            // the backend lost events (or a future batch kind): refresh to be safe
            Ok(_) => true,
            Err(_) => false,
        };
        if changed {
            on_change();
        }
    })
    .map_err(|e| e.to_string())?;
    debouncer
        .watcher()
        .watch(root, RecursiveMode::Recursive)
        .map_err(|e| e.to_string())?;
    Ok(debouncer)
}

/// True when every changed path is ignored by the repo's .gitignore rules (build
/// output, node_modules, .venv…): such changes never show up, so no refresh. Anything
/// inside .git (HEAD, refs, index) always counts.
fn all_ignored(root: &Path, paths: &[PathBuf]) -> bool {
    let canonical = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut input = Vec::new();
    for p in paths {
        if p.components().any(|c| c.as_os_str() == ".git") {
            return false;
        }
        let Some(rel) = p.strip_prefix(&canonical).or_else(|_| p.strip_prefix(root)).ok() else {
            return false;
        };
        input.extend_from_slice(rel.to_string_lossy().as_bytes());
        input.push(0);
    }
    // tracked files are never reported as ignored, even inside an ignored folder
    let git = gitocean_core::git::Git::new(root);
    match git.exec(&["check-ignore", "--stdin", "-z"], Some(&input)) {
        Ok(out) if out.code == Some(0) => out.stdout.split(|b| *b == 0).filter(|s| !s.is_empty()).count() >= paths.len(),
        _ => false, // exit 1: nothing ignored; errors: refresh to be safe
    }
}

/// Ignore churn that never changes what we show (object writes, lock files, logs).
fn is_relevant(path: &Path) -> bool {
    let s = path.to_string_lossy();
    // git's own lock files only: uv.lock, Cargo.lock, yarn.lock… are real changes
    let git_lock = s.contains("/.git/") && s.ends_with(".lock");
    !(s.contains("/.git/objects/") || s.contains("/.git/logs/") || git_lock || s.contains("/.git/fsmonitor"))
}

#[cfg(test)]
mod tests {
    use super::{is_relevant, start_watcher};
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    #[test]
    fn watcher_filter() {
        assert!(is_relevant(Path::new("/r/src/main.rs")));
        assert!(is_relevant(Path::new("/r/.git/index")));
        assert!(is_relevant(Path::new("/r/.git/refs/heads/main")));
        assert!(!is_relevant(Path::new("/r/.git/objects/ab/cdef")));
        assert!(!is_relevant(Path::new("/r/.git/index.lock")));
        assert!(!is_relevant(Path::new("/r/.git/logs/HEAD")));
        assert!(!is_relevant(Path::new("/r/.git/refs/heads/main.lock")));
        // lockfiles of the project are changes like any other
        assert!(is_relevant(Path::new("/r/uv.lock")));
        assert!(is_relevant(Path::new("/r/app/Cargo.lock")));
        assert!(is_relevant(Path::new("/r/yarn.lock")));
    }

    /// Real FSEvents: editing a file, or only a lockfile, reaches the UI.
    #[test]
    fn watcher_reports_edits_including_lockfiles() {
        let dir = tempfile::tempdir().unwrap();
        let ok = std::process::Command::new("git").arg("init").arg("-q").current_dir(dir.path()).status().unwrap();
        assert!(ok.success());
        std::fs::write(dir.path().join(".gitignore"), "target/\n").unwrap();
        std::fs::write(dir.path().join("README.md"), "uno").unwrap();
        std::fs::write(dir.path().join("uv.lock"), "v1").unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let h = hits.clone();
        let _w = start_watcher(dir.path(), move || {
            h.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        let wait_for_hit = |what: &str| {
            let start = Instant::now();
            while hits.load(Ordering::SeqCst) == 0 {
                assert!(start.elapsed() < Duration::from_secs(8), "no change event for {what}");
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        std::thread::sleep(Duration::from_millis(600)); // let FSEvents settle
        hits.store(0, Ordering::SeqCst);
        std::fs::write(dir.path().join("README.md"), "dos").unwrap();
        wait_for_hit("README.md");

        std::thread::sleep(Duration::from_millis(900));
        hits.store(0, Ordering::SeqCst);
        std::fs::write(dir.path().join("uv.lock"), "v2").unwrap();
        wait_for_hit("uv.lock");

        // files ignored by .gitignore (build output…) do not refresh either
        std::thread::sleep(Duration::from_millis(900));
        hits.store(0, Ordering::SeqCst);
        std::fs::create_dir(dir.path().join("target")).unwrap();
        std::fs::write(dir.path().join("target/out.bin"), "x").unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(hits.load(Ordering::SeqCst), 0, "ignored build output must not refresh");

        // git's own lock files alone do not refresh
        std::thread::sleep(Duration::from_millis(900));
        hits.store(0, Ordering::SeqCst);
        std::fs::write(dir.path().join(".git/index.lock"), "x").unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(hits.load(Ordering::SeqCst), 0, "a .git/*.lock alone must not refresh");
    }
}

/// Swap the Dock icon to match the UI theme. macOS 14 bundles carry a single icon, so
/// the light one ships in the .app and the dark one is applied at runtime.
/// Open an https link in the default browser (PR pages, token settings).
#[tauri::command]
fn open_external(url: String) -> Result<(), String> {
    if !url.starts_with("https://") || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("only https links can be opened".into());
    }
    std::process::Command::new("/usr/bin/open")
        .arg(&url)
        .status()
        .map_err(|e| e.to_string())
        .and_then(|s| if s.success() { Ok(()) } else { Err(format!("open failed: {s}")) })
}

#[tauri::command]
fn set_dock_icon(app: tauri::AppHandle, dark: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let png: &'static [u8] = if dark {
            include_bytes!("../icons/dock-dark.png")
        } else {
            include_bytes!("../icons/dock-light.png")
        };
        app.run_on_main_thread(move || dock::set_icon(png))
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, dark);
    Ok(())
}

#[cfg(target_os = "macos")]
mod dock {
    use objc2::{AllocAnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    pub fn set_icon(png: &[u8]) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let data = NSData::with_bytes(png);
        let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) else { return };
        let app = NSApplication::sharedApplication(mtm);
        // SAFETY: called on the main thread with a valid, retained image.
        unsafe { app.setApplicationIconImage(Some(&image)) };
    }
}

/// `gitocean /path/to/repo` or `open -a GitOcean --args /path/to/repo`.
fn initial_repo_from_args() -> Option<PathBuf> {
    std::env::args()
        .skip(1)
        .find(|a| !a.starts_with("-psn") && !a.starts_with('-'))
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
}

/// Native menu. Like a browser, ⌘W closes the current tab (not the window), ⌘T opens
/// one and ⇧⌘T reopens the last closed; Edit keeps copy/paste working in text fields.
fn build_menu(app: &tauri::AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let sep = || PredefinedMenuItem::separator(app);
    let app_menu = Submenu::with_items(app, "GitOcean", true, &[
        &PredefinedMenuItem::about(app, Some("About GitOcean"), None)?,
        &sep()?,
        &PredefinedMenuItem::services(app, Some("Services"))?,
        &sep()?,
        &PredefinedMenuItem::hide(app, Some("Hide GitOcean"))?,
        &PredefinedMenuItem::hide_others(app, Some("Hide Others"))?,
        &PredefinedMenuItem::show_all(app, Some("Show All"))?,
        &sep()?,
        &PredefinedMenuItem::quit(app, Some("Quit GitOcean"))?,
    ])?;
    let file = Submenu::with_items(app, "File", true, &[
        &MenuItem::with_id(app, "new-tab", "New Tab", true, Some("CmdOrCtrl+T"))?,
        &MenuItem::with_id(app, "close-tab", "Close Tab", true, Some("CmdOrCtrl+W"))?,
        &MenuItem::with_id(app, "reopen-tab", "Reopen Closed Tab", true, Some("CmdOrCtrl+Shift+T"))?,
    ])?;
    let edit = Submenu::with_items(app, "Edit", true, &[
        // ⌘Z undoes text in a focused field, otherwise the last git operation (UI decides)
        &MenuItem::with_id(app, "undo", "Undo", true, Some("CmdOrCtrl+Z"))?,
        &MenuItem::with_id(app, "redo", "Redo", true, Some("CmdOrCtrl+Shift+Z"))?,
        &sep()?,
        &PredefinedMenuItem::cut(app, Some("Cut"))?,
        &PredefinedMenuItem::copy(app, Some("Copy"))?,
        &PredefinedMenuItem::paste(app, Some("Paste"))?,
        &PredefinedMenuItem::select_all(app, Some("Select All"))?,
    ])?;
    let view = Submenu::with_items(app, "View", true, &[
        &MenuItem::with_id(app, "toggle-terminal", "Toggle Terminal", true, Some("Alt+CmdOrCtrl+T"))?,
        &sep()?,
        &PredefinedMenuItem::fullscreen(app, Some("Enter Full Screen"))?,
    ])?;
    let window = Submenu::with_items(app, "Window", true, &[
        &PredefinedMenuItem::minimize(app, Some("Minimize"))?,
        &PredefinedMenuItem::maximize(app, Some("Zoom"))?,
    ])?;
    Menu::with_items(app, &[&app_menu, &file, &edit, &view, &window])
}

fn main() {
    let core = Arc::new(Core::with_default_dir(initial_repo_from_args()));
    let sink_core = core.clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            // long operations (clone) report progress to the UI as `op-progress`
            let handle = app.handle().clone();
            sink_core.set_progress_sink(Box::new(move |op, line| {
                let _ = handle.emit("op-progress", serde_json::json!({ "op": op, "line": line }));
            }));
            let term_handle = app.handle().clone();
            sink_core.set_term_sink(Box::new(move |ev| {
                let _ = term_handle.emit("term", &ev);
            }));
            app.set_menu(build_menu(app.handle())?)?;
            Ok(())
        })
        // tab commands from the menu go to the UI as `menu` events
        .on_menu_event(|app, event| {
            let id = event.id().as_ref();
            if matches!(id, "new-tab" | "close-tab" | "reopen-tab" | "undo" | "redo" | "toggle-terminal") {
                let _ = app.emit("menu", id);
            }
        })
        .manage(AppState {
            core,
            watcher: Mutex::new(None),
        })
        .invoke_handler(tauri::generate_handler![rpc, watch_repo, set_dock_icon, open_external])
        .run(tauri::generate_context!())
        .expect("error while running GitOcean");
}
