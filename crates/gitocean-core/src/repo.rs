//! High-level repository operations on top of the `git` CLI.

use crate::error::{Error, Result};
use crate::git::{parse, Git};
use crate::model::*;
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout};

/// Marker (in .git) holding the stash commit of changes a pull put aside.
const AUTOSTASH_MARKER: &str = "GITOCEAN_AUTOSTASH";
pub const AUTOSTASH_MESSAGE: &str = "GitOcean: local changes put aside for a pull";

/// What happened to the local changes around a pull.
#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Restore {
    /// There were local changes and they were stashed before pulling.
    pub stashed: bool,
    /// Re-applying them conflicted with what was pulled: resolve these files (the stash
    /// entry is kept as a backup).
    pub conflicts: Vec<String>,
    /// Untracked files of yours that the pull also added: your version now shows as a
    /// change over theirs.
    pub overlaps: Vec<String>,
}

/// Changes a pull had put aside, re-applied.
#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reapplied {
    pub conflicts: Vec<String>,
    pub overlaps: Vec<String>,
}

/// Diffs larger than this are cut (the UI offers to open them elsewhere).
pub const MAX_DIFF_LINES: usize = 3000;

#[derive(Debug, Clone)]
pub struct Repo {
    git: Git,
    root: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullMode {
    /// Only move the branch forward; fail if it diverged (the default button).
    FastForwardOnly,
    /// Merge the upstream into the branch (fast-forward when possible).
    Merge,
    /// Replay local commits on top of the upstream.
    Rebase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    Unstaged,
    Staged,
    Commit,
}

impl Repo {
    /// Open the repository containing `path` (any directory inside the worktree).
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if !path.is_dir() {
            return Err(Error::NotARepo(path.display().to_string()));
        }
        let probe = Git::new(path);
        let out = probe
            .text(&["rev-parse", "--show-toplevel"])
            .map_err(|_| Error::NotARepo(path.display().to_string()))?;
        let root = PathBuf::from(out.trim());
        if root.as_os_str().is_empty() {
            return Err(Error::NotARepo(path.display().to_string()));
        }
        Ok(Self {
            git: Git::new(&root),
            root,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn git(&self) -> &Git {
        &self.git
    }

    pub fn name(&self) -> String {
        self.root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.root.display().to_string())
    }

    pub fn info(&self) -> Result<RepoInfo> {
        Ok(RepoInfo {
            path: self.root.display().to_string(),
            name: self.name(),
            head: self.head()?,
        })
    }

    pub fn head(&self) -> Result<Head> {
        let sha = self
            .git
            .exec(&["rev-parse", "-q", "--verify", "HEAD"], None)?;
        let sha = (sha.code == Some(0))
            .then(|| String::from_utf8_lossy(&sha.stdout).trim().to_string())
            .filter(|s| !s.is_empty());
        let branch = self.git.exec(&["symbolic-ref", "-q", "--short", "HEAD"], None)?;
        let branch = (branch.code == Some(0))
            .then(|| String::from_utf8_lossy(&branch.stdout).trim().to_string())
            .filter(|s| !s.is_empty());
        Ok(Head {
            detached: branch.is_none() && sha.is_some(),
            branch,
            sha,
        })
    }

    pub fn refs(&self) -> Result<Refs> {
        let text = self.git.text(&[
            "for-each-ref",
            parse::REF_FORMAT,
            "refs/heads",
            "refs/remotes",
            "refs/tags",
        ])?;
        let parsed = parse::parse_refs(&text);
        let stashes = match self.git.exec(&["stash", "list", parse::STASH_FORMAT], None)? {
            out if out.code == Some(0) => parse::parse_stashes(&String::from_utf8_lossy(&out.stdout)),
            _ => Vec::new(),
        };
        Ok(Refs {
            head: self.head()?,
            local: parsed.local,
            remote: parsed.remote,
            tags: parsed.tags,
            stashes,
        })
    }

    /// Labels to draw next to graph nodes, keyed by commit sha.
    pub fn ref_labels(&self) -> Result<HashMap<String, Vec<RefLabel>>> {
        let refs = self.refs()?;
        let mut map: HashMap<String, Vec<RefLabel>> = HashMap::new();
        if refs.head.detached {
            if let Some(sha) = &refs.head.sha {
                map.entry(sha.clone()).or_default().push(RefLabel {
                    name: "HEAD".into(),
                    kind: RefKind::Head,
                });
            }
        }
        for b in &refs.local {
            map.entry(b.sha.clone()).or_default().push(RefLabel {
                name: b.name.clone(),
                kind: if b.is_head { RefKind::Head } else { RefKind::Local },
            });
        }
        for b in &refs.remote {
            map.entry(b.sha.clone()).or_default().push(RefLabel {
                name: b.name.clone(),
                kind: RefKind::Remote,
            });
        }
        for t in &refs.tags {
            map.entry(t.sha.clone()).or_default().push(RefLabel {
                name: t.name.clone(),
                kind: RefKind::Tag,
            });
        }
        Ok(map)
    }

    /// One page of history in graph order (date order, children before parents).
    pub fn log_page(&self, skip: usize, limit: usize, include_head: bool) -> Result<Vec<Commit>> {
        let skip = format!("--skip={skip}");
        let limit = format!("-n{limit}");
        let mut args = vec![
            "log",
            "--date-order",
            parse::LOG_FORMAT,
            &skip,
            &limit,
            "--branches",
            "--remotes",
            "--tags",
        ];
        if include_head {
            args.push("HEAD");
        }
        args.push("--");
        Ok(parse::parse_log(&self.git.text(&args)?))
    }

    /// Whole history in graph order as one streaming `git log`: each commit is
    /// produced once, so reading N commits costs O(N) instead of the O(N²) of
    /// `--skip` paging.
    pub fn log_stream(&self, include_head: bool) -> Result<LogStream> {
        let mut args = vec![
            "log",
            "--date-order",
            parse::LOG_FORMAT,
            "--branches",
            "--remotes",
            "--tags",
        ];
        if include_head {
            args.push("HEAD");
        }
        args.push("--");
        let mut child = self.git.spawn(&args)?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| Error::Internal("git log has no stdout".into()))?;
        Ok(LogStream {
            child,
            reader: BufReader::with_capacity(64 * 1024, stdout),
            done: false,
        })
    }

