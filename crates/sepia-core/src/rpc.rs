//! One JSON RPC entry point shared by the Tauri shell and the dev bridge.

use crate::error::{Error, Result};
use crate::graph::LaneLayout;
use crate::model::{GraphRow, RefLabel};
use crate::repo::{DiffKind, LogStream, Repo};
use crate::settings::{self, Store};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Minimum number of commits read ahead when the graph needs more rows.
const LOG_CHUNK: usize = 600;
const MAX_PAGE: usize = 2000;
/// `repo.graphFind` gives up after this many commits.
const MAX_FIND_ROWS: usize = 300_000;

/// Laid-out history of one repository. `stream` is a live `git log` that is
/// read only as far as the UI needs; it is killed when the session is dropped.
struct GraphSession {
    layout: LaneLayout,
    rows: Vec<GraphRow>,
    labels: HashMap<String, Vec<RefLabel>>,
    stream: Option<LogStream>,
    exhausted: bool,
}

/// Receives `(operation, progress line)` for long operations such as clone.
pub type ProgressSink = Box<dyn Fn(&str, &str) + Send + Sync>;

pub struct Core {
    store: Store,
    initial_repo: Option<PathBuf>,
    graphs: Mutex<HashMap<String, GraphSession>>,
    progress: Mutex<Option<ProgressSink>>,
    home: PathBuf,
    history: Mutex<HashMap<String, crate::undo::History>>,
    terminals: crate::term::Terminals,
    forge: crate::forge::Forge,
}

impl Core {
    pub fn new(config_dir: impl AsRef<Path>, initial_repo: Option<PathBuf>) -> Self {
        let forge = crate::forge::Forge::from_env(config_dir.as_ref());
        Self {
            forge,
            store: Store::new(config_dir),
            initial_repo,
            graphs: Mutex::new(HashMap::new()),
            progress: Mutex::new(None),
            home: PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".into())),
            history: Mutex::new(HashMap::new()),
            terminals: crate::term::Terminals::default(),
        }
    }

    pub fn with_default_dir(initial_repo: Option<PathBuf>) -> Self {
        Self::new(settings::default_dir(), initial_repo)
    }

    /// Where progress lines go (the Tauri shell forwards them to the UI as events).
    pub fn set_progress_sink(&self, sink: ProgressSink) {
        *self.progress.lock().unwrap() = Some(sink);
    }

    /// Where terminal output goes (Tauri events, or the dev bridge's poll buffer).
    pub fn set_term_sink(&self, sink: crate::term::TermSink) {
        self.terminals.set_sink(sink);
    }

    pub fn terminals(&self) -> &crate::term::Terminals {
        &self.terminals
    }

    /// Replace the GitHub / GitLab client (tests point it at a fake API).
    pub fn with_forge(mut self, forge: crate::forge::Forge) -> Self {
        self.forge = forge;
        self
    }

    fn forge_repo(&self, params: &Value) -> Result<(Repo, crate::forge::ForgeRepo)> {
        let repo = self.repo(params)?;
        let fr = crate::forge::detect(&repo)?
            .ok_or_else(|| Error::InvalidParams("this repository has no GitHub or GitLab remote".into()))?;
        Ok((repo, fr))
    }

