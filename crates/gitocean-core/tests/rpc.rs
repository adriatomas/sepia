//! Integration tests: real `git` against throw-away repositories.

use gitocean_core::rpc::Core;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;

static ENV: Once = Once::new();

/// Isolate tests from the user's ~/.gitconfig (signing, hooks, default branch…).
fn isolate_git_config() {
    ENV.call_once(|| {
        let dir = std::env::temp_dir().join(format!("gitocean-test-gitconfig-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("gitconfig");
        std::fs::write(
            &cfg,
            "[user]\n\tname = Test User\n\temail = test@example.com\n\
             [init]\n\tdefaultBranch = main\n[commit]\n\tgpgsign = false\n\
             [tag]\n\tgpgsign = false\n[core]\n\thooksPath = /dev/null\n",
        )
        .unwrap();
        std::env::set_var("GIT_CONFIG_GLOBAL", &cfg);
        std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    });
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").current_dir(dir).args(args).output().unwrap();
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn write(dir: &Path, file: &str, content: &str) {
    let p = dir.join(file);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(p, content).unwrap();
}

struct Fixture {
    _tmp: tempfile::TempDir,
    repo: PathBuf,
    core: Core,
}

impl Fixture {
    fn new() -> Self {
        isolate_git_config();
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("work tree"); // space on purpose
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q"]);
        let core = Core::new(tmp.path().join("config"), None);
        Self { _tmp: tmp, repo, core }
    }

    fn repo_str(&self) -> String {
        self.repo.display().to_string()
    }

    fn call(&self, method: &str, mut params: Value) -> Value {
        if params.get("repo").is_none() && method.starts_with("repo.") && method != "repo.open" {
            params["repo"] = json!(self.repo_str());
        }
        self.core
            .call(method, params)
            .unwrap_or_else(|e| panic!("{method} failed: {e}"))
    }

    fn call_err(&self, method: &str, mut params: Value) -> gitocean_core::Error {
        params["repo"] = json!(self.repo_str());
        self.core.call(method, params).expect_err("expected an error")
    }

    fn commit_file(&self, file: &str, content: &str, msg: &str) {
        write(&self.repo, file, content);
        git(&self.repo, &["add", "-A"]);
        git(&self.repo, &["commit", "-q", "-m", msg]);
    }
}

#[test]
fn open_rejects_non_repositories() {
    isolate_git_config();
    let tmp = tempfile::tempdir().unwrap();
    let core = Core::new(tmp.path().join("cfg"), None);
    let err = core.call("repo.open", json!({ "path": tmp.path() })).unwrap_err();
    assert_eq!(err.code(), "not_a_repo");
    let err = core.call("repo.open", json!({ "path": "/does/not/exist" })).unwrap_err();
    assert_eq!(err.code(), "not_a_repo");
}

#[test]
fn empty_repository_has_empty_graph_and_unborn_head() {
    let f = Fixture::new();
    let info = f.call("repo.open", json!({ "path": f.repo_str() }));
    assert_eq!(info["head"]["branch"], "main");
    assert!(info["head"].get("sha").is_none());
    let g = f.call("repo.graph", json!({ "skip": 0, "limit": 50 }));
    assert_eq!(g["rows"].as_array().unwrap().len(), 0);
    assert_eq!(g["hasMore"], false);
    assert_eq!(f.call("repo.graphCount", json!({}))["count"], 0);
}

#[test]
fn first_commit_from_an_empty_repository() {
    let f = Fixture::new();
    write(&f.repo, "README.md", "hola\n");
    let st = f.call("repo.status", json!({}));
    assert_eq!(st["unstaged"][0]["status"], "?");
    // the untracked file can be previewed
    let d = f.call("repo.diff", json!({ "path": "README.md", "kind": "unstaged", "status": "?" }));
    assert_eq!(d["additions"], 1);
    f.call("repo.stage", json!({ "paths": ["README.md"] }));
    let st = f.call("repo.status", json!({}));
    assert_eq!(st["staged"][0]["status"], "A");
    // unstage works without a HEAD commit
    f.call("repo.unstage", json!({ "paths": ["README.md"] }));
    assert_eq!(f.call("repo.status", json!({}))["staged"].as_array().unwrap().len(), 0);
    f.call("repo.stageAll", json!({}));
    let sha = f.call("repo.commitCreate", json!({ "message": "Primer commit ✨" }))["sha"]
        .as_str()
        .unwrap()
        .to_string();
    let g = f.call("repo.graph", json!({ "skip": 0, "limit": 50, "reset": true }));
    assert_eq!(g["rows"][0]["sha"], sha);
    assert_eq!(g["rows"][0]["subject"], "Primer commit ✨");
    assert_eq!(g["rows"][0]["refs"][0], json!({ "name": "main", "kind": "head" }));
}

#[test]
fn empty_message_and_nothing_to_commit_are_reported() {
    let f = Fixture::new();
    f.commit_file("a.txt", "a", "a");
    let e = f.call_err("repo.commitCreate", json!({ "message": "   " }));
    assert_eq!(e.code(), "invalid_params");
    let e = f.call_err("repo.commitCreate", json!({ "message": "nada" }));
    assert_eq!(e.code(), "git_failed");
    assert!(e.to_string().contains("nothing"), "{e}");
}

#[test]
fn graph_lays_out_branches_and_merges() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "base");
    git(&f.repo, &["switch", "-q", "-c", "feature"]);
    f.commit_file("b.txt", "1", "feature work");
    git(&f.repo, &["switch", "-q", "main"]);
    f.commit_file("a.txt", "2", "main work");
    git(&f.repo, &["merge", "-q", "--no-ff", "-m", "Merge feature", "feature"]);
    git(&f.repo, &["tag", "-a", "v1.0", "-m", "release"]);

    let g = f.call("repo.graph", json!({ "skip": 0, "limit": 50, "reset": true }));
    let rows = g["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0]["subject"], "Merge feature");
    assert_eq!(rows[0]["parents"].as_array().unwrap().len(), 2);
    let labels: Vec<_> = rows[0]["refs"].as_array().unwrap().iter().map(|r| r["name"].clone()).collect();
    assert!(labels.contains(&json!("main")) && labels.contains(&json!("v1.0")), "{labels:?}");
    // the merge opens a second lane; the feature commit lives on it
    let feature_row = rows.iter().find(|r| r["subject"] == "feature work").unwrap();
    assert_eq!(feature_row["lane"], 1);
    assert_eq!(rows[3]["subject"], "base");
    assert_eq!(rows[3]["lane"], 0);
    assert!(rows.iter().all(|r| r["short"].as_str().unwrap().len() == 7));
}

#[test]
fn graph_paging_matches_a_single_read() {
    let f = Fixture::new();
    for i in 0..25 {
        f.commit_file("n.txt", &i.to_string(), &format!("commit {i}"));
    }
    let all = f.call("repo.graph", json!({ "skip": 0, "limit": 100, "reset": true }));
    let page = f.call("repo.graph", json!({ "skip": 10, "limit": 5 }));
    assert_eq!(page["rows"].as_array().unwrap()[..], all["rows"].as_array().unwrap()[10..15]);
    let tail = f.call("repo.graph", json!({ "skip": 20, "limit": 50 }));
    assert_eq!(tail["rows"].as_array().unwrap().len(), 5);
    assert_eq!(tail["hasMore"], false);

    assert_eq!(f.call("repo.graphCount", json!({}))["count"], 25);

    let target = all["rows"][17]["sha"].clone();
    let found = f.call("repo.graphFind", json!({ "sha": target }));
    assert_eq!(found["index"], 17);
    let missing = f.call("repo.graphFind", json!({ "sha": "0000000000000000000000000000000000000000" }));
    assert_eq!(missing["index"], Value::Null);
}

#[test]
fn commit_detail_and_diffs() {
    let f = Fixture::new();
    f.commit_file("dir/file one.txt", "a\nb\nc\n", "add file");
    git(&f.repo, &["mv", "dir/file one.txt", "dir/renamed.txt"]);
    write(&f.repo, "dir/renamed.txt", "a\nB\nc\n");
    git(&f.repo, &["add", "-A"]);
    git(&f.repo, &["commit", "-q", "-m", "rename and edit", "-m", "Body line"]);
    let sha = git(&f.repo, &["rev-parse", "HEAD"]);

    let c = f.call("repo.commit", json!({ "sha": sha }));
    assert_eq!(c["subject"], "rename and edit");
    assert_eq!(c["body"], "Body line");
    assert_eq!(c["files"][0]["status"], "R");
    assert_eq!(c["files"][0]["oldPath"], "dir/file one.txt");

    let d = f.call(
        "repo.diff",
        json!({ "path": "dir/renamed.txt", "oldPath": "dir/file one.txt", "kind": "commit", "sha": sha }),
    );
    assert_eq!((d["additions"].as_u64(), d["deletions"].as_u64()), (Some(1), Some(1)));

    // root commit diff works too
    let root = git(&f.repo, &["rev-list", "--max-parents=0", "HEAD"]);
    let d = f.call("repo.diff", json!({ "path": "dir/file one.txt", "kind": "commit", "sha": root }));
    assert_eq!(d["additions"], 3);

    // working tree vs index vs HEAD
    write(&f.repo, "dir/renamed.txt", "a\nB\nc\nd\n");
    let d = f.call("repo.diff", json!({ "path": "dir/renamed.txt", "kind": "unstaged" }));
    assert_eq!(d["additions"], 1);
    f.call("repo.stage", json!({ "paths": ["dir/renamed.txt"] }));
    let d = f.call("repo.diff", json!({ "path": "dir/renamed.txt", "kind": "staged" }));
    assert_eq!(d["additions"], 1);
    let d = f.call("repo.diff", json!({ "path": "dir/renamed.txt", "kind": "unstaged" }));
    assert_eq!(d["hunks"].as_array().unwrap().len(), 0);
}

#[test]
fn staged_deletion_and_unstage_all() {
    let f = Fixture::new();
    f.commit_file("gone.txt", "x", "add");
    std::fs::remove_file(f.repo.join("gone.txt")).unwrap();
    f.call("repo.stage", json!({ "paths": ["gone.txt"] }));
    let st = f.call("repo.status", json!({}));
    assert_eq!(st["staged"][0]["status"], "D");
    f.call("repo.unstageAll", json!({}));
    let st = f.call("repo.status", json!({}));
    assert_eq!(st["staged"].as_array().unwrap().len(), 0);
    assert_eq!(st["unstaged"][0]["status"], "D");
}

#[test]
fn branches_checkout_and_remote_round_trip() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "base");

    // bare remote + push with upstream creation
    let remote = f._tmp.path().join("remote.git");
    git(f._tmp.path(), &["init", "-q", "--bare", remote.to_str().unwrap()]);
    git(&f.repo, &["remote", "add", "origin", remote.to_str().unwrap()]);
    f.call("repo.push", json!({}));
    let refs = f.call("repo.refs", json!({}));
    assert_eq!(refs["local"][0]["upstream"], "origin/main");
    assert_eq!(refs["remote"][0]["name"], "origin/main");

    // a second clone pushes a new branch; we fetch it and check it out
    let other = f._tmp.path().join("other");
    git(f._tmp.path(), &["clone", "-q", remote.to_str().unwrap(), other.to_str().unwrap()]);
    git(&other, &["switch", "-q", "-c", "feat/x"]);
    write(&other, "b.txt", "b");
    git(&other, &["add", "-A"]);
    git(&other, &["commit", "-q", "-m", "remote work"]);
    git(&other, &["push", "-q", "origin", "feat/x"]);
    git(&other, &["switch", "-q", "main"]);
    write(&other, "a.txt", "2");
    git(&other, &["commit", "-q", "-am", "main moves"]);
    git(&other, &["push", "-q", "origin", "main"]);

    f.call("repo.fetch", json!({}));
    let st = f.call("repo.status", json!({}));
    assert_eq!(st["branch"]["behind"], 1);
    f.call("repo.pull", json!({}));
    assert_eq!(f.call("repo.status", json!({}))["branch"]["behind"], 0);

    f.call("repo.checkout", json!({ "ref": "origin/feat/x" }));
    let head = f.call("repo.refs", json!({}))["head"].clone();
    assert_eq!(head["branch"], "feat/x");
    let refs = f.call("repo.refs", json!({}));
    let local = refs["local"].as_array().unwrap().iter().find(|b| b["name"] == "feat/x").unwrap().clone();
    assert_eq!(local["upstream"], "origin/feat/x");

    // create a branch from a commit, then detach on a tag
    f.call("repo.branchCreate", json!({ "name": "topic", "from": "main" }));
    assert_eq!(f.call("repo.refs", json!({}))["head"]["branch"], "topic");
    let bad = f.call_err("repo.branchCreate", json!({ "name": "bad..name" }));
    assert_eq!(bad.code(), "invalid_params");
    git(&f.repo, &["tag", "t1"]);
    f.call("repo.checkout", json!({ "ref": "t1" }));
    let head = f.call("repo.refs", json!({}))["head"].clone();
    assert_eq!(head["detached"], true);
    let e = f.call_err("repo.push", json!({}));
    assert_eq!(e.code(), "invalid_params");
}