    /// Number of commits the graph will show (same revision set as `log_stream`).
    pub fn graph_count(&self) -> Result<usize> {
        let has_head = self.head()?.sha.is_some();
        let mut args = vec!["rev-list", "--count", "--branches", "--remotes", "--tags"];
        if has_head {
            args.push("HEAD");
        }
        args.push("--");
        let out = self.git.exec(&args, None)?;
        if out.code != Some(0) {
            return Ok(0); // e.g. no commits at all
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().parse().unwrap_or(0))
    }

    pub fn status(&self) -> Result<Status> {
        let raw = self.git.run(&[
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--untracked-files=all",
        ])?;
        let mut status = parse::parse_status_v2(&raw);
        status.operation = self.operation()?.map(str::to_string);
        Ok(status)
    }

    pub fn commit_detail(&self, sha: &str) -> Result<CommitDetail> {
        validate_rev(sha)?;
        let text = self.git.text(&["show", "-s", parse::SHOW_FORMAT, sha, "--"])?;
        let mut detail = parse::parse_commit_detail(&text)
            .ok_or_else(|| Error::Internal(format!("could not parse commit {sha}")))?;
        let files = self.git.run(&[
            "show",
            "--format=",
            "--name-status",
            "-z",
            "-M",
            "--diff-merges=first-parent",
            sha,
            "--",
        ])?;
        detail.files = parse::parse_name_status_z(&files);
        Ok(detail)
    }

    pub fn diff(
        &self,
        path: &str,
        old_path: Option<&str>,
        kind: DiffKind,
        sha: Option<&str>,
        untracked: bool,
    ) -> Result<FileDiff> {
        validate_path(path)?;
        let mut paths = vec![path];
        if let Some(old) = old_path.filter(|o| *o != path) {
            validate_path(old)?;
            paths.push(old);
        }
        let text = match kind {
            DiffKind::Unstaged if untracked => {
                // `--no-index` exits with 1 when the files differ.
                let out = self.git.exec(
                    &["diff", "--no-index", "--no-color", "--no-ext-diff", "--", "/dev/null", path],
                    None,
                )?;
                if !matches!(out.code, Some(0) | Some(1)) {
                    return Err(crate::git::git_error(&["diff"], out));
                }
                String::from_utf8_lossy(&out.stdout).into_owned()
            }
            DiffKind::Unstaged | DiffKind::Staged => {
                let mut args = vec!["diff", "--no-color", "--no-ext-diff", "-M"];
                if kind == DiffKind::Staged {
                    args.push("--cached");
                }
                args.push("--");
                args.extend(&paths);
                self.git.text(&args)?
            }
            DiffKind::Commit => {
                let sha = sha.ok_or_else(|| Error::InvalidParams("sha is required".into()))?;
                validate_rev(sha)?;
                let mut args = vec![
                    "show",
                    "--format=",
                    "--no-color",
                    "--no-ext-diff",
                    "-M",
                    "--diff-merges=first-parent",
                    sha,
                    "--",
                ];
                args.extend(&paths);
                self.git.text(&args)?
            }
        };
        Ok(parse::parse_diff(&text, path, MAX_DIFF_LINES))
    }

    pub fn stage(&self, paths: &[String]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut args = vec!["add", "-A", "--"];
        for p in paths {
            validate_path(p)?;
            args.push(p);
        }
        self.git.run(&args).map(drop)
    }

    pub fn unstage(&self, paths: &[String]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        for p in paths {
            validate_path(p)?;
        }
        let has_head = self.head()?.sha.is_some();
        let mut args: Vec<&str> = if has_head {
            vec!["restore", "--staged", "--"]
        } else {
            vec!["rm", "--cached", "-r", "-q", "--ignore-unmatch", "--"]
        };
        args.extend(paths.iter().map(String::as_str));
        self.git.run(&args).map(drop)
    }

    pub fn stage_all(&self) -> Result<()> {
        self.git.run(&["add", "-A"]).map(drop)
    }