    fn forge_call(&self, method: &str, params: &Value) -> Result<Value> {
        use crate::forge;
        if method == "forge.info" {
            if params.get("refresh").and_then(Value::as_bool) == Some(true) {
                self.forge.forget_cached();
            }
            let repo = self.repo(params)?;
            return Ok(match forge::detect(&repo)? {
                None => Value::Null,
                Some(fr) => {
                    let auth = self.forge.auth(&fr).map(|a| a.source);
                    let mut v = json!(fr);
                    v["auth"] = json!(auth);
                    v
                }
            });
        }
        let (repo, fr) = self.forge_repo(params)?;
        match method {
            "forge.prs" => Ok(json!(self.forge.list(&fr)?)),
            "forge.pr" => Ok(json!(self.forge.detail(&fr, num_param(params, "number")?)?)),
            "forge.prDefaults" => Ok(json!(forge::defaults(&repo, &fr, &str_param(params, "branch")?)?)),
            "forge.createPr" => {
                let head = str_param(params, "head")?;
                if params.get("push").and_then(Value::as_bool) == Some(true) {
                    forge::push_branch(&repo, &fr, &head)?;
                }
                let new = forge::NewPull {
                    head,
                    base: str_param(params, "base")?,
                    title: str_param(params, "title")?.trim().to_string(),
                    body: opt_str(params, "body").unwrap_or_default(),
                    draft: params.get("draft").and_then(Value::as_bool).unwrap_or(false),
                };
                if new.title.is_empty() {
                    return Err(Error::InvalidParams("the title is empty".into()));
                }
                Ok(json!(self.forge.create(&fr, &new)?))
            }
            "forge.checkoutPr" => {
                let branch = forge::checkout(
                    &repo,
                    &fr,
                    num_param(params, "number")?,
                    &str_param(params, "headBranch")?,
                    params.get("fromFork").and_then(Value::as_bool).unwrap_or(false),
                )?;
                Ok(json!({ "branch": branch }))
            }
            "forge.connect" => Ok(json!({ "login": self.forge.connect(&fr, &str_param(params, "token")?)? })),
            "forge.disconnect" => {
                self.forge.disconnect(&fr)?;
                Ok(json!({}))
            }
            _ => Err(Error::UnknownMethod(method.to_string())),
        }
    }

    /// Override the home folder used to find `~/.gitkraken` (tests).
    pub fn with_home(mut self, home: impl Into<PathBuf>) -> Self {
        self.home = home.into();
        self
    }

    fn emit_progress(&self, op: &str, line: &str) {
        if let Some(sink) = self.progress.lock().unwrap().as_ref() {
            sink(op, line);
        }
    }

    /// Library entries enriched with `known` for the import dialogs.
    fn mark_known(&self, found: Vec<crate::discover::FoundRepo>) -> Value {
        let known: std::collections::HashSet<String> =
            self.store.load().recent.into_iter().map(|r| r.path).collect();
        json!(found
            .into_iter()
            .map(|f| json!({ "path": f.path, "name": f.name, "known": known.contains(&f.path) }))
            .collect::<Vec<_>>())
    }

    fn clone_defaults(&self) -> Value {
        let last = self.store.load().last_clone_dir.filter(|d| Path::new(d).is_dir());
        let apps = self.home.join("apps");
        let parent = last.unwrap_or_else(|| {
            if apps.is_dir() { apps } else { self.home.clone() }.display().to_string()
        });
        json!({ "parent": parent })
    }

    fn clone(&self, params: &Value) -> Result<Value> {
        let url = str_param(params, "url")?;
        let parent = PathBuf::from(str_param(params, "parent")?);
        let name = opt_str(params, "name");
        let mut last_emit = std::time::Instant::now() - std::time::Duration::from_secs(1);
        let dest = crate::clone::clone_repo(&url, &parent, name.as_deref(), &mut |line| {
            // git can print hundreds of updates per second: forward ~10 per second
            if last_emit.elapsed() >= std::time::Duration::from_millis(100) {
                last_emit = std::time::Instant::now();
                self.emit_progress("clone", line);
            }
        })?;
        self.emit_progress("clone", "done");
        self.store.set_last_clone_dir(&parent.display().to_string())?;
        let repo = Repo::open(&dest)?;
        let info = repo.info()?;
        self.store.touch_repo(&info.path, &info.name)?;
        Ok(json!(info))
    }

    fn add_repos(&self, params: &Value) -> Result<Value> {
        let mut valid = Vec::new();
        let mut skipped = Vec::new();
        for path in paths_param(params)? {
            match Repo::open(&path) {
                Ok(repo) => valid.push((repo.root().display().to_string(), repo.name())),
                Err(_) => skipped.push(path),
            }
        }
        let added = self.store.add_repos(&valid)?;
        Ok(json!({ "added": added, "skipped": skipped }))
    }