#[test]
fn option_injection_is_rejected() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "base");
    let e = f.call_err("repo.checkout", json!({ "ref": "--orphan=evil" }));
    assert_eq!(e.code(), "invalid_params");
    let e = f.call_err("repo.commit", json!({ "sha": "-p" }));
    assert_eq!(e.code(), "invalid_params");
}

#[test]
fn recent_repos_and_initial_repo() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "base");
    f.call("repo.open", json!({ "path": f.repo.join(".") }));
    let recent = f.core.call("app.recentRepos", json!({})).unwrap();
    assert_eq!(recent[0]["name"], "work tree");
    let initial = f.core.call("app.initialRepo", json!({})).unwrap();
    assert_eq!(initial["path"].as_str().map(|p| p.ends_with("work tree")), Some(true));
    f.call("repo.close", json!({}));
    assert_eq!(f.core.call("app.initialRepo", json!({})).unwrap()["path"], Value::Null);
}

#[test]
fn clone_from_a_remote_with_progress_and_errors() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "base");
    let remote = f._tmp.path().join("remote.git");
    git(f._tmp.path(), &["clone", "-q", "--bare", f.repo.to_str().unwrap(), remote.to_str().unwrap()]);
    let parent = f._tmp.path().join("clones");
    std::fs::create_dir_all(&parent).unwrap();

    let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let sink = lines.clone();
    f.core.set_progress_sink(Box::new(move |op, line| sink.lock().unwrap().push(format!("{op}: {line}"))));

    let info = f
        .core
        .call("repo.clone", json!({ "url": remote.to_str().unwrap(), "parent": parent.to_str().unwrap() }))
        .unwrap();
    assert_eq!(info["name"], "remote", "name derived from remote.git");
    assert!(parent.join("remote/a.txt").exists());
    assert_eq!(info["head"]["branch"], "main");
    assert!(lines.lock().unwrap().iter().any(|l| l == "clone: done"));
    let recent = f.core.call("app.recentRepos", json!({})).unwrap();
    assert_eq!(recent[0]["name"], "remote");
    let defaults = f.core.call("app.cloneDefaults", json!({})).unwrap();
    assert_eq!(defaults["parent"], parent.to_str().unwrap());

    // explicit name
    let info = f
        .core
        .call("repo.clone", json!({ "url": remote.to_str().unwrap(), "parent": parent.to_str().unwrap(), "name": "copia" }))
        .unwrap();
    assert_eq!(info["name"], "copia");

    // destination already exists and is not empty
    let e = f
        .core
        .call("repo.clone", json!({ "url": remote.to_str().unwrap(), "parent": parent.to_str().unwrap() }))
        .unwrap_err();
    assert_eq!(e.code(), "invalid_params");
    // option injection / bad input
    let e = f.core.call("repo.clone", json!({ "url": "--upload-pack=touch /tmp/x", "parent": parent.to_str().unwrap() })).unwrap_err();
    assert_eq!(e.code(), "invalid_params");
    let e = f.core.call("repo.clone", json!({ "url": "/nope/missing.git", "parent": parent.to_str().unwrap() })).unwrap_err();
    assert_eq!(e.code(), "git_failed");
    assert!(e.to_string().to_lowercase().contains("does not exist") || e.to_string().contains("not appear"), "{e}");
    assert!(!parent.join("missing").exists(), "failed clone leaves nothing behind");
}

