//! Pull requests against a fake GitHub / GitLab API (tiny_http on 127.0.0.1) and
//! real git repositories. The remotes say github.com / gitlab.com, but
//! `url.<local>.insteadOf` sends git's own traffic to a local bare repository.

use gitocean_core::forge::Forge;
use gitocean_core::rpc::Core;
use gitocean_core::secrets::Secrets;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, Once};

static ENV: Once = Once::new();

fn isolate_git_config() {
    ENV.call_once(|| {
        let dir = std::env::temp_dir().join(format!("gitocean-forge-gitconfig-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("gitconfig");
        std::fs::write(
            &cfg,
            "[user]\n\tname = Test User\n\temail = test@example.com\n\
             [init]\n\tdefaultBranch = main\n[commit]\n\tgpgsign = false\n[core]\n\thooksPath = /dev/null\n",
        )
        .unwrap();
        std::env::set_var("GIT_CONFIG_GLOBAL", &cfg);
        std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    });
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").current_dir(dir).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn commit(dir: &Path, file: &str, msg: &str) {
    std::fs::write(dir.join(file), msg).unwrap();
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", msg]);
}

// ---------------------------------------------------------------- fake API

#[derive(Debug, Clone)]
struct Hit {
    method: String,
    url: String,
    auth: Option<String>,
    private_token: Option<String>,
    body: Value,
}

type Route = Box<dyn Fn(&str, &str, &Value) -> (u16, Value) + Send + Sync>;

struct FakeApi {
    url: String,
    hits: Arc<Mutex<Vec<Hit>>>,
}

impl FakeApi {
    fn start(route: Route) -> Self {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.server_addr().to_ip().unwrap());
        let hits = Arc::new(Mutex::new(Vec::new()));
        let log = hits.clone();
        std::thread::spawn(move || {
            for mut req in server.incoming_requests() {
                let mut raw = String::new();
                let _ = req.as_reader().read_to_string(&mut raw);
                let body: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
                let header = |name: &'static str| {
                    req.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.to_string())
                };
                let hit = Hit {
                    method: req.method().to_string(),
                    url: req.url().to_string(),
                    auth: header("Authorization"),
                    private_token: header("PRIVATE-TOKEN"),
                    body: body.clone(),
                };
                let (status, out) = route(&hit.method, &hit.url, &body);
                log.lock().unwrap().push(hit);
                let resp = tiny_http::Response::from_string(out.to_string())
                    .with_status_code(status)
                    .with_header("content-type: application/json".parse::<tiny_http::Header>().unwrap());
                let _ = req.respond(resp);
            }
        });
        Self { url, hits }
    }

    fn hits(&self) -> Vec<Hit> {
        self.hits.lock().unwrap().clone()
    }
}

// ---------------------------------------------------------------- fixture

struct Fx {
    _tmp: tempfile::TempDir,
    repo: PathBuf,
    bare: PathBuf,
    secrets: PathBuf,
    core: Core,
}

impl Fx {
    /// A work tree whose `origin` is `remote_url`, really backed by a local bare repo.
    fn new(remote_url: &str, api: &FakeApi) -> Self {
        isolate_git_config();
        let tmp = tempfile::tempdir().unwrap();
        let bare = tmp.path().join("server.git");
        let repo = tmp.path().join("work");
        std::fs::create_dir_all(&repo).unwrap();
        git(tmp.path(), &["init", "-q", "--bare", bare.to_str().unwrap()]);
        git(&repo, &["init", "-q"]);
        commit(&repo, "readme.md", "Inicio");
        git(&repo, &["remote", "add", "origin", remote_url]);
        git(&repo, &["config", &format!("url.{}.insteadOf", bare.display()), remote_url]);
        git(&repo, &["push", "-q", "-u", "origin", "main"]);
        git(&repo, &["remote", "set-head", "origin", "main"]);
        let secrets = tmp.path().join("secrets.json");
        let forge = Forge::new(Secrets::File(secrets.clone()), Some(api.url.clone()), false);
        let core = Core::new(tmp.path().join("cfg"), None).with_forge(forge);
        Self { _tmp: tmp, repo, bare, secrets, core }
    }