    /// Dispatch `method` with JSON `params`. Errors are returned as
    /// `{code, message, detail?}` payloads by the callers.
    pub fn call(&self, method: &str, params: Value) -> Result<Value> {
        match method {
            "repo.undoState" => {
                let repo = self.repo(&params)?;
                let (undo, redo) = self.history_labels(&repo);
                return Ok(json!({ "undo": undo, "redo": redo }));
            }
            "repo.undo" | "repo.redo" => {
                let repo = self.repo(&params)?;
                let key = repo.root().display().to_string();
                let mut all = self.history.lock().unwrap();
                let h = all.entry(key).or_default();
                let label = if method == "repo.undo" { h.undo(repo.git())? } else { h.redo(repo.git())? };
                return Ok(json!({ "label": label }));
            }
            _ => {}
        }
        if !UNDOABLE.contains(&method) {
            return self.dispatch(method, params);
        }
        let repo = self.repo(&params)?;
        let before = Before::take(&repo, method, &params);
        let result = self.dispatch(method, params.clone())?;
        if let Some(entry) = before.entry(&repo, method, &params, &result) {
            let key = repo.root().display().to_string();
            self.history.lock().unwrap().entry(key).or_default().record(entry);
        }
        Ok(result)
    }

    fn history_labels(&self, repo: &Repo) -> (Option<String>, Option<String>) {
        let key = repo.root().display().to_string();
        self.history.lock().unwrap().get(&key).map(|h| h.labels()).unwrap_or((None, None))
    }