#[test]
fn scan_and_import_repositories() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "base");
    let root = f._tmp.path().to_str().unwrap().to_string();
    let found = f.core.call("app.scanRepos", json!({ "root": root })).unwrap();
    let found = found.as_array().unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["name"], "work tree");
    assert_eq!(found[0]["known"], false);

    let not_repo = f._tmp.path().join("plain");
    std::fs::create_dir_all(&not_repo).unwrap();
    let res = f
        .core
        .call("app.addRepos", json!({ "paths": [found[0]["path"], not_repo.to_str().unwrap()] }))
        .unwrap();
    assert_eq!(res["added"], 1);
    assert_eq!(res["skipped"].as_array().unwrap().len(), 1);
    let again = f.core.call("app.addRepos", json!({ "paths": [found[0]["path"]] })).unwrap();
    assert_eq!(again["added"], 0);
    let rescan = f.core.call("app.scanRepos", json!({ "root": root })).unwrap();
    assert_eq!(rescan[0]["known"], true);
    // importing does not open it
    assert_eq!(f.core.call("app.initialRepo", json!({})).unwrap()["path"], Value::Null);

    let e = f.core.call("app.scanRepos", json!({ "root": "/does/not/exist" })).unwrap_err();
    assert_eq!(e.code(), "invalid_params");
}

#[test]
fn import_from_gitkraken_profile() {
    isolate_git_config();
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    let profile = tmp.path().join(".gitkraken/profiles/abc");
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::write(profile.join("localRepoCache"), json!({ "localRepoCache": [repo.join(".git")] }).to_string()).unwrap();
    let core = Core::new(tmp.path().join("cfg"), None).with_home(tmp.path());
    let res = core.call("app.gitkrakenRepos", json!({})).unwrap();
    assert_eq!(res["found"], true);
    assert_eq!(res["repos"][0]["name"], "proj");

    let nobody = tempfile::tempdir().unwrap();
    let core = Core::new(nobody.path().join("cfg"), None).with_home(nobody.path());
    assert_eq!(core.call("app.gitkrakenRepos", json!({})).unwrap()["found"], false);
}

/// Local repo `f` tracking a bare remote, plus a second clone `other` to push from.
fn with_remote(f: &Fixture) -> PathBuf {
    let remote = f._tmp.path().join("origin.git");
    git(f._tmp.path(), &["init", "-q", "--bare", remote.to_str().unwrap()]);
    git(&f.repo, &["remote", "add", "origin", remote.to_str().unwrap()]);
    f.call("repo.push", json!({}));
    let other = f._tmp.path().join("other");
    git(f._tmp.path(), &["clone", "-q", remote.to_str().unwrap(), other.to_str().unwrap()]);
    other
}

fn stashes(f: &Fixture) -> usize {
    f.call("repo.refs", json!({}))["stashes"].as_array().unwrap().len()
}

fn read(f: &Fixture, file: &str) -> String {
    std::fs::read_to_string(f.repo.join(file)).unwrap()
}

#[test]
fn pull_puts_every_local_change_aside_and_back() {
    let f = Fixture::new();
    f.commit_file("lock.txt", "a\nb\nc\nd\ne\nf\n", "base");
    f.commit_file(".gitignore", "build/\n", "ignore build");
    f.commit_file("staged.txt", "s1\n", "staged file");
    let other = with_remote(&f);
    write(&other, "lock.txt", "A\nb\nc\nd\ne\nf\n"); // upstream edits line 1
    git(&other, &["commit", "-qam", "upstream"]);
    git(&other, &["push", "-q", "origin", "main"]);

    write(&f.repo, "lock.txt", "a\nb\nc\nd\ne\nF\n"); // local edit on line 6
    write(&f.repo, "staged.txt", "s2\n");
    git(&f.repo, &["add", "staged.txt"]);
    write(&f.repo, "new.txt", "untracked\n");
    write(&f.repo, "build/out.bin", "ignored\n");
    f.call("repo.fetch", json!({}));

    let r = f.call("repo.pull", json!({}));
    assert_eq!(r, json!({ "stashed": true, "conflicts": [], "overlaps": [] }));
    assert_eq!(read(&f, "lock.txt"), "A\nb\nc\nd\ne\nF\n", "upstream and local edits both kept");
    assert_eq!(read(&f, "new.txt"), "untracked\n");
    assert_eq!(read(&f, "build/out.bin"), "ignored\n", "ignored files are never touched");
    let st = f.call("repo.status", json!({}));
    assert_eq!(st["branch"]["behind"], 0);
    assert_eq!(st["staged"][0]["path"], "staged.txt", "what was staged stays staged");
    assert_eq!(stashes(&f), 0, "the stash is re-applied and dropped");

    // nothing local: nothing stashed
    assert_eq!(f.call("repo.pull", json!({}))["stashed"], true, "still dirty, so stashed again");
    f.call("repo.discardAll", json!({}));
    assert_eq!(f.call("repo.pull", json!({}))["stashed"], false);
}

#[test]
fn pull_conflicting_with_local_changes_keeps_a_backup_stash() {
    let f = Fixture::new();
    f.commit_file("uv.lock", "v1\n", "base");
    let other = with_remote(&f);
    write(&other, "uv.lock", "v2-upstream\n");
    git(&other, &["commit", "-qam", "upstream lock"]);
    git(&other, &["push", "-q", "origin", "main"]);
    write(&f.repo, "uv.lock", "v2-local\n");
    f.call("repo.fetch", json!({}));

    let r = f.call("repo.pull", json!({}));
    assert_eq!(r["stashed"], true);
    assert_eq!(r["conflicts"], json!(["uv.lock"]));
    assert_eq!(f.call("repo.status", json!({}))["branch"]["behind"], 0, "the pull itself happened");
    assert_eq!(f.call("repo.status", json!({}))["conflicted"][0]["path"], "uv.lock");
    assert_eq!(stashes(&f), 1, "git keeps the stash entry as a backup");
    assert!(read(&f, "uv.lock").contains("v2-local") && read(&f, "uv.lock").contains("v2-upstream"));
}