    pub fn unstage_all(&self) -> Result<()> {
        if self.head()?.sha.is_some() {
            self.git.run(&["reset", "-q"]).map(drop)
        } else {
            self.git.run(&["rm", "--cached", "-r", "-q", "--ignore-unmatch", "."]).map(drop)
        }
    }

    pub fn commit(&self, message: &str, amend: bool) -> Result<String> {
        if message.trim().is_empty() {
            return Err(Error::InvalidParams("the commit message is empty".into()));
        }
        let mut args = vec!["commit", "-F", "-"];
        if amend {
            args.push("--amend");
        }
        self.git.run_input(&args, Some(message.as_bytes()))?;
        Ok(self.git.text(&["rev-parse", "HEAD"])?.trim().to_string())
    }

    fn ref_exists(&self, full: &str) -> Result<bool> {
        Ok(self
            .git
            .exec(&["show-ref", "--verify", "--quiet", full], None)?
            .code
            == Some(0))
    }

    /// Check out a local branch, a remote branch (creating a tracking branch) or
    /// any other revision (detached).
    pub fn checkout(&self, target: &str) -> Result<()> {
        validate_rev(target)?;
        if self.ref_exists(&format!("refs/heads/{target}"))? {
            return self.git.run(&["switch", target]).map(drop);
        }
        if self.ref_exists(&format!("refs/remotes/{target}"))? {
            let local = target.split_once('/').map(|(_, b)| b).unwrap_or(target);
            if self.ref_exists(&format!("refs/heads/{local}"))? {
                return self.git.run(&["switch", local]).map(drop);
            }
            return self
                .git
                .run(&["switch", "-c", local, "--track", target])
                .map(drop);
        }
        self.git.run(&["switch", "--detach", target]).map(drop)
    }