    fn dispatch(&self, method: &str, params: Value) -> Result<Value> {
        if method.starts_with("forge.") {
            return self.forge_call(method, &params);
        }
        match method {
            "app.info" => Ok(json!({ "name": crate::APP_NAME, "version": crate::APP_VERSION })),
            "app.recentRepos" => Ok(json!(self.store.load().recent)),
            "app.initialRepo" => self.initial_repo(),
            "app.forgetRepo" => {
                self.store.forget_repo(&str_param(&params, "path")?)?;
                Ok(json!({}))
            }
            "app.cloneDefaults" => Ok(self.clone_defaults()),
            "term.open" => {
                let cwd = PathBuf::from(str_param(&params, "cwd")?);
                let (cols, rows) = (num_param(&params, "cols").unwrap_or(80), num_param(&params, "rows").unwrap_or(24));
                Ok(json!(self.terminals.open(&cwd, cols as u16, rows as u16, None)?))
            }
            "term.write" => {
                self.terminals.write(num_param(&params, "id")? as u32, &str_param(&params, "data")?)?;
                Ok(json!({}))
            }
            "term.resize" => {
                let id = num_param(&params, "id")? as u32;
                self.terminals.resize(id, num_param(&params, "cols")? as u16, num_param(&params, "rows")? as u16)?;
                Ok(json!({}))
            }
            "term.close" => {
                self.terminals.close(num_param(&params, "id")? as u32);
                Ok(json!({}))
            }
            "app.scanRepos" => {
                let root = PathBuf::from(str_param(&params, "root")?);
                if !root.is_dir() {
                    return Err(Error::InvalidParams(format!("not a folder: {}", root.display())));
                }
                let depth = params.get("depth").and_then(Value::as_u64).unwrap_or(4).min(8) as usize;
                Ok(self.mark_known(crate::discover::scan(&root, depth)))
            }
            "app.gitkrakenRepos" => Ok(match crate::discover::gitkraken_repos(&self.home) {
                Some(found) => json!({ "found": true, "repos": self.mark_known(found) }),
                None => json!({ "found": false, "repos": [] }),
            }),
            "app.addRepos" => self.add_repos(&params),
            "repo.clone" => self.clone(&params),
            "repo.open" => {
                let repo = Repo::open(str_param(&params, "path")?)?;
                let info = repo.info()?;
                self.store.touch_repo(&info.path, &info.name)?;
                Ok(json!(info))
            }
            "repo.close" => {
                let path = str_param(&params, "repo")?;
                self.graphs.lock().unwrap().remove(&path);
                self.store.clear_last()?;
                Ok(json!({}))
            }
            "repo.graph" => self.graph(&params),
            "repo.graphFind" => self.graph_find(&params),
            "repo.graphCount" => Ok(json!({ "count": self.repo(&params)?.graph_count()? })),
            "repo.refs" => Ok(json!(self.repo(&params)?.refs()?)),
            "repo.status" => Ok(json!(self.repo(&params)?.status()?)),
            "repo.commit" => Ok(json!(self.repo(&params)?.commit_detail(&str_param(&params, "sha")?)?)),
            "repo.diff" => {
                let repo = self.repo(&params)?;
                let kind = match str_param(&params, "kind")?.as_str() {
                    "unstaged" => DiffKind::Unstaged,
                    "staged" => DiffKind::Staged,
                    "commit" => DiffKind::Commit,
                    other => return Err(Error::InvalidParams(format!("unknown diff kind {other}"))),
                };
                let untracked = opt_str(&params, "status").as_deref() == Some("?");
                Ok(json!(repo.diff(
                    &str_param(&params, "path")?,
                    opt_str(&params, "oldPath").as_deref(),
                    kind,
                    opt_str(&params, "sha").as_deref(),
                    untracked,
                )?))
            }
            "repo.stage" => {
                self.repo(&params)?.stage(&paths_param(&params)?)?;
                Ok(json!({}))
            }
            "repo.unstage" => {
                self.repo(&params)?.unstage(&paths_param(&params)?)?;
                Ok(json!({}))
            }
            "repo.stageAll" => {
                self.repo(&params)?.stage_all()?;
                Ok(json!({}))
            }
            "repo.unstageAll" => {
                self.repo(&params)?.unstage_all()?;
                Ok(json!({}))
            }
            "repo.commitCreate" => {
                let amend = params.get("amend").and_then(Value::as_bool).unwrap_or(false);
                let sha = self.repo(&params)?.commit(&str_param(&params, "message")?, amend)?;
                Ok(json!({ "sha": sha }))
            }
            "repo.checkout" => {
                self.repo(&params)?.checkout(&str_param(&params, "ref")?)?;
                Ok(json!({}))
            }
            "repo.branchCreate" => {
                let checkout = params.get("checkout").and_then(Value::as_bool).unwrap_or(true);
                self.repo(&params)?.branch_create(
                    &str_param(&params, "name")?,
                    opt_str(&params, "from").as_deref(),
                    checkout,
                )?;
                Ok(json!({}))
            }
            "repo.fetch" => {
                self.repo(&params)?.fetch()?;
                Ok(json!({}))
            }
            "repo.pull" => {
                let mode = match opt_str(&params, "mode").as_deref() {
                    None | Some("ff-only") => crate::repo::PullMode::FastForwardOnly,
                    Some("merge") => crate::repo::PullMode::Merge,
                    Some("rebase") => crate::repo::PullMode::Rebase,
                    Some(other) => return Err(Error::InvalidParams(format!("unknown pull mode {other}"))),
                };
                Ok(json!(self.repo(&params)?.pull(mode)?))
            }
            "repo.cherryPick" => {
                self.repo(&params)?.cherry_pick(&str_param(&params, "sha")?)?;
                Ok(json!({}))
            }
            "repo.revert" => {
                self.repo(&params)?.revert(&str_param(&params, "sha")?)?;
                Ok(json!({}))
            }
            "repo.reset" => {
                self.repo(&params)?.reset(&str_param(&params, "sha")?, &str_param(&params, "mode")?)?;
                Ok(json!({}))
            }
            "repo.merge" => {
                self.repo(&params)?.merge(&str_param(&params, "ref")?)?;
                Ok(json!({}))
            }
            "repo.rebase" => {
                self.repo(&params)?.rebase(&str_param(&params, "onto")?)?;
                Ok(json!({}))
            }
            "repo.tagCreate" => {
                self.repo(&params)?.tag_create(
                    &str_param(&params, "name")?,
                    &str_param(&params, "sha")?,
                    opt_str(&params, "message").as_deref(),
                )?;
                Ok(json!({}))
            }
            "repo.tagDelete" => {
                self.repo(&params)?.tag_delete(&str_param(&params, "name")?)?;
                Ok(json!({}))
            }
            "repo.tagPush" => {
                self.repo(&params)?.tag_push(&str_param(&params, "name")?)?;
                Ok(json!({}))
            }
            "repo.branchDelete" => {
                let force = params.get("force").and_then(Value::as_bool).unwrap_or(false);
                self.repo(&params)?.branch_delete(&str_param(&params, "name")?, force)?;
                Ok(json!({}))
            }
            "repo.branchDeleteRemote" => {
                self.repo(&params)?.branch_delete_remote(&str_param(&params, "name")?)?;
                Ok(json!({}))
            }
            "repo.branchRename" => {
                self.repo(&params)?.branch_rename(&str_param(&params, "from")?, &str_param(&params, "to")?)?;
                Ok(json!({}))
            }
            "repo.worktreeAdd" => {
                self.repo(&params)?.worktree_add(
                    &str_param(&params, "path")?,
                    &str_param(&params, "sha")?,
                    opt_str(&params, "branch").as_deref(),
                )?;
                Ok(json!({}))
            }
            "repo.formatPatch" => {
                let path = PathBuf::from(str_param(&params, "path")?);
                self.repo(&params)?.format_patch(&str_param(&params, "sha")?, &path)?;
                Ok(json!({ "path": path.display().to_string() }))
            }
            "repo.stashPush" => {
                self.repo(&params)?.stash_push(opt_str(&params, "message").as_deref())?;
                Ok(json!({}))
            }
            "repo.stash" => {
                self.repo(&params)?.stash_op(&str_param(&params, "op")?, opt_str(&params, "selector").as_deref())?;
                Ok(json!({}))
            }
            "repo.operation" => {
                let restored = self.repo(&params)?.operation_step(&str_param(&params, "action")?)?;
                let back = restored.clone().unwrap_or_default();
                Ok(json!({ "restored": restored.is_some(), "conflicts": back.conflicts, "overlaps": back.overlaps }))
            }
            "repo.discardAll" => Ok(json!({ "sha": self.repo(&params)?.discard_all()? })),
            "repo.patchLines" => {
                let hunk = params.get("hunk").and_then(Value::as_u64)
                    .ok_or_else(|| Error::InvalidParams("missing number param `hunk`".into()))? as usize;
                let lines: Option<Vec<usize>> = params.get("lines").and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_u64).map(|n| n as usize).collect());
                self.repo(&params)?.patch_lines(&str_param(&params, "path")?, &str_param(&params, "action")?, hunk, lines.as_deref())?;
                Ok(json!({}))
            }
            "repo.fileHistory" => {
                let limit = params.get("limit").and_then(Value::as_u64).unwrap_or(300) as usize;
                Ok(json!(self.repo(&params)?.file_history(&str_param(&params, "path")?, limit)?))
            }
            "repo.blame" => Ok(json!(self.repo(&params)?.blame(&str_param(&params, "path")?, opt_str(&params, "sha").as_deref())?)),
            "repo.rebaseTodo" => Ok(json!(self.repo(&params)?.rebase_todo(&str_param(&params, "base")?)?)),
            "repo.rebaseInteractive" => {
                let steps: Vec<crate::model::RebaseStep> = serde_json::from_value(
                    params.get("steps").cloned().ok_or_else(|| Error::InvalidParams("missing `steps`".into()))?,
                )
                .map_err(|e| Error::InvalidParams(format!("bad steps: {e}")))?;
                self.repo(&params)?.rebase_interactive(&str_param(&params, "base")?, &steps)?;
                Ok(json!({}))
            }
            "repo.conflictFile" => Ok(json!(self.repo(&params)?.conflict_file(&str_param(&params, "path")?)?)),
            "repo.resolveFile" => {
                self.repo(&params)?.resolve_file(&str_param(&params, "path")?, &str_param(&params, "content")?)?;
                Ok(json!({}))
            }
            "repo.resolveSide" => {
                self.repo(&params)?.resolve_side(&str_param(&params, "path")?, &str_param(&params, "side")?)?;
                Ok(json!({}))
            }
            "repo.discard" => {
                self.repo(&params)?.discard(&paths_param(&params)?)?;
                Ok(json!({}))
            }
            "repo.push" => {
                self.repo(&params)?.push()?;
                Ok(json!({}))
            }
            other => Err(Error::UnknownMethod(other.to_string())),
        }
    }

    /// Same as [`Core::call`] but always returns JSON: `{ok: value}` or `{error: payload}`.
    pub fn call_json(&self, method: &str, params: Value) -> Value {
        match self.call(method, params) {
            Ok(v) => json!({ "ok": v }),
            Err(e) => json!({ "error": e.to_payload() }),
        }
    }

    fn repo(&self, params: &Value) -> Result<Repo> {
        Repo::open(str_param(params, "repo")?)
    }

    /// Repo to show at launch: the command-line argument (`fromArgs: true`, it wins
    /// over saved tabs) or else the last repo opened.
    fn initial_repo(&self) -> Result<Value> {
        let from_args = self.initial_repo.is_some();
        let candidate = self
            .initial_repo
            .as_ref()
            .map(|p| p.display().to_string())
            .or_else(|| self.store.load().last_repo);
        let valid = candidate.filter(|p| Repo::open(p).is_ok());
        Ok(json!({ "path": valid, "fromArgs": from_args }))
    }

    fn graph(&self, params: &Value) -> Result<Value> {
        let repo = self.repo(params)?;
        let key = repo.root().display().to_string();
        let skip = params.get("skip").and_then(Value::as_u64).unwrap_or(0) as usize;
        let limit = (params.get("limit").and_then(Value::as_u64).unwrap_or(200) as usize).clamp(1, MAX_PAGE);
        let reset = params.get("reset").and_then(Value::as_bool).unwrap_or(false);

        let mut graphs = self.graphs.lock().unwrap();
        if reset || !graphs.contains_key(&key) {
            graphs.insert(key.clone(), GraphSession::new(&repo)?);
        }
        let session = graphs.get_mut(&key).expect("session exists");
        session.load_until(&repo, skip + limit, limit)?;

        let total = session.rows.len();
        let start = skip.min(total);
        let end = (skip + limit).min(total);
        Ok(json!({
            "rows": &session.rows[start..end],
            "loaded": total,
            "hasMore": !session.exhausted || end < total,
            "exhausted": session.exhausted,
        }))
    }
}