#[test]
fn merge_pull_stopped_on_conflicts_gives_changes_back_when_it_ends() {
    for action in ["continue", "abort"] {
        let f = Fixture::new();
        f.commit_file("a.txt", "base\n", "base");
        f.commit_file("notes.txt", "n1\n", "notes");
        let other = with_remote(&f);
        write(&other, "a.txt", "remote\n");
        git(&other, &["commit", "-qam", "remote edit"]);
        git(&other, &["push", "-q", "origin", "main"]);
        f.commit_file("a.txt", "local\n", "local edit");
        write(&f.repo, "notes.txt", "my uncommitted notes\n");
        f.call("repo.fetch", json!({}));

        let e = f.call_err("repo.pull", json!({ "mode": "merge" }));
        assert_eq!(e.code(), "conflict", "{e}");
        assert_eq!(read(&f, "notes.txt"), "n1\n", "{action}: put aside while the merge is open");
        if action == "continue" {
            write(&f.repo, "a.txt", "resolved\n");
            f.call("repo.stage", json!({ "paths": ["a.txt"] }));
        }
        let r = f.call("repo.operation", json!({ "action": action }));
        assert_eq!(r, json!({ "restored": true, "conflicts": [], "overlaps": [] }), "{action}");
        assert_eq!(read(&f, "notes.txt"), "my uncommitted notes\n", "{action}: changes are back");
        assert_eq!(stashes(&f), 0, "{action}");
    }
}

#[test]
fn a_failed_pull_puts_the_changes_back() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1\n", "base");
    let _other = with_remote(&f);
    git(&f.repo, &["remote", "set-url", "origin", "/does/not/exist.git"]);
    write(&f.repo, "a.txt", "local\n");
    write(&f.repo, "new.txt", "new\n");
    f.call_err("repo.pull", json!({}));
    assert_eq!(read(&f, "a.txt"), "local\n");
    assert_eq!(read(&f, "new.txt"), "new\n");
    assert_eq!(stashes(&f), 0);
}

#[test]
fn discard_all_changes_and_undo_it() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1\n", "base");
    f.commit_file(".gitignore", "*.log\n", "ignore logs");
    f.commit_file("b.txt", "b1\n", "b");
    write(&f.repo, "a.txt", "changed\n");
    write(&f.repo, "b.txt", "b2\n");
    git(&f.repo, &["add", "b.txt"]);
    write(&f.repo, "new.txt", "new\n");
    write(&f.repo, "debug.log", "keep me\n");

    f.call("repo.discardAll", json!({}));
    let st = f.call("repo.status", json!({}));
    assert!(st["unstaged"].as_array().unwrap().is_empty() && st["staged"].as_array().unwrap().is_empty());
    assert_eq!(read(&f, "a.txt"), "1\n");
    assert!(!f.repo.join("new.txt").exists());
    assert_eq!(read(&f, "debug.log"), "keep me\n", "ignored files stay");
    assert_eq!(stashes(&f), 0, "nothing left in the stash list");
    assert_eq!(f.call_err("repo.discardAll", json!({})).code(), "invalid_params", "nothing to discard");

    assert_eq!(f.call("repo.undoState", json!({}))["undo"], "discard all changes");
    f.call("repo.undo", json!({}));
    assert_eq!(read(&f, "a.txt"), "changed\n");
    assert_eq!(read(&f, "new.txt"), "new\n");
    assert_eq!(f.call("repo.status", json!({}))["staged"][0]["path"], "b.txt", "staged state restored");

    f.call("repo.redo", json!({}));
    assert_eq!(read(&f, "a.txt"), "1\n");
    f.call("repo.undo", json!({}));
    assert_eq!(read(&f, "a.txt"), "changed\n");

    // undoing over new edits would mix them up: refuse
    f.call("repo.redo", json!({}));
    write(&f.repo, "a.txt", "newer\n");
    assert_eq!(f.call_err("repo.undo", json!({})).code(), "invalid_params");
}

#[test]
fn pull_after_discarding_local_changes() {
    let f = Fixture::new();
    f.commit_file("uv.lock", "v1\n", "base");
    let other = with_remote(&f);
    write(&other, "uv.lock", "v2\n");
    git(&other, &["commit", "-qam", "upstream lock"]);
    git(&other, &["push", "-q", "origin", "main"]);

    write(&f.repo, "uv.lock", "local\n");
    write(&f.repo, "scratch.txt", "untracked\n");
    f.call("repo.fetch", json!({}));
    f.call("repo.discard", json!({ "paths": ["uv.lock", "scratch.txt"] }));
    assert!(!f.repo.join("scratch.txt").exists());
    let st = f.call("repo.status", json!({}));
    assert_eq!(st["unstaged"].as_array().unwrap().len(), 0);
    f.call("repo.pull", json!({}));
    assert_eq!(std::fs::read_to_string(f.repo.join("uv.lock")).unwrap(), "v2\n");
}

#[test]
fn diverged_branches_need_merge_or_rebase() {
    for mode in ["merge", "rebase"] {
        let f = Fixture::new();
        f.commit_file("a.txt", "1", "base");
        let other = with_remote(&f);
        write(&other, "b.txt", "remote");
        git(&other, &["add", "-A"]);
        git(&other, &["commit", "-qm", "remote work"]);
        git(&other, &["push", "-q", "origin", "main"]);
        f.commit_file("c.txt", "local", "local work");
        f.call("repo.fetch", json!({}));

        let e = f.call_err("repo.pull", json!({}));
        assert_eq!(e.code(), "diverged", "{e}");
        f.call("repo.pull", json!({ "mode": mode }));
        let st = f.call("repo.status", json!({}));
        assert_eq!(st["branch"]["behind"], 0, "{mode}");
        assert!(f.repo.join("b.txt").exists() && f.repo.join("c.txt").exists());
        let parents = git(&f.repo, &["log", "-1", "--format=%P"]);
        let merge_commit = parents.split_whitespace().count() == 2;
        assert_eq!(merge_commit, mode == "merge", "{mode}: {parents}");
    }
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "base");
    let e = f.call_err("repo.pull", json!({ "mode": "yolo" }));
    assert_eq!(e.code(), "invalid_params");
}

fn head_subject(f: &Fixture) -> String {
    git(&f.repo, &["log", "-1", "--format=%s"])
}

#[test]
fn cherry_pick_and_revert() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "base");
    git(&f.repo, &["switch", "-q", "-c", "feature"]);
    f.commit_file("f.txt", "feature", "feature commit");
    let feature_sha = git(&f.repo, &["rev-parse", "HEAD"]);
    git(&f.repo, &["switch", "-q", "main"]);
    f.commit_file("m.txt", "m", "main moves on"); // different parent: a genuinely new commit

    f.call("repo.cherryPick", json!({ "sha": feature_sha }));
    assert!(f.repo.join("f.txt").exists());
    assert_eq!(head_subject(&f), "feature commit");
    let picked = git(&f.repo, &["rev-parse", "HEAD"]);
    assert_ne!(picked, feature_sha, "cherry-pick makes a new commit");

    f.call("repo.revert", json!({ "sha": picked }));
    assert!(!f.repo.join("f.txt").exists());
    assert!(head_subject(&f).starts_with("Revert \"feature commit\""), "{}", head_subject(&f));
}