    fn call(&self, method: &str, mut params: Value) -> Result<Value, Value> {
        params["repo"] = json!(self.repo.display().to_string());
        let out = self.core.call_json(method, params);
        match out.get("ok") {
            Some(v) => Ok(v.clone()),
            None => Err(out["error"].clone()),
        }
    }

    fn save_token(&self, host: &str, token: &str) {
        Secrets::File(self.secrets.clone()).set(host, token).unwrap();
    }
}

fn github_pr(number: u64, branch: &str, fork: bool) -> Value {
    json!({
        "number": number,
        "title": format!("PR {number}"),
        "user": { "login": "ana" },
        "state": "open",
        "draft": number == 2,
        "merged_at": null,
        "head": { "ref": branch, "sha": "abc123", "repo": { "full_name": if fork { "someone/widgets" } else { "acme/widgets" } } },
        "base": { "ref": "main" },
        "html_url": format!("https://github.com/acme/widgets/pull/{number}"),
        "created_at": "2024-03-05T10:20:30Z",
        "updated_at": "2024-03-06T10:20:30Z",
        "labels": [{ "name": "bug" }],
        "body": "Arregla el cierre.",
        "additions": 10, "deletions": 2, "changed_files": 3, "commits": 1, "comments": 2, "review_comments": 1,
        "mergeable": true
    })
}

const GH: &str = "https://github.com/acme/widgets.git";

#[test]
fn github_info_list_and_detail() {
    let api = FakeApi::start(Box::new(|_, url, _| match url {
        u if u.starts_with("/repos/acme/widgets/pulls?") => (200, json!([github_pr(1, "feat/a", false), github_pr(2, "feat/b", true)])),
        "/repos/acme/widgets/pulls/1" => (200, github_pr(1, "feat/a", false)),
        u if u.contains("/check-runs") => (200, json!({ "check_runs": [
            { "status": "completed", "conclusion": "success" },
            { "status": "completed", "conclusion": "failure" },
            { "status": "in_progress", "conclusion": null }
        ] })),
        u if u.ends_with("/status") => (200, json!({ "statuses": [{ "state": "success" }] })),
        u if u.contains("/reviews") => (200, json!([{ "user": { "login": "luis" }, "state": "APPROVED" }])),
        _ => (404, json!({ "message": "Not Found" })),
    }));
    let fx = Fx::new(GH, &api);

    let info = fx.call("forge.info", json!({})).unwrap();
    assert_eq!(info["kind"], "github");
    assert_eq!(info["path"], "acme/widgets");
    assert_eq!(info["webUrl"], "https://github.com/acme/widgets");
    assert_eq!(info["auth"], Value::Null, "no saved token and gh disabled");

    // public repo: listing works without credentials
    let prs = fx.call("forge.prs", json!({})).unwrap();
    assert_eq!(prs.as_array().unwrap().len(), 2);
    assert_eq!(prs[0]["headBranch"], "feat/a");
    assert_eq!(prs[0]["fromFork"], false);
    assert_eq!(prs[1]["fromFork"], true);
    assert_eq!(prs[1]["draft"], true);
    assert_eq!(prs[0]["updated"], 1_709_720_430);
    assert_eq!(prs[0]["labels"], json!(["bug"]));
    assert!(api.hits()[0].auth.is_none());

    fx.save_token("github.com", "tok-123");
    assert_eq!(fx.call("forge.info", json!({})).unwrap()["auth"], "saved");
    let d = fx.call("forge.pr", json!({ "number": 1 })).unwrap();
    assert_eq!(d["body"], "Arregla el cierre.");
    assert_eq!(d["comments"], 3);
    assert_eq!(d["changedFiles"], "3");
    assert_eq!(d["checks"], json!({ "total": 4, "success": 2, "failure": 1, "pending": 1, "state": "failure" }));
    assert_eq!(d["reviews"], json!([{ "author": "luis", "state": "approved" }]));
    assert!(api.hits().iter().skip(1).all(|h| h.auth.as_deref() == Some("Bearer tok-123")));
}