impl Core {
    /// Row index of `sha` in the current graph session, loading more history if
    /// needed (bounded by `MAX_FIND_ROWS`).
    fn graph_find(&self, params: &Value) -> Result<Value> {
        let repo = self.repo(params)?;
        let sha = str_param(params, "sha")?;
        let key = repo.root().display().to_string();
        let mut graphs = self.graphs.lock().unwrap();
        if !graphs.contains_key(&key) {
            graphs.insert(key.clone(), GraphSession::new(&repo)?);
        }
        let session = graphs.get_mut(&key).expect("session exists");
        let mut searched = 0;
        loop {
            if let Some(i) = session.rows[searched..].iter().position(|r| r.sha == sha) {
                return Ok(json!({ "index": searched + i, "loaded": session.rows.len() }));
            }
            searched = session.rows.len();
            if session.exhausted || searched >= MAX_FIND_ROWS {
                return Ok(json!({ "index": null, "loaded": searched }));
            }
            session.load_until(&repo, searched + 5_000, 5_000)?;
        }
    }
}

impl GraphSession {
    fn new(repo: &Repo) -> Result<Self> {
        let has_head = repo.head()?.sha.is_some();
        let refs = repo.ref_labels()?;
        // Nothing to log in a repository without any commit.
        let stream = if has_head || !refs.is_empty() {
            Some(repo.log_stream(has_head)?)
        } else {
            None
        };
        Ok(Self {
            layout: LaneLayout::new(),
            rows: Vec::new(),
            labels: refs,
            exhausted: stream.is_none(),
            stream,
        })
    }