#[test]
fn cherry_pick_conflict_can_be_aborted_or_continued() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1\n", "base");
    git(&f.repo, &["switch", "-q", "-c", "feature"]);
    f.commit_file("a.txt", "feature\n", "feature edit");
    let sha = git(&f.repo, &["rev-parse", "HEAD"]);
    git(&f.repo, &["switch", "-q", "main"]);
    f.commit_file("a.txt", "main\n", "main edit");

    let e = f.call_err("repo.cherryPick", json!({ "sha": sha }));
    assert_eq!(e.code(), "conflict", "{e}");
    let st = f.call("repo.status", json!({}));
    assert_eq!(st["operation"], "cherry-pick");
    assert_eq!(st["conflicted"][0]["path"], "a.txt");

    f.call("repo.operation", json!({ "action": "abort" }));
    let st = f.call("repo.status", json!({}));
    assert!(st.get("operation").is_none());
    assert_eq!(std::fs::read_to_string(f.repo.join("a.txt")).unwrap(), "main\n");

    let _ = f.call_err("repo.cherryPick", json!({ "sha": sha }));
    write(&f.repo, "a.txt", "resolved\n");
    f.call("repo.stage", json!({ "paths": ["a.txt"] }));
    f.call("repo.operation", json!({ "action": "continue" }));
    assert!(f.call("repo.status", json!({})).get("operation").is_none());
    assert_eq!(head_subject(&f), "feature edit");

    let e = f.call_err("repo.operation", json!({ "action": "abort" }));
    assert_eq!(e.code(), "invalid_params", "nothing in progress");
}

#[test]
fn merge_conflict_shows_operation_and_continue_commits() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1\n", "base");
    git(&f.repo, &["switch", "-q", "-c", "feature"]);
    f.commit_file("a.txt", "feature\n", "feature edit");
    git(&f.repo, &["switch", "-q", "main"]);
    f.commit_file("a.txt", "main\n", "main edit");
    let e = f.call_err("repo.merge", json!({ "ref": "feature" }));
    assert_eq!(e.code(), "conflict", "{e}");
    assert_eq!(f.call("repo.status", json!({}))["operation"], "merge");
    write(&f.repo, "a.txt", "both\n");
    f.call("repo.stage", json!({ "paths": ["a.txt"] }));
    f.call("repo.operation", json!({ "action": "continue" }));
    let parents = git(&f.repo, &["log", "-1", "--format=%P"]);
    assert_eq!(parents.split_whitespace().count(), 2);
}

#[test]
fn reset_soft_mixed_hard() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "c1");
    let c1 = git(&f.repo, &["rev-parse", "HEAD"]);
    f.commit_file("a.txt", "2", "c2");
    let c2 = git(&f.repo, &["rev-parse", "HEAD"]);

    f.call("repo.reset", json!({ "sha": c1, "mode": "soft" }));
    let st = f.call("repo.status", json!({}));
    assert_eq!(st["staged"][0]["path"], "a.txt", "soft keeps the change staged");

    git(&f.repo, &["reset", "-q", "--hard", &c2]);
    f.call("repo.reset", json!({ "sha": c1, "mode": "mixed" }));
    let st = f.call("repo.status", json!({}));
    assert_eq!(st["staged"].as_array().unwrap().len(), 0);
    assert_eq!(st["unstaged"][0]["path"], "a.txt", "mixed keeps the change unstaged");

    f.call("repo.reset", json!({ "sha": c1, "mode": "hard" }));
    let st = f.call("repo.status", json!({}));
    assert_eq!(st["unstaged"].as_array().unwrap().len(), 0);
    assert_eq!(std::fs::read_to_string(f.repo.join("a.txt")).unwrap(), "1");

    let e = f.call_err("repo.reset", json!({ "sha": c1, "mode": "medium" }));
    assert_eq!(e.code(), "invalid_params");
}

#[test]
fn merge_and_rebase_branches() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "base");
    git(&f.repo, &["switch", "-q", "-c", "feature"]);
    f.commit_file("f.txt", "f", "feature work");
    git(&f.repo, &["switch", "-q", "main"]);
    f.commit_file("m.txt", "m", "main work");

    f.call("repo.merge", json!({ "ref": "feature" }));
    assert!(f.repo.join("f.txt").exists());
    assert_eq!(git(&f.repo, &["log", "-1", "--format=%P"]).split_whitespace().count(), 2);

    git(&f.repo, &["switch", "-q", "-c", "topic", "HEAD~1"]); // before the merge
    f.commit_file("t.txt", "t", "topic work");
    f.call("repo.rebase", json!({ "onto": "main" }));
    // linear: topic's parent is main's tip
    let parent = git(&f.repo, &["rev-parse", "HEAD~1"]);
    assert_eq!(parent, git(&f.repo, &["rev-parse", "main"]));
}

#[test]
fn tags_light_annotated_delete_and_push() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "base");
    let sha = git(&f.repo, &["rev-parse", "HEAD"]);
    let remote = f._tmp.path().join("tags.git");
    git(f._tmp.path(), &["init", "-q", "--bare", remote.to_str().unwrap()]);
    git(&f.repo, &["remote", "add", "origin", remote.to_str().unwrap()]);

    f.call("repo.tagCreate", json!({ "name": "v1.0", "sha": sha }));
    f.call("repo.tagCreate", json!({ "name": "v1.1", "sha": sha, "message": "Release 1.1" }));
    let tags = f.call("repo.refs", json!({}))["tags"].clone();
    assert_eq!(tags.as_array().unwrap().len(), 2);
    assert!(tags.as_array().unwrap().iter().all(|t| t["sha"] == sha.as_str()), "annotated tag is peeled");
    assert_eq!(git(&f.repo, &["cat-file", "-t", "v1.1"]), "tag");

    let e = f.call_err("repo.tagCreate", json!({ "name": "bad..tag", "sha": sha }));
    assert_eq!(e.code(), "invalid_params");

    f.call("repo.tagPush", json!({ "name": "v1.1" }));
    assert!(git(&f.repo, &["ls-remote", "--tags", "origin"]).contains("refs/tags/v1.1"));
    f.call("repo.tagDelete", json!({ "name": "v1.0" }));
    assert_eq!(f.call("repo.refs", json!({}))["tags"].as_array().unwrap().len(), 1);
}