#[test]
fn private_repo_without_credentials_asks_to_connect() {
    let api = FakeApi::start(Box::new(|_, _, _| (404, json!({ "message": "Not Found" }))));
    let fx = Fx::new(GH, &api);
    let err = fx.call("forge.prs", json!({})).unwrap_err();
    assert_eq!(err["code"], "auth_required");
    assert_eq!(err["detail"], "github.com");
    // with a token, the same 404 is a real error
    fx.save_token("github.com", "tok");
    assert_eq!(fx.call("forge.prs", json!({})).unwrap_err()["code"], "forge_error");
}

#[test]
fn connect_checks_the_token_before_saving_it() {
    let api = FakeApi::start(Box::new(|_, url, _| match url {
        "/user" => (200, json!({ "login": "ana" })),
        _ => (404, json!({})),
    }));
    let fx = Fx::new(GH, &api);
    assert_eq!(fx.call("forge.connect", json!({ "token": "  good  " })).unwrap()["login"], "ana");
    assert_eq!(api.hits()[0].auth.as_deref(), Some("Bearer good"));
    assert_eq!(Secrets::File(fx.secrets.clone()).get("github.com").as_deref(), Some("good"));
    fx.call("forge.disconnect", json!({})).unwrap();
    assert_eq!(Secrets::File(fx.secrets.clone()).get("github.com"), None);

    let bad = FakeApi::start(Box::new(|_, _, _| (401, json!({ "message": "Bad credentials" }))));
    let fx = Fx::new(GH, &bad);
    assert_eq!(fx.call("forge.connect", json!({ "token": "bad" })).unwrap_err()["code"], "auth_required");
    assert_eq!(Secrets::File(fx.secrets.clone()).get("github.com"), None, "a rejected token is not saved");
}

#[test]
fn create_pushes_the_branch_then_opens_the_pr() {
    let api = FakeApi::start(Box::new(|method, url, body| match (method, url) {
        ("POST", "/repos/acme/widgets/pulls") if body["head"] == "feat/login" => {
            (201, github_pr(42, "feat/login", false))
        }
        _ => (422, json!({ "message": "Validation Failed", "errors": [{ "message": "A pull request already exists for acme:feat/login." }] })),
    }));
    let fx = Fx::new(GH, &api);
    fx.save_token("github.com", "tok");
    std::fs::create_dir_all(fx.repo.join(".github")).unwrap();
    std::fs::write(fx.repo.join(".github/pull_request_template.md"), "## Qué cambia\n").unwrap();
    git(&fx.repo, &["switch", "-q", "-c", "feat/login"]);
    commit(&fx.repo, "login.txt", "Añade login");

    let d = fx.call("forge.prDefaults", json!({ "branch": "feat/login" })).unwrap();
    assert_eq!(d["base"], "main");
    assert_eq!(d["title"], "Añade login", "one commit: its subject");
    assert_eq!(d["needsPush"], true);
    assert_eq!(d["commits"], 1);
    assert_eq!(d["body"], "## Qué cambia\n");

    let pr = fx
        .call("forge.createPr", json!({ "head": "feat/login", "base": "main", "title": "Añade login", "body": "Hola", "draft": true, "push": true }))
        .unwrap();
    assert_eq!(pr["number"], 42);
    let post = api.hits().into_iter().find(|h| h.method == "POST").unwrap();
    assert_eq!(post.body, json!({ "title": "Añade login", "head": "feat/login", "base": "main", "body": "Hola", "draft": true }));
    // the branch reached the server and tracks it now
    assert!(git(&fx.bare, &["branch", "--list", "feat/login"]).contains("feat/login"));
    assert_eq!(git(&fx.repo, &["rev-parse", "--abbrev-ref", "feat/login@{upstream}"]), "origin/feat/login");
    assert_eq!(fx.call("forge.prDefaults", json!({ "branch": "feat/login" })).unwrap()["needsPush"], false);

    // a second time GitHub refuses: its explanation reaches the user
    let err = fx
        .call("forge.createPr", json!({ "head": "feat/other", "base": "main", "title": "x" }))
        .unwrap_err();
    assert_eq!(err["code"], "forge_error");
    assert!(err["message"].as_str().unwrap().contains("already exists"));
}