    fn load_until(&mut self, _repo: &Repo, wanted: usize, limit: usize) -> Result<()> {
        while !self.exhausted && self.rows.len() < wanted {
            let chunk = LOG_CHUNK.max(limit).max(wanted - self.rows.len());
            let Some(stream) = self.stream.as_mut() else {
                self.exhausted = true;
                break;
            };
            let commits = stream.next_batch(chunk)?;
            if commits.len() < chunk || stream.is_done() {
                self.exhausted = true;
                self.stream = None; // git has exited; free the pipe
            }
            for c in commits {
                let layout = self.layout.push(&c.sha, &c.parents);
                let refs = self.labels.get(&c.sha).cloned().unwrap_or_default();
                self.rows.push(GraphRow {
                    short: c.sha.chars().take(7).collect(),
                    sha: c.sha,
                    parents: c.parents,
                    subject: c.subject,
                    author: c.author,
                    email: c.email,
                    time: c.time,
                    refs,
                    lane: layout.lane,
                    color: layout.color,
                    segments: layout.segments,
                    width: layout.width,
                });
            }
        }
        Ok(())
    }
}

/// Methods that record an undo entry when they succeed.
const UNDOABLE: &[&str] = &[
    "repo.commitCreate", "repo.cherryPick", "repo.revert", "repo.reset", "repo.merge", "repo.rebase",
    "repo.rebaseInteractive", "repo.pull", "repo.checkout", "repo.branchCreate", "repo.branchDelete",
    "repo.branchRename", "repo.tagCreate", "repo.tagDelete", "repo.stashPush", "repo.stash", "forge.checkoutPr", "repo.discardAll",
];