#[test]
fn branch_delete_rename_and_delete_remote() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "base");
    git(&f.repo, &["branch", "merged"]);
    git(&f.repo, &["switch", "-q", "-c", "wip"]);
    f.commit_file("w.txt", "w", "unmerged work");
    git(&f.repo, &["switch", "-q", "main"]);

    f.call("repo.branchDelete", json!({ "name": "merged" }));
    let e = f.call_err("repo.branchDelete", json!({ "name": "wip" }));
    assert_eq!(e.code(), "not_merged", "{e}");
    f.call("repo.branchRename", json!({ "from": "wip", "to": "wip-renamed" }));
    let e = f.call_err("repo.branchRename", json!({ "from": "wip-renamed", "to": "bad name" }));
    assert_eq!(e.code(), "invalid_params");
    f.call("repo.branchDelete", json!({ "name": "wip-renamed", "force": true }));
    let names: Vec<String> = f.call("repo.refs", json!({}))["local"]
        .as_array().unwrap().iter().map(|b| b["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, vec!["main"]);

    let remote = f._tmp.path().join("br.git");
    git(f._tmp.path(), &["init", "-q", "--bare", remote.to_str().unwrap()]);
    git(&f.repo, &["remote", "add", "origin", remote.to_str().unwrap()]);
    git(&f.repo, &["push", "-q", "origin", "main", "main:old-feature"]);
    git(&f.repo, &["fetch", "-q", "origin"]);
    f.call("repo.branchDeleteRemote", json!({ "name": "origin/old-feature" }));
    assert!(!git(&f.repo, &["ls-remote", "--heads", "origin"]).contains("old-feature"));
}

#[test]
fn worktree_and_patch() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "base");
    f.commit_file("a.txt", "2", "second");
    let sha = git(&f.repo, &["rev-parse", "HEAD~1"]);
    let wt = f._tmp.path().join("wt dir");
    f.call("repo.worktreeAdd", json!({ "path": wt.to_str().unwrap(), "sha": sha, "branch": "from-base" }));
    assert_eq!(std::fs::read_to_string(wt.join("a.txt")).unwrap(), "1");
    assert_eq!(git(&wt, &["symbolic-ref", "--short", "HEAD"]), "from-base");

    let patch = f._tmp.path().join("second.patch");
    let head = git(&f.repo, &["rev-parse", "HEAD"]);
    f.call("repo.formatPatch", json!({ "sha": head, "path": patch.to_str().unwrap() }));
    let text = std::fs::read_to_string(&patch).unwrap();
    assert!(text.contains("Subject: [PATCH] second"), "{text}");
}

#[test]
fn stash_push_apply_drop_pop() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "base");
    let e = f.call_err("repo.stashPush", json!({}));
    assert_eq!(e.code(), "invalid_params", "nothing to stash");

    write(&f.repo, "a.txt", "changed");
    write(&f.repo, "new.txt", "untracked");
    f.call("repo.stashPush", json!({ "message": "mi stash" }));
    let st = f.call("repo.status", json!({}));
    assert_eq!(st["unstaged"].as_array().unwrap().len(), 0, "untracked files stashed too");
    let stashes = f.call("repo.refs", json!({}))["stashes"].clone();
    assert!(stashes[0]["message"].as_str().unwrap().contains("mi stash"));

    f.call("repo.stash", json!({ "op": "apply", "selector": "stash@{0}" }));
    assert!(f.repo.join("new.txt").exists());
    assert_eq!(f.call("repo.refs", json!({}))["stashes"].as_array().unwrap().len(), 1);
    f.call("repo.stash", json!({ "op": "drop", "selector": "stash@{0}" }));
    assert_eq!(f.call("repo.refs", json!({}))["stashes"].as_array().unwrap().len(), 0);

    f.call("repo.discard", json!({ "paths": ["a.txt", "new.txt"] }));
    write(&f.repo, "a.txt", "again");
    f.call("repo.stashPush", json!({}));
    f.call("repo.stash", json!({ "op": "pop" }));
    assert_eq!(std::fs::read_to_string(f.repo.join("a.txt")).unwrap(), "again");
    assert_eq!(f.call("repo.refs", json!({}))["stashes"].as_array().unwrap().len(), 0);

    let e = f.call_err("repo.stash", json!({ "op": "pop", "selector": "stash@{0}; rm -rf" }));
    assert_eq!(e.code(), "invalid_params");
    let e = f.call_err("repo.stash", json!({ "op": "clear" }));
    assert_eq!(e.code(), "invalid_params");
}

fn numbered(n: usize, edits: &[(usize, &str)]) -> String {
    (1..=n)
        .map(|i| edits.iter().find(|(l, _)| *l == i).map(|(_, t)| t.to_string()).unwrap_or(format!("line {i}")))
        .map(|l| l + "\n")
        .collect()
}

fn hunks(f: &Fixture, path: &str, kind: &str) -> Vec<Value> {
    f.call("repo.diff", json!({ "path": path, "kind": kind }))["hunks"].as_array().unwrap().clone()
}

#[test]
fn stage_unstage_and_discard_hunks() {
    let f = Fixture::new();
    f.commit_file("f.txt", &numbered(30, &[]), "base");
    // two separate hunks: line 2 and line 25
    write(&f.repo, "f.txt", &numbered(30, &[(2, "TWO"), (25, "TWENTY-FIVE")]));
    assert_eq!(hunks(&f, "f.txt", "unstaged").len(), 2);

    f.call("repo.patchLines", json!({ "path": "f.txt", "action": "stage", "hunk": 0 }));
    let staged = hunks(&f, "f.txt", "staged");
    assert_eq!(staged.len(), 1);
    assert!(staged[0]["lines"].as_array().unwrap().iter().any(|l| l["text"] == "TWO"));
    assert_eq!(hunks(&f, "f.txt", "unstaged").len(), 1, "the other hunk stays unstaged");

    f.call("repo.patchLines", json!({ "path": "f.txt", "action": "unstage", "hunk": 0 }));
    assert_eq!(hunks(&f, "f.txt", "staged").len(), 0);
    assert_eq!(hunks(&f, "f.txt", "unstaged").len(), 2);

    // discard only the second hunk from the working tree
    f.call("repo.patchLines", json!({ "path": "f.txt", "action": "discard", "hunk": 1 }));
    let content = std::fs::read_to_string(f.repo.join("f.txt")).unwrap();
    assert!(content.contains("TWO\n") && content.contains("line 25\n") && !content.contains("TWENTY-FIVE"));
}

#[test]
fn stage_selected_lines_only() {
    let f = Fixture::new();
    f.commit_file("f.txt", &numbered(6, &[]), "base");
    write(&f.repo, "f.txt", &numbered(6, &[(3, "THREE"), (4, "FOUR")]));
    let h = &hunks(&f, "f.txt", "unstaged")[0];
    let lines = h["lines"].as_array().unwrap();
    // pick the "-line 3" and "+THREE" rows only
    let pick: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l["text"] == "line 3" && l["kind"] == "del" || l["text"] == "THREE")
        .map(|(i, _)| i)
        .collect();
    assert_eq!(pick.len(), 2);
    f.call("repo.patchLines", json!({ "path": "f.txt", "action": "stage", "hunk": 0, "lines": pick }));
    let index = git(&f.repo, &["show", ":f.txt"]);
    assert!(index.contains("THREE") && index.contains("line 4") && !index.contains("FOUR"), "{index}");
    let e = f.call_err("repo.patchLines", json!({ "path": "f.txt", "action": "stage", "hunk": 9 }));
    assert_eq!(e.code(), "invalid_params");
}

#[test]
fn stage_part_of_a_new_file() {
    let f = Fixture::new();
    f.commit_file("a.txt", "a\n", "base");
    write(&f.repo, "new.txt", "keep 1\nkeep 2\nlater\n");
    let d = f.call("repo.diff", json!({ "path": "new.txt", "kind": "unstaged", "status": "?" }));
    assert_eq!(d["additions"], 3);
    f.call("repo.patchLines", json!({ "path": "new.txt", "action": "stage", "hunk": 0, "lines": [0, 1] }));
    assert_eq!(git(&f.repo, &["show", ":new.txt"]), "keep 1\nkeep 2");
    let st = f.call("repo.status", json!({}));
    assert_eq!(st["staged"][0]["path"], "new.txt");
    assert_eq!(st["unstaged"][0]["path"], "new.txt");
}