#[test]
fn creating_needs_credentials() {
    let api = FakeApi::start(Box::new(|_, _, _| (500, json!({}))));
    let fx = Fx::new(GH, &api);
    let err = fx.call("forge.createPr", json!({ "head": "main", "base": "main", "title": "x" })).unwrap_err();
    assert_eq!(err["code"], "auth_required");
    assert!(api.hits().is_empty(), "nothing is sent without a token");
}

#[test]
fn checkout_same_repo_and_fork_prs_with_undo() {
    let api = FakeApi::start(Box::new(|_, _, _| (404, json!({}))));
    let fx = Fx::new(GH, &api);
    // a branch on the server that is not local yet
    git(&fx.repo, &["switch", "-q", "-c", "feat/server"]);
    commit(&fx.repo, "s.txt", "En el servidor");
    git(&fx.repo, &["push", "-q", "origin", "feat/server"]);
    git(&fx.repo, &["switch", "-q", "main"]);
    git(&fx.repo, &["branch", "-q", "-D", "feat/server"]);
    git(&fx.repo, &["branch", "-q", "-r", "-d", "origin/feat/server"]);
    // a fork PR only exists as refs/pull/7/head on the server
    let main_sha = git(&fx.repo, &["rev-parse", "main"]);
    let fork_sha = git(&fx.repo, &["commit-tree", "-p", &main_sha, "-m", "Desde un fork", &format!("{main_sha}^{{tree}}")]);
    git(&fx.repo, &["push", "-q", "origin", &format!("{fork_sha}:refs/pull/7/head")]);

    let r = fx.call("forge.checkoutPr", json!({ "number": 3, "headBranch": "feat/server", "fromFork": false })).unwrap();
    assert_eq!(r["branch"], "feat/server");
    assert_eq!(git(&fx.repo, &["rev-parse", "--abbrev-ref", "HEAD"]), "feat/server");
    assert_eq!(git(&fx.repo, &["rev-parse", "--abbrev-ref", "feat/server@{upstream}"]), "origin/feat/server");

    let r = fx.call("forge.checkoutPr", json!({ "number": 7, "headBranch": "patch-1", "fromFork": true })).unwrap();
    assert_eq!(r["branch"], "pr/7");
    assert_eq!(git(&fx.repo, &["rev-parse", "HEAD"]), fork_sha);
    // again while on it: fast-forward instead of failing
    fx.call("forge.checkoutPr", json!({ "number": 7, "headBranch": "patch-1", "fromFork": true })).unwrap();

    let undo = fx.call("repo.undoState", json!({})).unwrap();
    assert_eq!(undo["undo"], "checkout of PR #7");
    fx.call("repo.undo", json!({})).unwrap();
    assert_eq!(git(&fx.repo, &["rev-parse", "--abbrev-ref", "HEAD"]), "feat/server");
}