/// State captured before an undoable operation.
struct Before {
    head: Option<String>,
    head_ref: Option<crate::undo::HeadRef>,
    /// branch sha / tag object / stash (sha, message) about to be deleted
    target: Option<(String, String)>,
}

fn short(sha: &str) -> String {
    sha.chars().take(7).collect()
}

impl Before {
    fn take(repo: &Repo, method: &str, params: &Value) -> Self {
        use crate::undo::{head_ref, rev};
        let git = repo.git();
        let name = opt_str(params, "name").unwrap_or_default();
        let target = match method {
            "repo.branchDelete" => rev(git, &format!("refs/heads/{name}")).map(|s| (s, String::new())),
            "repo.tagDelete" => rev(git, &format!("refs/tags/{name}")).map(|s| (s, String::new())),
            "repo.stash" if opt_str(params, "op").as_deref() == Some("drop") => {
                let sel = opt_str(params, "selector").unwrap_or_else(|| "stash@{0}".into());
                let msg = git
                    .text(&["log", "-g", "-1", "--format=%gs", &sel, "--"])
                    .ok()
                    .map(|m| m.trim().to_string())
                    .unwrap_or_default();
                rev(git, &sel).map(|s| (s, msg))
            }
            _ => None,
        };
        Self { head: rev(git, "HEAD"), head_ref: head_ref(git), target }
    }