#[test]
fn file_history_follows_renames_and_blame() {
    let f = Fixture::new();
    f.commit_file("old.txt", "one\ntwo\n", "add file");
    git(&f.repo, &["mv", "old.txt", "new.txt"]);
    git(&f.repo, &["commit", "-qm", "rename file"]);
    std::process::Command::new("git")
        .current_dir(&f.repo)
        .args(["-c", "user.name=Bob", "-c", "user.email=bob@example.com", "commit", "-qam", "edit"])
        .output()
        .unwrap();
    write(&f.repo, "new.txt", "one\nTWO\n");
    std::process::Command::new("git")
        .current_dir(&f.repo)
        .args(["-c", "user.name=Bob", "-c", "user.email=bob@example.com", "commit", "-qam", "bob edits"])
        .output()
        .unwrap();

    let h = f.call("repo.fileHistory", json!({ "path": "new.txt" }));
    let subjects: Vec<&str> = h.as_array().unwrap().iter().map(|c| c["subject"].as_str().unwrap()).collect();
    assert_eq!(subjects, vec!["bob edits", "rename file", "add file"]);
    assert_eq!(h[1]["status"], "R");
    assert_eq!(h[1]["oldPath"], "old.txt");
    assert_eq!(h[2]["path"], "old.txt");

    let b = f.call("repo.blame", json!({ "path": "new.txt" }));
    let lines = b["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 2);
    let a1 = &b["commits"][lines[0]["sha"].as_str().unwrap()];
    let a2 = &b["commits"][lines[1]["sha"].as_str().unwrap()];
    assert_eq!(a1["author"], "Test User");
    assert_eq!(a2["author"], "Bob");
    assert_eq!(lines[1]["text"], "TWO");
}

#[test]
fn staging_part_of_a_replacement_keeps_line_order() {
    // the user's real case: two consecutive lines replaced, stage only the first pair
    let f = Fixture::new();
    f.commit_file("n.md", &numbered(6, &[]), "base");
    write(&f.repo, "n.md", &numbered(6, &[(2, "LINE TWO"), (3, "line three new")]));
    let h = &hunks(&f, "n.md", "unstaged")[0];
    let lines = h["lines"].as_array().unwrap();
    let pick: Vec<usize> = lines.iter().enumerate()
        .filter(|(_, l)| (l["kind"] == "del" && l["text"] == "line 2") || l["text"] == "LINE TWO")
        .map(|(i, _)| i).collect();
    f.call("repo.patchLines", json!({ "path": "n.md", "action": "stage", "hunk": 0, "lines": pick }));
    assert_eq!(git(&f.repo, &["show", ":n.md"]), "line 1\nLINE TWO\nline 3\nline 4\nline 5\nline 6");
    // and unstage it again line by line
    let h = &hunks(&f, "n.md", "staged")[0];
    let all: Vec<usize> = (0..h["lines"].as_array().unwrap().len()).collect();
    f.call("repo.patchLines", json!({ "path": "n.md", "action": "unstage", "hunk": 0, "lines": all }));
    assert_eq!(hunks(&f, "n.md", "staged").len(), 0);
}

fn subjects(f: &Fixture, n: usize) -> Vec<String> {
    git(&f.repo, &["log", &format!("-{n}"), "--format=%s"]).lines().map(str::to_string).collect()
}

#[test]
fn interactive_rebase_reorder_reword_squash_fixup_drop() {
    let f = Fixture::new();
    f.commit_file("base.txt", "b", "base");
    let base = git(&f.repo, &["rev-parse", "HEAD"]);
    for (file, msg) in [("a.txt", "A"), ("b.txt", "B"), ("c.txt", "C"), ("d.txt", "D"), ("e.txt", "E")] {
        f.commit_file(file, msg, msg);
    }
    let todo = f.call("repo.rebaseTodo", json!({ "base": base }));
    let shas: Vec<String> = todo.as_array().unwrap().iter().map(|c| c["sha"].as_str().unwrap().to_string()).collect();
    assert_eq!(todo[0]["subject"], "A", "oldest first");
    assert_eq!(todo[0]["pushed"], false);

    // new order: C, A (reworded), B squashed into A, D dropped, E fixup into B/A
    let steps = json!([
        { "sha": shas[2], "action": "pick" },
        { "sha": shas[0], "action": "reword", "message": "A reescrito" },
        { "sha": shas[1], "action": "squash", "message": "A y B juntos" },
        { "sha": shas[3], "action": "drop" },
        { "sha": shas[4], "action": "fixup" },
    ]);
    f.call("repo.rebaseInteractive", json!({ "base": base, "steps": steps }));
    assert_eq!(subjects(&f, 3), vec!["A y B juntos", "C", "base"]);
    for kept in ["a.txt", "b.txt", "c.txt", "e.txt"] {
        assert!(f.repo.join(kept).exists(), "{kept}");
    }
    assert!(!f.repo.join("d.txt").exists(), "dropped");
    assert!(f.call("repo.status", json!({})).get("operation").is_none());

    // invalid plans
    let base2 = git(&f.repo, &["rev-parse", "HEAD~1"]);
    let head = git(&f.repo, &["rev-parse", "HEAD"]);
    let e = f.call_err("repo.rebaseInteractive", json!({ "base": base2, "steps": [{ "sha": head, "action": "squash" }] }));
    assert_eq!(e.code(), "invalid_params", "first commit cannot be squashed");
    let e = f.call_err("repo.rebaseInteractive", json!({ "base": base2, "steps": [] }));
    assert_eq!(e.code(), "invalid_params", "plan must cover the range");
}

#[test]
fn interactive_rebase_refuses_merges_and_keeps_local_changes() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "base");
    let base = git(&f.repo, &["rev-parse", "HEAD"]);
    git(&f.repo, &["switch", "-q", "-c", "side"]);
    f.commit_file("s.txt", "s", "side");
    git(&f.repo, &["switch", "-q", "main"]);
    f.commit_file("m.txt", "m", "main");
    git(&f.repo, &["merge", "-q", "--no-ff", "-m", "merge side", "side"]);
    let e = f.call_err("repo.rebaseTodo", json!({ "base": base }));
    assert_eq!(e.code(), "invalid_params");

    let f = Fixture::new();
    f.commit_file("a.txt", "1", "base");
    let base = git(&f.repo, &["rev-parse", "HEAD"]);
    f.commit_file("b.txt", "1", "one");
    f.commit_file("c.txt", "1", "two");
    write(&f.repo, "a.txt", "local edit");
    let shas: Vec<String> = f.call("repo.rebaseTodo", json!({ "base": base })).as_array().unwrap()
        .iter().map(|c| c["sha"].as_str().unwrap().to_string()).collect();
    f.call("repo.rebaseInteractive", json!({ "base": base, "steps": [
        { "sha": shas[1], "action": "pick" }, { "sha": shas[0], "action": "pick" } ] }));
    assert_eq!(subjects(&f, 2), vec!["one", "two"]);
    assert_eq!(std::fs::read_to_string(f.repo.join("a.txt")).unwrap(), "local edit", "autostash kept local work");
}