#[test]
fn gitlab_merge_requests() {
    let api = FakeApi::start(Box::new(|method, url, body| match (method, url) {
        ("GET", u) if u.starts_with("/projects/grupo%2Fsub%2Fapp/merge_requests?") => (200, json!([{
            "iid": 5, "title": "Draft: Nuevo menú", "author": { "username": "eva" }, "state": "opened", "draft": true,
            "source_branch": "feat/menu", "target_branch": "main", "sha": "def456",
            "source_project_id": 9, "target_project_id": 9,
            "web_url": "https://gitlab.com/grupo/sub/app/-/merge_requests/5",
            "created_at": "2024-03-05T10:20:30.000Z", "updated_at": "2024-03-05T12:20:30.000+02:00", "labels": ["ui"]
        }])),
        ("GET", "/projects/grupo%2Fsub%2Fapp/merge_requests/5") => (200, json!({
            "iid": 5, "title": "Nuevo menú", "author": { "username": "eva" }, "state": "opened",
            "source_branch": "feat/menu", "target_branch": "main", "sha": "def456",
            "source_project_id": 9, "target_project_id": 12, "description": "Menú lateral",
            "changes_count": "1000+", "user_notes_count": 4, "head_pipeline": { "status": "running" },
            "detailed_merge_status": "mergeable"
        })),
        ("GET", u) if u.ends_with("/approvals") => (200, json!({ "approved_by": [{ "user": { "username": "luis" } }] })),
        ("POST", "/projects/grupo%2Fsub%2Fapp/merge_requests") => (201, json!({
            "iid": 6, "title": body["title"], "author": { "username": "ana" }, "state": "opened",
            "source_branch": body["source_branch"], "target_branch": body["target_branch"], "sha": "x",
            "source_project_id": 9, "target_project_id": 9, "web_url": "https://gitlab.com/grupo/sub/app/-/merge_requests/6"
        })),
        _ => (404, json!({ "message": "404 Not Found" })),
    }));
    let fx = Fx::new("git@gitlab.com:grupo/sub/app.git", &api);
    assert_eq!(fx.call("forge.info", json!({})).unwrap()["kind"], "gitlab");
    // GitLab has no anonymous mode here: ask for a token first
    assert_eq!(fx.call("forge.prs", json!({})).unwrap_err()["code"], "auth_required");
    assert!(api.hits().is_empty());

    fx.save_token("gitlab.com", "glpat-x");
    let prs = fx.call("forge.prs", json!({})).unwrap();
    assert_eq!(prs[0]["number"], 5);
    assert_eq!(prs[0]["state"], "open");
    assert_eq!(prs[0]["draft"], true);
    assert_eq!(prs[0]["fromFork"], false);
    assert_eq!(prs[0]["created"], prs[0]["updated"]);
    assert_eq!(api.hits()[0].private_token.as_deref(), Some("glpat-x"));

    let d = fx.call("forge.pr", json!({ "number": 5 })).unwrap();
    assert_eq!(d["fromFork"], true);
    assert_eq!(d["changedFiles"], "1000+");
    assert_eq!(d["mergeable"], true);
    assert_eq!(d["checks"]["state"], "pending");
    assert_eq!(d["reviews"], json!([{ "author": "luis", "state": "approved" }]));

    let created = fx
        .call("forge.createPr", json!({ "head": "feat/menu", "base": "main", "title": "Menú", "body": "b", "draft": true }))
        .unwrap();
    assert_eq!(created["number"], 6);
    let post = api.hits().into_iter().find(|h| h.method == "POST").unwrap();
    assert_eq!(post.body, json!({ "source_branch": "feat/menu", "target_branch": "main", "title": "Draft: Menú", "description": "b" }));
}

#[test]
fn repos_without_a_forge_remote() {
    let api = FakeApi::start(Box::new(|_, _, _| (500, json!({}))));
    let fx = Fx::new("https://bitbucket.org/acme/widgets.git", &api);
    assert_eq!(fx.call("forge.info", json!({})).unwrap(), Value::Null);
    assert_eq!(fx.call("forge.prs", json!({})).unwrap_err()["code"], "invalid_params");
}