    fn entry(self, repo: &Repo, method: &str, params: &Value, result: &Value) -> Option<crate::undo::Entry> {
        use crate::undo::{head_ref, rev, Action, Entry};
        let git = repo.git();
        let after = rev(git, "HEAD");
        let moved = |label: String, soft: bool| -> Option<Entry> {
            let (b, a) = (self.head.clone()?, after.clone()?);
            (b != a).then(|| Entry { label, action: Action::HeadMove { before: b, after: a, soft } })
        };
        let s = |k: &str| opt_str(params, k).unwrap_or_default();
        match method {
            "repo.commitCreate" => {
                let subject = s("message").lines().next().unwrap_or("").to_string();
                moved(format!("commit “{subject}”"), true)
            }
            "repo.cherryPick" => moved(format!("cherry-pick of {}", short(&s("sha"))), false),
            "repo.revert" => moved(format!("revert of {}", short(&s("sha"))), false),
            "repo.reset" => moved(format!("reset ({}) to {}", s("mode"), short(&s("sha"))), false),
            "repo.merge" => moved(format!("merge of {}", s("ref")), false),
            "repo.rebase" => moved(format!("rebase onto {}", s("onto")), false),
            "repo.rebaseInteractive" => moved("interactive rebase".into(), false),
            "repo.pull" => moved("pull".into(), false),
            "repo.checkout" => {
                let (b, a) = (self.head_ref?, head_ref(git)?);
                (b != a).then(|| Entry { label: format!("checkout of {}", s("ref")), action: Action::Checkout { before: b, after: a } })
            }
            "forge.checkoutPr" => {
                let (b, a) = (self.head_ref?, head_ref(git)?);
                let n = params.get("number").and_then(Value::as_u64).unwrap_or(0);
                (b != a).then(|| Entry { label: format!("checkout of PR #{n}"), action: Action::Checkout { before: b, after: a } })
            }
            "repo.branchCreate" => {
                let name = s("name").trim().to_string();
                let sha = rev(git, &format!("refs/heads/{name}"))?;
                let checkout = params.get("checkout").and_then(Value::as_bool).unwrap_or(true);
                Some(Entry {
                    label: format!("create branch {name}"),
                    action: Action::BranchCreated { name, sha, checked_out_from: if checkout { self.head_ref } else { None } },
                })
            }
            "repo.branchDelete" => {
                let (sha, _) = self.target?;
                Some(Entry { label: format!("delete branch {}", s("name")), action: Action::BranchDeleted { name: s("name"), sha } })
            }
            "repo.branchRename" => Some(Entry {
                label: format!("rename {} → {}", s("from"), s("to").trim()),
                action: Action::BranchRenamed { from: s("from"), to: s("to").trim().to_string() },
            }),
            "repo.tagCreate" => {
                let name = s("name").trim().to_string();
                let object = rev(git, &format!("refs/tags/{name}"))?;
                Some(Entry { label: format!("create tag {name}"), action: Action::TagCreated { name, object } })
            }
            "repo.tagDelete" => {
                let (object, _) = self.target?;
                Some(Entry { label: format!("delete tag {}", s("name")), action: Action::TagDeleted { name: s("name"), object } })
            }
            "repo.stashPush" => {
                let sha = rev(git, "refs/stash")?;
                let message = opt_str(params, "message").filter(|m| !m.trim().is_empty());
                Some(Entry { label: "stash".into(), action: Action::StashPushed { sha, message } })
            }
            "repo.discardAll" => Some(Entry {
                label: "discard all changes".into(),
                action: Action::Discarded { sha: result.get("sha")?.as_str()?.to_string() },
            }),
            "repo.stash" if s("op") == "drop" => {
                let (sha, message) = self.target?;
                Some(Entry { label: "drop stash".into(), action: Action::StashDropped { sha, message } })
            }
            _ => None,
        }
    }
}

fn str_param(params: &Value, key: &str) -> Result<String> {
    params
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| Error::InvalidParams(format!("missing string param `{key}`")))
}

fn num_param(params: &Value, key: &str) -> Result<u64> {
    params
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| Error::InvalidParams(format!("missing number param `{key}`")))
}

fn opt_str(params: &Value, key: &str) -> Option<String> {
    params.get(key).and_then(Value::as_str).map(str::to_string)
}

fn paths_param(params: &Value) -> Result<Vec<String>> {
    params
        .get("paths")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .ok_or_else(|| Error::InvalidParams("missing array param `paths`".into()))
}