#[test]
fn conflict_file_resolve_with_content_or_side() {
    let f = Fixture::new();
    f.commit_file("a.txt", "top\nmiddle\nbottom\n", "base");
    git(&f.repo, &["switch", "-q", "-c", "feature"]);
    f.commit_file("a.txt", "top\nTHEIRS\nbottom\n", "feature edit");
    f.commit_file("b.txt", "feature b\n", "feature b");
    git(&f.repo, &["switch", "-q", "main"]);
    f.commit_file("a.txt", "top\nOURS\nbottom\n", "main edit");
    f.commit_file("b.txt", "main b\n", "main b");
    let _ = f.call_err("repo.merge", json!({ "ref": "feature" }));

    let cf = f.call("repo.conflictFile", json!({ "path": "a.txt" }));
    assert_eq!(cf["binary"], false);
    assert_eq!(cf["oursLabel"], "HEAD");
    assert_eq!(cf["theirsLabel"], "feature");
    let chunks = cf["chunks"].as_array().unwrap();
    assert_eq!(chunks[0], json!({ "kind": "common", "lines": ["top"] }));
    assert_eq!(chunks[1]["kind"], "conflict");
    assert_eq!(chunks[1]["ours"], json!(["OURS"]));
    assert_eq!(chunks[1]["theirs"], json!(["THEIRS"]));
    assert_eq!(cf["trailingNewline"], true);

    f.call("repo.resolveFile", json!({ "path": "a.txt", "content": "top\nOURS\nTHEIRS\nbottom\n" }));
    f.call("repo.resolveSide", json!({ "path": "b.txt", "side": "theirs" }));
    let st = f.call("repo.status", json!({}));
    assert_eq!(st["conflicted"].as_array().unwrap().len(), 0);
    assert_eq!(std::fs::read_to_string(f.repo.join("b.txt")).unwrap(), "feature b\n");
    f.call("repo.operation", json!({ "action": "continue" }));
    assert_eq!(std::fs::read_to_string(f.repo.join("a.txt")).unwrap(), "top\nOURS\nTHEIRS\nbottom\n");

    let e = f.call_err("repo.conflictFile", json!({ "path": "a.txt" }));
    assert_eq!(e.code(), "invalid_params", "no longer in conflict");
}

fn undo_state(f: &Fixture) -> Value {
    f.call("repo.undoState", json!({}))
}

#[test]
fn undo_and_redo_commit_cherry_pick_and_checkout() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "base");
    let base = git(&f.repo, &["rev-parse", "HEAD"]);
    assert_eq!(undo_state(&f)["undo"], Value::Null);

    write(&f.repo, "a.txt", "2");
    f.call("repo.stageAll", json!({}));
    f.call("repo.commitCreate", json!({ "message": "segundo" }));
    assert_eq!(undo_state(&f)["undo"], "commit “segundo”");
    assert_eq!(f.call("repo.undo", json!({}))["label"], "commit “segundo”");
    assert_eq!(git(&f.repo, &["rev-parse", "HEAD"]), base);
    assert_eq!(f.call("repo.status", json!({}))["staged"][0]["path"], "a.txt", "undo commit keeps changes staged");
    assert_eq!(undo_state(&f)["redo"], "commit “segundo”");
    f.call("repo.redo", json!({}));
    assert_eq!(subjects(&f, 1), vec!["segundo"]);
    assert_eq!(f.call("repo.status", json!({}))["staged"].as_array().unwrap().len(), 0);

    git(&f.repo, &["switch", "-q", "-c", "side", &base]);
    f.commit_file("s.txt", "s", "side work");
    let side = git(&f.repo, &["rev-parse", "HEAD"]);
    f.call("repo.checkout", json!({ "ref": "main" }));
    f.call("repo.cherryPick", json!({ "sha": side }));
    assert!(f.repo.join("s.txt").exists());
    f.call("repo.undo", json!({})); // cherry-pick
    assert!(!f.repo.join("s.txt").exists());
    f.call("repo.undo", json!({})); // checkout
    assert_eq!(git(&f.repo, &["symbolic-ref", "--short", "HEAD"]), "side");

    // redoing a checkout is still safe after an outside commit on that branch
    f.commit_file("x.txt", "x", "outside commit on side");
    assert_eq!(f.call("repo.redo", json!({}))["label"], "checkout of main");
    // but main moves outside GitOcean: redoing the cherry-pick must refuse, not guess
    f.commit_file("y.txt", "y", "outside commit on main");
    let e = f.call_err("repo.redo", json!({}));
    assert_eq!(e.code(), "invalid_params", "{e}");
    assert!(e.to_string().contains("changed"), "{e}");
}

#[test]
fn undo_branches_tags_and_stashes() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "base");
    let head = git(&f.repo, &["rev-parse", "HEAD"]);

    f.call("repo.branchCreate", json!({ "name": "nueva", "checkout": true }));
    f.call("repo.undo", json!({}));
    assert_eq!(git(&f.repo, &["symbolic-ref", "--short", "HEAD"]), "main");
    assert!(git(&f.repo, &["branch", "--list", "nueva"]).is_empty());
    f.call("repo.redo", json!({}));
    assert!(!git(&f.repo, &["branch", "--list", "nueva"]).is_empty());

    git(&f.repo, &["switch", "-q", "main"]);
    f.call("repo.branchDelete", json!({ "name": "nueva" }));
    f.call("repo.undo", json!({}));
    assert_eq!(git(&f.repo, &["rev-parse", "nueva"]), head);

    f.call("repo.tagCreate", json!({ "name": "v1", "sha": head, "message": "anotado" }));
    f.call("repo.tagDelete", json!({ "name": "v1" }));
    f.call("repo.undo", json!({}));
    assert_eq!(git(&f.repo, &["cat-file", "-t", "v1"]), "tag", "annotated tag restored as annotated");
    f.call("repo.undo", json!({}));
    assert!(git(&f.repo, &["tag", "--list", "v1"]).is_empty());

    write(&f.repo, "a.txt", "dirty");
    f.call("repo.stashPush", json!({ "message": "wip" }));
    f.call("repo.undo", json!({}));
    assert_eq!(std::fs::read_to_string(f.repo.join("a.txt")).unwrap(), "dirty");
    f.call("repo.redo", json!({}));
    assert_eq!(std::fs::read_to_string(f.repo.join("a.txt")).unwrap(), "1");
    f.call("repo.stash", json!({ "op": "drop", "selector": "stash@{0}" }));
    assert_eq!(f.call("repo.refs", json!({}))["stashes"].as_array().unwrap().len(), 0);
    f.call("repo.undo", json!({}));
    let stashes = f.call("repo.refs", json!({}))["stashes"].clone();
    assert_eq!(stashes.as_array().unwrap().len(), 1, "dropped stash restored");
}

#[test]
fn pull_when_upstream_adds_a_file_you_have_untracked() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1\n", "base");
    let other = with_remote(&f);
    write(&other, "notes.txt", "from upstream\n");
    git(&other, &["add", "notes.txt"]);
    git(&other, &["commit", "-qm", "add notes"]);
    git(&other, &["push", "-q", "origin", "main"]);
    write(&f.repo, "notes.txt", "mine\n");
    write(&f.repo, "a.txt", "local edit\n");
    f.call("repo.fetch", json!({}));

    let r = f.call("repo.pull", json!({}));
    assert_eq!(r, json!({ "stashed": true, "conflicts": [], "overlaps": ["notes.txt"] }));
    assert_eq!(read(&f, "a.txt"), "local edit\n");
    assert_eq!(read(&f, "notes.txt"), "mine\n", "your version over theirs");
    assert_eq!(git(&f.repo, &["show", "HEAD:notes.txt"]), "from upstream", "theirs is in HEAD");
    assert_eq!(stashes(&f), 0, "everything is back: no stash left");
}