    pub fn branch_create(&self, name: &str, from: Option<&str>, checkout: bool) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::InvalidParams("the branch name is empty".into()));
        }
        let ok = self
            .git
            .exec(&["check-ref-format", "--branch", name], None)?
            .code
            == Some(0);
        if !ok {
            return Err(Error::InvalidParams(format!("invalid branch name: {name}")));
        }
        if let Some(f) = from {
            validate_rev(f)?;
        }
        let mut args = if checkout {
            vec!["switch", "-c", name]
        } else {
            vec!["branch", name]
        };
        if let Some(f) = from {
            args.push(f);
        }
        self.git.run(&args).map(drop)
    }

    pub fn fetch(&self) -> Result<()> {
        self.git.run(&["fetch", "--all", "--prune"]).map(drop)
    }

    /// Raw single-file diff with fixed `a/` `b/` prefixes (so `git apply -p1` always
    /// works, whatever the user's diff.noprefix / mnemonicPrefix settings).
    fn raw_diff(&self, path: &str, cached: bool) -> Result<String> {
        let mut args = vec!["diff", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/"];
        if cached {
            args.push("--cached");
        }
        args.extend(["--", path]);
        self.git.text(&args)
    }

    /// Stage, unstage or discard one hunk — or some lines of it — of `path`.
    /// `hunk`/`lines` index the diff the UI shows for that file and side.
    pub fn patch_lines(&self, path: &str, action: &str, hunk: usize, lines: Option<&[usize]>) -> Result<()> {
        use crate::patch::{partial, Apply};
        validate_path(path)?;
        let (cached_diff, apply, apply_args): (bool, Apply, &[&str]) = match action {
            "stage" => (false, Apply::Forward, &["apply", "--cached", "--recount", "--whitespace=nowarn", "-"]),
            "unstage" => (true, Apply::Reverse, &["apply", "--cached", "-R", "--recount", "--whitespace=nowarn", "-"]),
            "discard" => (false, Apply::Reverse, &["apply", "-R", "--recount", "--whitespace=nowarn", "-"]),
            other => return Err(Error::InvalidParams(format!("unknown action {other}"))),
        };
        if action == "stage" {
            // untracked file: record an empty "intent to add" so it shows up in `git diff`
            let untracked = self.status()?.unstaged.iter().any(|f| f.status == "?" && f.path == path);
            if untracked {
                self.git.run(&["add", "--intent-to-add", "--", path])?;
            }
        }
        let diff = self.raw_diff(path, cached_diff)?;
        let patch = partial(&diff, hunk, lines, apply)
            .ok_or_else(|| Error::InvalidParams("nothing to apply: select changed lines of an existing hunk".into()))?;
        self.git.run_input(apply_args, Some(patch.as_bytes())).map(drop)
    }

    /// Commits that touched `path`, newest first, following renames.
    pub fn file_history(&self, path: &str, limit: usize) -> Result<Vec<FileCommit>> {
        validate_path(path)?;
        let n = format!("-n{}", limit.clamp(1, 5000));
        let text = self.git.text(&[
            "log",
            "--follow",
            "--format=%x1e%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%s",
            "--name-status",
            "-M",
            &n,
            "--",
            path,
        ])?;
        Ok(parse::parse_file_history(&text))
    }

    /// `git blame` of `path` at `rev` (working copy when `None`).
    pub fn blame(&self, path: &str, rev: Option<&str>) -> Result<Blame> {
        validate_path(path)?;
        let mut args = vec!["blame", "--porcelain"];
        if let Some(r) = rev {
            validate_rev(r)?;
            args.push(r);
        }
        args.extend(["--", path]);
        let text = self.git.text(&args)?;
        Ok(parse::parse_blame(&text))
    }

    /// Commits after `base` up to HEAD (oldest first), for an interactive rebase.
    pub fn rebase_todo(&self, base: &str) -> Result<Vec<RebaseCommit>> {
        validate_rev(base)?;
        let ancestor = self.git.exec(&["merge-base", "--is-ancestor", base, "HEAD"], None)?.code == Some(0);
        if !ancestor {
            return Err(Error::InvalidParams("that commit is not an ancestor of the current branch".into()));
        }
        let range = format!("{base}..HEAD");
        let merges = self.git.text(&["rev-list", "--merges", &range, "--"])?;
        if !merges.trim().is_empty() {
            return Err(Error::InvalidParams(
                "the range contains merge commits; interactive rebase only works on linear history".into(),
            ));
        }
        let text = self.git.text(&[
            "log", "--reverse", "--format=%H%x1f%an%x1f%ae%x1f%at%x1f%s%x1f%B%x1e", &range, "--",
        ])?;
        let pushed: std::collections::HashSet<String> = match self.git.exec(&["rev-list", "@{upstream}", "--"], None)? {
            out if out.code == Some(0) => String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).collect(),
            _ => Default::default(),
        };
        Ok(text
            .split(parse::RS)
            .map(|r| r.trim_start_matches('\n'))
            .filter(|r| !r.is_empty())
            .filter_map(|r| {
                let f: Vec<&str> = r.splitn(6, parse::FS).collect();
                (f.len() == 6).then(|| RebaseCommit {
                    short: f[0].chars().take(7).collect(),
                    pushed: pushed.contains(f[0]),
                    sha: f[0].to_string(),
                    author: f[1].to_string(),
                    email: f[2].to_string(),
                    time: f[3].trim().parse().unwrap_or(0),
                    subject: f[4].to_string(),
                    message: f[5].trim_end().to_string(),
                })
            })
            .collect())
    }

    /// Run `git rebase -i <base>` with the plan chosen in the UI (new order, actions,
    /// new messages). Local changes are stashed and re-applied (`--autostash`).
    /// Conflicts stop the rebase: the operation banner offers continue / abort.
    pub fn rebase_interactive(&self, base: &str, steps: &[RebaseStep]) -> Result<()> {
        let commits = self.rebase_todo(base)?;
        if steps.len() != commits.len() || !commits.iter().all(|c| steps.iter().any(|s| s.sha == c.sha)) {
            return Err(Error::InvalidParams("the plan must list every commit of the range exactly once".into()));
        }
        let first_kept = steps.iter().find(|s| s.action != "drop");
        if matches!(first_kept.map(|s| s.action.as_str()), Some("squash") | Some("fixup")) {
            return Err(Error::InvalidParams("the first commit cannot be squashed into a previous one".into()));
        }
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("gitocean-rebase-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let mut todo = String::new();
        for (i, s) in steps.iter().enumerate() {
            validate_rev(&s.sha)?;
            let msg = s.message.as_deref().map(str::trim).filter(|m| !m.is_empty());
            match (s.action.as_str(), msg) {
                ("pick", _) => todo.push_str(&format!("pick {}\n", s.sha)),
                ("drop", _) => todo.push_str(&format!("drop {}\n", s.sha)),
                ("fixup", _) => todo.push_str(&format!("fixup {}\n", s.sha)),
                ("reword", None) => todo.push_str(&format!("pick {}\n", s.sha)),
                ("reword", Some(m)) | ("squash", Some(m)) => {
                    let verb = if s.action == "reword" { "pick" } else { "squash" };
                    let file = dir.join(format!("msg-{i}.txt"));
                    std::fs::write(&file, m)?;
                    todo.push_str(&format!("{verb} {}\n", s.sha));
                    todo.push_str(&format!("exec git commit --amend --allow-empty --quiet -F {}\n", shell_quote(&file.display().to_string())));
                }
                ("squash", None) => todo.push_str(&format!("squash {}\n", s.sha)),
                (other, _) => return Err(Error::InvalidParams(format!("unknown rebase action {other}"))),
            }
        }
        let todo_file = dir.join("todo");
        std::fs::write(&todo_file, &todo)?;
        let editor = format!("cp {}", shell_quote(&todo_file.display().to_string()));
        let result = self.git.run_env(
            &["rebase", "-i", "--autostash", base],
            &[("GIT_SEQUENCE_EDITOR", editor.as_str())],
        );
        if self.operation()?.is_none() {
            let _ = std::fs::remove_dir_all(&dir); // keep message files while a rebase is paused
        }
        result.map(drop)
    }

    /// Index stages present for a conflicted path: 1 base, 2 ours, 3 theirs.
    fn conflict_stages(&self, path: &str) -> Result<Vec<u8>> {
        let out = self.git.text(&["ls-files", "-u", "--", path])?;
        Ok(out
            .lines()
            .filter_map(|l| l.split('\t').next()?.split_whitespace().nth(2)?.parse().ok())
            .collect())
    }

    /// The conflicted file split into common and conflicting chunks.
    pub fn conflict_file(&self, path: &str) -> Result<crate::conflict::ConflictFile> {
        validate_path(path)?;
        let stages = self.conflict_stages(path)?;
        if stages.is_empty() {
            return Err(Error::InvalidParams(format!("{path} is not in conflict")));
        }
        let bytes = std::fs::read(self.root.join(path)).unwrap_or_default();
        let text = String::from_utf8(bytes.clone()).ok().filter(|t| !t.contains('\0'));
        let (chunks, ours_label, theirs_label) = match &text {
            Some(t) => crate::conflict::parse(t),
            None => (Vec::new(), String::new(), String::new()),
        };
        Ok(crate::conflict::ConflictFile {
            path: path.to_string(),
            chunks,
            ours_label,
            theirs_label,
            trailing_newline: bytes.last() == Some(&b'\n'),
            binary: text.is_none(),
            has_ours: stages.contains(&2),
            has_theirs: stages.contains(&3),
        })
    }

    /// Save the resolved content of a conflicted file and mark it resolved (stage it).
    pub fn resolve_file(&self, path: &str, content: &str) -> Result<()> {
        validate_path(path)?;
        if self.conflict_stages(path)?.is_empty() {
            return Err(Error::InvalidParams(format!("{path} is not in conflict")));
        }
        std::fs::write(self.root.join(path), content)?;
        self.git.run(&["add", "--", path]).map(drop)
    }

    /// Resolve by keeping one whole side (`ours` or `theirs`). If that side deleted
    /// the file, the resolution is the deletion.
    pub fn resolve_side(&self, path: &str, side: &str) -> Result<()> {
        validate_path(path)?;
        let stage = match side {
            "ours" => 2,
            "theirs" => 3,
            other => return Err(Error::InvalidParams(format!("unknown side {other}"))),
        };
        let stages = self.conflict_stages(path)?;
        if stages.is_empty() {
            return Err(Error::InvalidParams(format!("{path} is not in conflict")));
        }
        if stages.contains(&stage) {
            let flag = if stage == 2 { "--ours" } else { "--theirs" };
            self.git.run(&["checkout", flag, "--", path])?;
            self.git.run(&["add", "--", path]).map(drop)
        } else {
            self.git.run(&["rm", "-q", "--", path]).map(drop)
        }
    }

    fn is_merge_commit(&self, sha: &str) -> Result<bool> {
        let parents = self.git.text(&["rev-list", "--parents", "-n", "1", sha, "--"])?;
        Ok(parents.split_whitespace().count() > 2)
    }

    /// Apply the changes of `sha` on top of HEAD (merge commits: against their first parent).
    pub fn cherry_pick(&self, sha: &str) -> Result<()> {
        validate_rev(sha)?;
        let mut args = vec!["cherry-pick"];
        if self.is_merge_commit(sha)? {
            args.extend(["-m", "1"]);
        }
        args.push(sha);
        self.git.run(&args).map(drop)
    }

    /// Create a commit that undoes `sha`.
    pub fn revert(&self, sha: &str) -> Result<()> {
        validate_rev(sha)?;
        let mut args = vec!["revert", "--no-edit"];
        if self.is_merge_commit(sha)? {
            args.extend(["-m", "1"]);
        }
        args.push(sha);
        self.git.run(&args).map(drop)
    }

    /// Move the current branch to `sha`: soft keeps index and files, mixed keeps
    /// files, hard discards everything (the UI confirms).
    pub fn reset(&self, sha: &str, mode: &str) -> Result<()> {
        validate_rev(sha)?;
        let flag = match mode {
            "soft" => "--soft",
            "mixed" => "--mixed",
            "hard" => "--hard",
            other => return Err(Error::InvalidParams(format!("unknown reset mode {other}"))),
        };
        self.git.run(&["reset", "-q", flag, sha, "--"]).map(drop)
    }

    /// Merge `target` (branch, remote branch, tag or sha) into the current branch.
    pub fn merge(&self, target: &str) -> Result<()> {
        validate_rev(target)?;
        self.git.run(&["merge", "--no-edit", target]).map(drop)
    }

    /// Rebase the current branch onto `onto`.
    pub fn rebase(&self, onto: &str) -> Result<()> {
        validate_rev(onto)?;
        self.git.run(&["rebase", onto]).map(drop)
    }

    fn check_ref_name(&self, full: &str, shown: &str) -> Result<()> {
        let ok = self.git.exec(&["check-ref-format", full], None)?.code == Some(0);
        if ok {
            Ok(())
        } else {
            Err(Error::InvalidParams(format!("invalid name: {shown}")))
        }
    }

    /// Lightweight tag, or annotated when `message` is given.
    pub fn tag_create(&self, name: &str, sha: &str, message: Option<&str>) -> Result<()> {
        let name = name.trim();
        if name.is_empty() || name.starts_with('-') {
            return Err(Error::InvalidParams("invalid tag name".into()));
        }
        self.check_ref_name(&format!("refs/tags/{name}"), name)?;
        validate_rev(sha)?;
        match message.map(str::trim).filter(|m| !m.is_empty()) {
            Some(msg) => self.git.run(&["tag", "-a", name, "-m", msg, sha]).map(drop),
            None => self.git.run(&["tag", name, sha]).map(drop),
        }
    }

    pub fn tag_delete(&self, name: &str) -> Result<()> {
        validate_rev(name)?;
        self.git.run(&["tag", "-d", name]).map(drop)
    }

    /// Push one tag to `origin` (or the first remote).
    pub fn tag_push(&self, name: &str) -> Result<()> {
        validate_rev(name)?;
        let remote = self.default_remote()?;
        self.git
            .run(&["push", &remote, &format!("refs/tags/{name}")])
            .map(drop)
    }

    fn default_remote(&self) -> Result<String> {
        let remotes = self.git.text(&["remote"])?;
        let remotes: Vec<&str> = remotes.lines().filter(|l| !l.is_empty()).collect();
        if remotes.contains(&"origin") {
            return Ok("origin".into());
        }
        remotes
            .first()
            .map(|r| r.to_string())
            .ok_or_else(|| Error::InvalidParams("this repository has no remote".into()))
    }

    /// Delete a local branch. Without `force`, git refuses unmerged branches
    /// (error code `not_merged`, so the UI can offer to force it).
    pub fn branch_delete(&self, name: &str, force: bool) -> Result<()> {
        validate_rev(name)?;
        self.git
            .run(&["branch", if force { "-D" } else { "-d" }, name])
            .map(drop)
    }

    /// Delete a branch on its remote: `origin/feature` → `git push origin --delete feature`.
    pub fn branch_delete_remote(&self, remote_branch: &str) -> Result<()> {
        validate_rev(remote_branch)?;
        let (remote, branch) = remote_branch
            .split_once('/')
            .ok_or_else(|| Error::InvalidParams(format!("not a remote branch: {remote_branch}")))?;
        self.git.run(&["push", remote, "--delete", branch]).map(drop)
    }

    pub fn branch_rename(&self, from: &str, to: &str) -> Result<()> {
        validate_rev(from)?;
        let to = to.trim();
        let ok = self.git.exec(&["check-ref-format", "--branch", to], None)?.code == Some(0);
        if to.is_empty() || to.starts_with('-') || !ok {
            return Err(Error::InvalidParams(format!("invalid branch name: {to}")));
        }
        self.git.run(&["branch", "-m", from, to]).map(drop)
    }

    /// New linked worktree at `path` checked out at `sha` (on a new branch if given).
    pub fn worktree_add(&self, path: &str, sha: &str, branch: Option<&str>) -> Result<()> {
        validate_path(path)?;
        validate_rev(sha)?;
        if path.starts_with('-') {
            return Err(Error::InvalidParams(format!("invalid path: {path}")));
        }
        let mut args = vec!["worktree", "add"];
        if let Some(b) = branch.map(str::trim).filter(|b| !b.is_empty()) {
            let ok = self.git.exec(&["check-ref-format", "--branch", b], None)?.code == Some(0);
            if !ok || b.starts_with('-') {
                return Err(Error::InvalidParams(format!("invalid branch name: {b}")));
            }
            args.extend(["-b", b]);
        }
        args.extend(["--", path, sha]);
        self.git.run(&args).map(drop)
    }

    /// Write `sha` as a mailbox patch (`git format-patch`) to `path`.
    pub fn format_patch(&self, sha: &str, path: &Path) -> Result<()> {
        validate_rev(sha)?;
        let patch = self.git.run(&["format-patch", "-1", "--stdout", sha, "--"])?;
        std::fs::write(path, patch)?;
        Ok(())
    }

    /// Stash all local changes, untracked files included.
    pub fn stash_push(&self, message: Option<&str>) -> Result<()> {
        let mut args = vec!["stash", "push", "--include-untracked"];
        if let Some(m) = message.map(str::trim).filter(|m| !m.is_empty()) {
            args.extend(["-m", m]);
        }
        let out = self.git.run(&args)?;
        if String::from_utf8_lossy(&out).contains("No local changes to save") {
            return Err(Error::InvalidParams("there are no local changes to stash".into()));
        }
        Ok(())
    }

    /// `apply`, `pop` or `drop` one stash entry (`stash@{N}`; latest when `None`).
    pub fn stash_op(&self, op: &str, selector: Option<&str>) -> Result<()> {
        if !matches!(op, "apply" | "pop" | "drop") {
            return Err(Error::InvalidParams(format!("unknown stash operation {op}")));
        }
        let mut args = vec!["stash", op];
        if let Some(s) = selector {
            let valid = s.starts_with("stash@{") && s.ends_with('}') && s[7..s.len() - 1].chars().all(|c| c.is_ascii_digit());
            if !valid {
                return Err(Error::InvalidParams(format!("invalid stash: {s}")));
            }
            args.push(s);
        }
        self.git.run(&args).map(drop)
    }

    /// Merge, cherry-pick, revert or rebase that stopped half-way (usually on conflicts).
    pub fn operation(&self) -> Result<Option<&'static str>> {
        for (marker, op) in [
            ("rebase-merge", "rebase"),
            ("rebase-apply", "rebase"),
            ("MERGE_HEAD", "merge"),
            ("CHERRY_PICK_HEAD", "cherry-pick"),
            ("REVERT_HEAD", "revert"),
        ] {
            let p = self.git.text(&["rev-parse", "--git-path", marker])?;
            let p = Path::new(p.trim());
            let p = if p.is_absolute() { p.to_path_buf() } else { self.root.join(p) };
            if p.exists() {
                return Ok(Some(op));
            }
        }
        Ok(None)
    }

    /// Continue (after resolving conflicts) or abort the operation in progress. When it
    /// is over, local changes a pull put aside come back (`Some` then).
    pub fn operation_step(&self, action: &str) -> Result<Option<Reapplied>> {
        let op = self
            .operation()?
            .ok_or_else(|| Error::InvalidParams("no merge, cherry-pick, revert or rebase in progress".into()))?;
        let args: Vec<&str> = match (op, action) {
            ("merge", "abort") => vec!["merge", "--abort"],
            ("merge", "continue") => vec!["commit", "--no-edit"],
            (_, "abort") | (_, "continue") => vec![op, if action == "abort" { "--abort" } else { "--continue" }],
            _ => return Err(Error::InvalidParams(format!("unknown action {action}"))),
        };
        self.git.run(&args)?;
        if self.operation()?.is_some() {
            return Ok(None); // e.g. a rebase stopped again on the next commit
        }
        self.restore_autostash()
    }

    /// Pull the current branch. Local changes (staged, unstaged and untracked; ignored
    /// files are never touched) are stashed first and re-applied afterwards, so they
    /// never block a pull. If the pull stops on merge/rebase conflicts, they come back
    /// when that operation is continued or aborted (see [`Repo::operation_step`]).
    pub fn pull(&self, mode: PullMode) -> Result<Restore> {
        if let Some(op) = self.operation()? {
            return Err(Error::InvalidParams(format!("finish or abort the {op} in progress first")));
        }
        let mut restore = Restore::default();
        if !crate::undo::is_clean(&self.git) {
            if !self.status()?.conflicted.is_empty() {
                return Err(Error::InvalidParams("resolve the conflicted files before pulling".into()));
            }
            self.git.run(&["stash", "push", "--include-untracked", "-q", "-m", AUTOSTASH_MESSAGE])?;
            let sha = crate::undo::rev(&self.git, "refs/stash")
                .ok_or_else(|| Error::Internal("the stash was not created".into()))?;
            std::fs::write(self.git_path(AUTOSTASH_MARKER)?, sha)?;
            restore.stashed = true;
        }
        let mut args = vec!["pull"];
        match mode {
            PullMode::FastForwardOnly => args.push("--ff-only"),
            PullMode::Merge => args.extend(["--no-rebase", "--no-edit"]),
            PullMode::Rebase => args.push("--rebase"),
        }
        if let Err(e) = self.git.run(&args) {
            if restore.stashed && self.operation()?.is_none() {
                // nothing was pulled: put the changes back right away
                let _ = self.restore_autostash();
            }
            return Err(e);
        }
        if restore.stashed {
            let back = self.restore_autostash()?.unwrap_or_default();
            restore.conflicts = back.conflicts;
            restore.overlaps = back.overlaps;
        }
        Ok(restore)
    }

    /// Re-apply the changes a pull put aside, if any are waiting (`None`: nothing was).
    /// git keeps the stash entry when re-applying conflicts.
    pub fn restore_autostash(&self) -> Result<Option<Reapplied>> {
        let marker = self.git_path(AUTOSTASH_MARKER)?;
        let Ok(sha) = std::fs::read_to_string(&marker) else { return Ok(None) };
        let _ = std::fs::remove_file(&marker);
        let list = self.git.text(&["stash", "list", "--format=%H"])?;
        // the user may have popped or dropped it by hand meanwhile
        let Some(i) = list.lines().position(|l| l.trim() == sha.trim()) else { return Ok(None) };
        let sel = format!("stash@{{{i}}}");
        let mut out = self.git.exec(&["stash", "pop", "--index", "-q", &sel], None)?;
        if out.code != Some(0) && out.stderr.contains("--index") {
            // the staged part cannot be rebuilt on the new commit: bring it back unstaged
            out = self.git.exec(&["stash", "pop", "-q", &sel], None)?;
        }
        if out.code == Some(0) {
            return Ok(Some(Reapplied::default()));
        }
        let conflicts: Vec<String> = self.status()?.conflicted.into_iter().map(|f| f.path).collect();
        // untracked files of yours that the pull added too: git applied everything else
        // but refuses to overwrite them. Write your version over theirs (it shows as a
        // change, theirs stays in HEAD) so nothing is lost.
        let overlaps: Vec<String> = out
            .stderr
            .lines()
            .filter_map(|l| l.strip_suffix(" already exists, no checkout"))
            .map(str::to_string)
            .collect();
        if !overlaps.is_empty() {
            for path in &overlaps {
                validate_path(path)?;
                let mine = self.git.run(&["show", &format!("{}^3:{path}", sha.trim())])?;
                std::fs::write(self.root.join(path), mine)?;
            }
            if conflicts.is_empty() {
                self.git.run(&["stash", "drop", "-q", &sel])?;
            }
            return Ok(Some(Reapplied { conflicts, overlaps }));
        }
        if conflicts.is_empty() {
            return Err(Error::GitFailed {
                message: format!(
                    "your local changes could not be re-applied; they are kept in the stash \"{AUTOSTASH_MESSAGE}\""
                ),
                stderr: out.stderr,
                exit_code: out.code,
            });
        }
        Ok(Some(Reapplied { conflicts, overlaps: Vec::new() }))
    }

    fn git_path(&self, name: &str) -> Result<PathBuf> {
        let p = self.git.text(&["rev-parse", "--git-path", name])?;
        let p = Path::new(p.trim());
        Ok(if p.is_absolute() { p.to_path_buf() } else { self.root.join(p) })
    }

    /// Put every local change aside (staged, unstaged, untracked; ignored files stay)
    /// and return the stash commit that keeps them, so the discard can be undone.
    pub fn discard_all(&self) -> Result<String> {
        if let Some(op) = self.operation()? {
            return Err(Error::InvalidParams(format!("abort the {op} in progress first")));
        }
        if crate::undo::is_clean(&self.git) {
            return Err(Error::InvalidParams("there are no local changes to discard".into()));
        }
        if crate::undo::rev(&self.git, "HEAD").is_none() {
            return Err(Error::InvalidParams("this repository has no commits yet: discard files one by one".into()));
        }
        let conflicted: Vec<String> = self.status()?.conflicted.into_iter().map(|f| f.path).collect();
        if !conflicted.is_empty() {
            // a stash cannot hold unmerged files: take HEAD's version of them first
            let mut args = vec!["checkout", "-q", "HEAD", "--"];
            args.extend(conflicted.iter().map(String::as_str));
            self.git.run(&args)?;
        }
        crate::undo::put_aside(&self.git, crate::undo::DISCARD_MESSAGE)
    }

    /// Throw away local changes in `paths`: tracked files go back to HEAD (index and
    /// working tree), untracked files are deleted. Irreversible: the UI confirms first.
    pub fn discard(&self, paths: &[String]) -> Result<()> {
        for p in paths {
            validate_path(p)?;
        }
        let status = self.status()?;
        let untracked: Vec<&str> = paths
            .iter()
            .filter(|p| status.unstaged.iter().any(|f| f.status == "?" && &f.path == *p))
            .map(String::as_str)
            .collect();
        let tracked: Vec<&str> = paths
            .iter()
            .map(String::as_str)
            .filter(|p| !untracked.contains(p))
            .collect();
        if !tracked.is_empty() {
            let mut args = vec!["restore", "--source=HEAD", "--staged", "--worktree", "--"];
            args.extend(&tracked);
            self.git.run(&args)?;
        }
        if !untracked.is_empty() {
            let mut args = vec!["clean", "-f", "-q", "--"];
            args.extend(&untracked);
            self.git.run(&args)?;
        }
        Ok(())
    }

    pub fn push(&self) -> Result<()> {
        let head = self.head()?;
        let branch = head
            .branch
            .ok_or_else(|| Error::InvalidParams("HEAD is detached: check out a branch to push".into()))?;
        let upstream = self
            .git
            .exec(&["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{upstream}"], None)?;
        if upstream.code == Some(0) {
            return self.git.run(&["push"]).map(drop);
        }
        let remotes = self.git.text(&["remote"])?;
        let remotes: Vec<&str> = remotes.lines().filter(|l| !l.is_empty()).collect();
        let remote = if remotes.contains(&"origin") {
            "origin"
        } else {
            remotes
                .first()
                .copied()
                .ok_or_else(|| Error::InvalidParams("this repository has no remote".into()))?
        };
        self.git
            .run(&["push", "--set-upstream", remote, &branch])
            .map(drop)
    }
}

/// Incremental reader over a running `git log`. Dropping it kills git.
pub struct LogStream {
    child: Child,
    reader: BufReader<ChildStdout>,
    done: bool,
}

impl LogStream {
    /// Read up to `n` more commits; fewer means the history is exhausted.
    pub fn next_batch(&mut self, n: usize) -> Result<Vec<Commit>> {
        let mut out = Vec::with_capacity(n.min(4096));
        let mut buf = Vec::with_capacity(256);
        while out.len() < n && !self.done {
            buf.clear();
            if self.reader.read_until(parse::RS as u8, &mut buf)? == 0 {
                self.done = true;
                let _ = self.child.wait();
                break;
            }
            out.extend(parse::parse_log(&String::from_utf8_lossy(&buf)));
        }
        Ok(out)
    }

    pub fn is_done(&self) -> bool {
        self.done
    }
}

impl Drop for LogStream {
    fn drop(&mut self) {
        if !self.done {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

/// Single-quote a value for the POSIX shell git uses to run editors and `exec` lines.
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Reject values that git would read as options.
pub(crate) fn validate_rev(rev: &str) -> Result<()> {
    if rev.is_empty() || rev.starts_with('-') || rev.contains('\0') {
        return Err(Error::InvalidParams(format!("invalid revision: {rev:?}")));
    }
    Ok(())
}

fn validate_path(path: &str) -> Result<()> {
    if path.is_empty() || path.contains('\0') {
        return Err(Error::InvalidParams(format!("invalid path: {path:?}")));
    }
    Ok(())
}
