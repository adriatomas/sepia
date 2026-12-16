//! Pull requests (GitHub) and merge requests (GitLab) of the repository's remote.
//!
//! Only the API of the host the remote already points to is contacted, and only
//! when the UI asks for pull requests. Credentials: a token saved by the user
//! (Keychain), or for GitHub the session of the official `gh` CLI if present.
//! Public GitHub repositories can be listed without any credentials.

use crate::error::{Error, Result};
use crate::repo::Repo;
use crate::secrets::Secrets;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Github,
    Gitlab,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForgeRepo {
    pub kind: Kind,
    pub host: String,
    /// `owner/repo` (GitHub) or `group/subgroup/project` (GitLab).
    pub path: String,
    /// The git remote it was found on (`origin`…).
    pub remote: String,
    pub web_url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub author: String,
    /// `open`, `closed` or `merged`
    pub state: String,
    pub draft: bool,
    pub head_branch: String,
    pub head_sha: String,
    /// The branch lives in another repository (a fork): check it out by PR ref.
    pub from_fork: bool,
    pub base_branch: String,
    pub url: String,
    /// Unix seconds.
    pub created: i64,
    pub updated: i64,
    pub labels: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Checks {
    pub total: u32,
    pub success: u32,
    pub failure: u32,
    pub pending: u32,
    /// `success`, `failure`, `pending` or `none`
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub author: String,
    /// `approved`, `changes_requested` or `commented`
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullDetail {
    #[serde(flatten)]
    pub pr: PullRequest,
    pub body: String,
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
    /// GitLab reports e.g. "1000+": kept as text.
    pub changed_files: Option<String>,
    pub commits: Option<u64>,
    pub comments: Option<u64>,
    pub mergeable: Option<bool>,
    pub checks: Option<Checks>,
    pub reviews: Vec<Review>,
}

#[derive(Debug, Clone)]
pub struct NewPull {
    pub head: String,
    pub base: String,
    pub title: String,
    pub body: String,
    pub draft: bool,
}

// ---------------------------------------------------------------- remotes

/// `git@github.com:o/r.git`, `ssh://git@host:22/o/r.git`, `https://user@host/o/r` → (host, `o/r`).
pub fn parse_remote_url(url: &str) -> Option<(String, String)> {
    let url = url.trim();
    let (host, path) = if let Some((_, rest)) = url.split_once("://") {
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit('@').next()?.split(':').next()?;
        (host, path)
    } else {
        // scp-like `user@host:path`; a local path has no host part
        let (left, path) = url.split_once(':')?;
        if left.contains('/') || left.is_empty() {
            return None;
        }
        (left.rsplit('@').next()?, path)
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path).trim_matches('/');
    if host.is_empty() || !path.contains('/') {
        return None;
    }
    Some((host.to_ascii_lowercase(), path.to_string()))
}

/// Which forge a host is, and its canonical name. SSH aliases such as
/// `github.com-work` (from ~/.ssh/config) and `ssh.github.com` map to github.com.
pub fn classify(host: &str) -> Option<(Kind, String)> {
    if host.starts_with("github.com") || host == "ssh.github.com" {
        Some((Kind::Github, "github.com".into()))
    } else if host.starts_with("gitlab.com") || host == "altssh.gitlab.com" {
        Some((Kind::Gitlab, "gitlab.com".into()))
    } else if host.split('.').next() == Some("github") {
        Some((Kind::Github, host.into())) // GitHub Enterprise: github.company.com
    } else if host.split('.').any(|p| p == "gitlab") {
        Some((Kind::Gitlab, host.into())) // self-hosted GitLab
    } else {
        None
    }
}

/// The GitHub / GitLab project behind the repo's remotes (origin first).
pub fn detect(repo: &Repo) -> Result<Option<ForgeRepo>> {
    let git = repo.git();
    let remotes = git.text(&["remote"])?;
    let mut names: Vec<&str> = remotes.lines().filter(|l| !l.is_empty()).collect();
    names.sort_by_key(|n| match *n {
        "origin" => 0,
        "upstream" => 1,
        _ => 2,
    });
    for name in names {
        // the configured URL, before `insteadOf` rewriting
        let Ok(url) = git.text(&["config", "--get", &format!("remote.{name}.url")]) else { continue };
        let Some((host, path)) = parse_remote_url(&url) else { continue };
        let Some((kind, host)) = classify(&host) else { continue };
        return Ok(Some(ForgeRepo {
            kind,
            web_url: format!("https://{host}/{path}"),
            host,
            path,
            remote: name.to_string(),
        }));
    }
    Ok(None)
}

// ---------------------------------------------------------------- client

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthSource {
    /// A token the user pasted into GitOcean.
    Saved,
    /// The session of the GitHub CLI.
    Gh,
}

#[derive(Clone)]
pub struct Auth {
    token: String,
    pub source: AuthSource,
}

pub struct Forge {
    agent: ureq::Agent,
    /// Base URL used for every host instead of the real API (tests, development).
    api_override: Option<String>,
    use_gh_cli: bool,
    secrets: Secrets,
    gh_tokens: Mutex<HashMap<String, Option<String>>>,
}

impl Forge {
    pub fn new(secrets: Secrets, api_override: Option<String>, use_gh_cli: bool) -> Self {
        let agent = ureq::Agent::config_builder()
            .tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build())
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .user_agent(format!("{}/{}", crate::APP_NAME, crate::APP_VERSION))
            .build()
            .into();
        Self { agent, api_override, use_gh_cli, secrets, gh_tokens: Mutex::new(HashMap::new()) }
    }

    /// `GITOCEAN_FORGE_API` (fake API for development), `GITOCEAN_NO_GH` (ignore
    /// the gh CLI), `GITOCEAN_SECRETS_FILE` (see [`Secrets::from_env`]).
    pub fn from_env(config_dir: &std::path::Path) -> Self {
        Self::new(
            Secrets::from_env(config_dir),
            std::env::var("GITOCEAN_FORGE_API").ok().filter(|s| !s.is_empty()),
            std::env::var_os("GITOCEAN_NO_GH").is_none(),
        )
    }

    fn api(&self, fr: &ForgeRepo) -> String {
        if let Some(o) = &self.api_override {
            return o.trim_end_matches('/').to_string();
        }
        match fr.kind {
            Kind::Github if fr.host == "github.com" => "https://api.github.com".into(),
            Kind::Github => format!("https://{}/api/v3", fr.host),
            Kind::Gitlab => format!("https://{}/api/v4", fr.host),
        }
    }

    /// Credentials for the repo's host, without any network access.
    pub fn auth(&self, fr: &ForgeRepo) -> Option<Auth> {
        if let Some(token) = self.secrets.get(&fr.host).filter(|t| !t.is_empty()) {
            return Some(Auth { token, source: AuthSource::Saved });
        }
        if fr.kind == Kind::Github && self.use_gh_cli {
            return self.gh_token(&fr.host).map(|token| Auth { token, source: AuthSource::Gh });
        }
        None
    }

    /// Forget cached `gh` answers (after `gh auth login`, or a rejected token).
    pub fn forget_cached(&self) {
        self.gh_tokens.lock().unwrap().clear();
    }

    fn gh_token(&self, host: &str) -> Option<String> {
        let mut cache = self.gh_tokens.lock().unwrap();
        if let Some(t) = cache.get(host) {
            return t.clone();
        }
        let token = std::process::Command::new("gh")
            .args(["auth", "token", "--hostname", host])
            .env("PATH", crate::git::search_path())
            .env("GH_PROMPT_DISABLED", "1")
            .stdin(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|t| !t.is_empty());
        cache.insert(host.to_string(), token.clone());
        token
    }

    fn send(&self, fr: &ForgeRepo, method: &str, path: &str, auth: Option<&Auth>, body: Option<&Value>) -> Result<Value> {
        let url = format!("{}{}", self.api(fr), path);
        let mut req = ureq::http::Request::builder().method(method).uri(&url);
        req = match fr.kind {
            Kind::Github => req
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28"),
            Kind::Gitlab => req.header("Accept", "application/json"),
        };
        if let Some(a) = auth {
            req = match fr.kind {
                Kind::Github => req.header("Authorization", format!("Bearer {}", a.token)),
                Kind::Gitlab => req.header("PRIVATE-TOKEN", a.token.as_str()),
            };
        }
        let payload = match body {
            Some(b) => {
                req = req.header("Content-Type", "application/json");
                b.to_string()
            }
            None => String::new(),
        };
        let request = req.body(payload).map_err(|e| Error::Internal(e.to_string()))?;
        let mut resp = self
            .agent
            .run(request)
            .map_err(|e| Error::Network(format!("{} ({e})", fr.host)))?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string().unwrap_or_default();
        let json: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if status < 400 {
            return Ok(json);
        }
        if status == 401 || (auth.is_none() && matches!(status, 403 | 404)) {
            if auth.is_some_and(|a| a.source == AuthSource::Gh) {
                self.forget_cached();
            }
            return Err(Error::AuthRequired { host: fr.host.clone() });
        }
        Err(Error::Forge { status, message: api_message(&json, status) })
    }

    fn need_auth(&self, fr: &ForgeRepo) -> Result<Auth> {
        self.auth(fr).ok_or_else(|| Error::AuthRequired { host: fr.host.clone() })
    }

    /// Reads work without credentials on public GitHub repos.
    fn read_auth(&self, fr: &ForgeRepo) -> Result<Option<Auth>> {
        match (self.auth(fr), fr.kind) {
            (Some(a), _) => Ok(Some(a)),
            (None, Kind::Github) => Ok(None),
            (None, Kind::Gitlab) => Err(Error::AuthRequired { host: fr.host.clone() }),
        }
    }

    fn project(fr: &ForgeRepo) -> String {
        match fr.kind {
            Kind::Github => format!("/repos/{}", fr.path),
            Kind::Gitlab => format!("/projects/{}", fr.path.replace('/', "%2F")),
        }
    }

    /// Open pull requests, most recently updated first.
    pub fn list(&self, fr: &ForgeRepo) -> Result<Vec<PullRequest>> {
        let auth = self.read_auth(fr)?;
        let base = Self::project(fr);
        Ok(match fr.kind {
            Kind::Github => {
                let v = self.send(fr, "GET", &format!("{base}/pulls?state=open&sort=updated&direction=desc&per_page=50"), auth.as_ref(), None)?;
                v.as_array().map(|a| a.iter().map(|p| github_pr(p, &fr.path)).collect()).unwrap_or_default()
            }
            Kind::Gitlab => {
                let v = self.send(fr, "GET", &format!("{base}/merge_requests?state=opened&order_by=updated_at&sort=desc&per_page=50"), auth.as_ref(), None)?;
                v.as_array().map(|a| a.iter().map(gitlab_mr).collect()).unwrap_or_default()
            }
        })
    }

    /// One pull request with its description, size, checks and reviews.
    pub fn detail(&self, fr: &ForgeRepo, number: u64) -> Result<PullDetail> {
        let auth = self.read_auth(fr)?;
        let a = auth.as_ref();
        let base = Self::project(fr);
        match fr.kind {
            Kind::Github => {
                let v = self.send(fr, "GET", &format!("{base}/pulls/{number}"), a, None)?;
                let pr = github_pr(&v, &fr.path);
                // checks and reviews are extras: their failure must not hide the PR
                let runs = self.send(fr, "GET", &format!("{base}/commits/{}/check-runs?per_page=100", pr.head_sha), a, None).ok();
                let status = self.send(fr, "GET", &format!("{base}/commits/{}/status", pr.head_sha), a, None).ok();
                let reviews = self.send(fr, "GET", &format!("{base}/pulls/{number}/reviews?per_page=100"), a, None).ok();
                Ok(PullDetail {
                    body: s(&v["body"]),
                    additions: v["additions"].as_u64(),
                    deletions: v["deletions"].as_u64(),
                    changed_files: v["changed_files"].as_u64().map(|n| n.to_string()),
                    commits: v["commits"].as_u64(),
                    comments: Some(v["comments"].as_u64().unwrap_or(0) + v["review_comments"].as_u64().unwrap_or(0)),
                    mergeable: v["mergeable"].as_bool(),
                    checks: github_checks(runs.as_ref(), status.as_ref()),
                    reviews: reviews.as_ref().map(github_reviews).unwrap_or_default(),
                    pr,
                })
            }
            Kind::Gitlab => {
                let v = self.send(fr, "GET", &format!("{base}/merge_requests/{number}"), a, None)?;
                let approvals = self.send(fr, "GET", &format!("{base}/merge_requests/{number}/approvals"), a, None).ok();
                let pipeline = v["head_pipeline"]["status"].as_str().or(v["pipeline"]["status"].as_str());
                Ok(PullDetail {
                    pr: gitlab_mr(&v),
                    body: s(&v["description"]),
                    additions: None,
                    deletions: None,
                    changed_files: v["changes_count"].as_str().map(str::to_string),
                    commits: None,
                    comments: v["user_notes_count"].as_u64(),
                    mergeable: v["detailed_merge_status"].as_str().map(|m| m == "mergeable")
                        .or(v["merge_status"].as_str().map(|m| m == "can_be_merged")),
                    checks: pipeline.map(gitlab_checks),
                    reviews: approvals
                        .as_ref()
                        .and_then(|a| a["approved_by"].as_array())
                        .map(|a| {
                            a.iter()
                                .map(|u| Review { author: s(&u["user"]["username"]), state: "approved".into() })
                                .collect()
                        })
                        .unwrap_or_default(),
                })
            }
        }
    }

    pub fn create(&self, fr: &ForgeRepo, new: &NewPull) -> Result<PullRequest> {
        let auth = self.need_auth(fr)?;
        let base = Self::project(fr);
        match fr.kind {
            Kind::Github => {
                let body = json!({ "title": new.title, "head": new.head, "base": new.base, "body": new.body, "draft": new.draft });
                let v = self.send(fr, "POST", &format!("{base}/pulls"), Some(&auth), Some(&body))?;
                Ok(github_pr(&v, &fr.path))
            }
            Kind::Gitlab => {
                let title = if new.draft && !new.title.starts_with("Draft:") { format!("Draft: {}", new.title) } else { new.title.clone() };
                let body = json!({ "source_branch": new.head, "target_branch": new.base, "title": title, "description": new.body });
                let v = self.send(fr, "POST", &format!("{base}/merge_requests"), Some(&auth), Some(&body))?;
                Ok(gitlab_mr(&v))
            }
        }
    }

    /// Check a token against the API and, if it works, save it for the host.
    pub fn connect(&self, fr: &ForgeRepo, token: &str) -> Result<String> {
        let token = token.trim();
        if token.is_empty() {
            return Err(Error::InvalidParams("the token is empty".into()));
        }
        let auth = Auth { token: token.to_string(), source: AuthSource::Saved };
        let v = self.send(fr, "GET", "/user", Some(&auth), None)?;
        let login = v["login"].as_str().or(v["username"].as_str()).unwrap_or_default().to_string();
        self.secrets.set(&fr.host, token)?;
        Ok(login)
    }

    pub fn disconnect(&self, fr: &ForgeRepo) -> Result<()> {
        self.forget_cached();
        self.secrets.delete(&fr.host)
    }
}

// ---------------------------------------------------------------- parsing

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn api_message(v: &Value, status: u16) -> String {
    let mut msg = match &v["message"] {
        Value::String(m) => m.clone(),
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("; "),
        Value::Object(o) => o
            .iter()
            .map(|(k, v)| format!("{k}: {}", v.as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_else(|| v.to_string())))
            .collect::<Vec<_>>()
            .join("; "),
        _ => s(&v["error"]),
    };
    // GitHub puts the useful part ("A pull request already exists…") in errors[]
    let details: Vec<String> = v["errors"]
        .as_array()
        .map(|a| a.iter().filter_map(|e| e["message"].as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    if !details.is_empty() {
        msg = if msg.is_empty() { details.join("; ") } else { format!("{msg}: {}", details.join("; ")) };
    }
    if msg.is_empty() { format!("HTTP {status}") } else { msg }
}

fn github_pr(v: &Value, base_path: &str) -> PullRequest {
    let head_repo = v["head"]["repo"]["full_name"].as_str();
    PullRequest {
        number: v["number"].as_u64().unwrap_or(0),
        title: s(&v["title"]),
        author: s(&v["user"]["login"]),
        state: if v["merged_at"].is_string() { "merged".into() } else { v["state"].as_str().unwrap_or("open").into() },
        draft: v["draft"].as_bool().unwrap_or(false),
        head_branch: s(&v["head"]["ref"]),
        head_sha: s(&v["head"]["sha"]),
        // a deleted fork comes back as null: only the PR ref is left
        from_fork: !head_repo.is_some_and(|r| r.eq_ignore_ascii_case(base_path)),
        base_branch: s(&v["base"]["ref"]),
        url: s(&v["html_url"]),
        created: iso_to_unix(v["created_at"].as_str().unwrap_or_default()),
        updated: iso_to_unix(v["updated_at"].as_str().unwrap_or_default()),
        labels: v["labels"].as_array().map(|a| a.iter().map(|l| s(&l["name"])).collect()).unwrap_or_default(),
    }
}

fn gitlab_mr(v: &Value) -> PullRequest {
    let state = match v["state"].as_str().unwrap_or("opened") {
        "opened" => "open",
        "merged" => "merged",
        _ => "closed",
    };
    PullRequest {
        number: v["iid"].as_u64().unwrap_or(0),
        title: s(&v["title"]),
        author: s(&v["author"]["username"]),
        state: state.into(),
        draft: v["draft"].as_bool().or(v["work_in_progress"].as_bool()).unwrap_or(false),
        head_branch: s(&v["source_branch"]),
        head_sha: s(&v["sha"]),
        from_fork: v["source_project_id"] != v["target_project_id"],
        base_branch: s(&v["target_branch"]),
        url: s(&v["web_url"]),
        created: iso_to_unix(v["created_at"].as_str().unwrap_or_default()),
        updated: iso_to_unix(v["updated_at"].as_str().unwrap_or_default()),
        labels: v["labels"].as_array().map(|a| a.iter().map(s).collect()).unwrap_or_default(),
    }
}

fn summarize(mut c: Checks) -> Checks {
    c.state = if c.total == 0 {
        "none"
    } else if c.failure > 0 {
        "failure"
    } else if c.pending > 0 {
        "pending"
    } else {
        "success"
    }
    .into();
    c
}

fn github_checks(runs: Option<&Value>, status: Option<&Value>) -> Option<Checks> {
    let mut c = Checks::default();
    for r in runs.and_then(|r| r["check_runs"].as_array()).into_iter().flatten() {
        c.total += 1;
        match (r["status"].as_str(), r["conclusion"].as_str()) {
            (Some("completed"), Some("success" | "neutral" | "skipped")) => c.success += 1,
            (Some("completed"), _) => c.failure += 1,
            _ => c.pending += 1,
        }
    }
    for st in status.and_then(|s| s["statuses"].as_array()).into_iter().flatten() {
        c.total += 1;
        match st["state"].as_str() {
            Some("success") => c.success += 1,
            Some("pending") => c.pending += 1,
            _ => c.failure += 1,
        }
    }
    (runs.is_some() || status.is_some()).then(|| summarize(c))
}

fn gitlab_checks(pipeline: &str) -> Checks {
    let mut c = Checks { total: 1, ..Default::default() };
    match pipeline {
        "success" | "skipped" | "manual" => c.success = 1,
        "failed" | "canceled" => c.failure = 1,
        _ => c.pending = 1,
    }
    summarize(c)
}

/// Latest meaningful review per person (a later comment does not undo an approval).
fn github_reviews(v: &Value) -> Vec<Review> {
    let mut latest: Vec<Review> = Vec::new();
    for r in v.as_array().into_iter().flatten() {
        let state = match r["state"].as_str() {
            Some("APPROVED") => "approved",
            Some("CHANGES_REQUESTED") => "changes_requested",
            Some("COMMENTED") => "commented",
            _ => continue, // pending, dismissed
        };
        let author = s(&r["user"]["login"]);
        match latest.iter_mut().find(|x| x.author == author) {
            Some(x) if state != "commented" || x.state == "commented" => x.state = state.into(),
            Some(_) => {}
            None => latest.push(Review { author, state: state.into() }),
        }
    }
    latest
}

/// `2024-03-05T10:20:30Z`, with optional fraction and `±hh:mm` offset → unix seconds.
pub fn iso_to_unix(s: &str) -> i64 {
    let n = |a: usize, b: usize| s.get(a..b).and_then(|x| x.parse::<i64>().ok());
    let (Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(se)) = (n(0, 4), n(5, 7), n(8, 10), n(11, 13), n(14, 16), n(17, 19)) else {
        return 0;
    };
    // days from civil (Howard Hinnant)
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let mut t = days * 86_400 + h * 3600 + mi * 60 + se;
    let rest = &s[19.min(s.len())..];
    let rest = rest.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    if let Some(sign @ ('+' | '-')) = rest.chars().next() {
        let off = rest.get(1..3).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0) * 3600
            + rest.get(4..6).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0) * 60;
        t += if sign == '+' { -off } else { off };
    }
    t
}

// ---------------------------------------------------------------- local git side

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullDefaults {
    pub base: String,
    pub title: String,
    pub body: String,
    /// The branch must be pushed (no upstream, or local commits not on it).
    pub needs_push: bool,
    /// Commits on the branch that are not on the base.
    pub commits: u32,
}

/// Suggested base, title and description for a new pull request from `branch`.
pub fn defaults(repo: &Repo, fr: &ForgeRepo, branch: &str) -> Result<PullDefaults> {
    crate::repo::validate_rev(branch)?;
    let git = repo.git();
    let remote = &fr.remote;
    let base = git
        .text(&["symbolic-ref", "--quiet", "--short", &format!("refs/remotes/{remote}/HEAD")])
        .ok()
        .and_then(|r| r.trim().strip_prefix(&format!("{remote}/")).map(str::to_string))
        .or_else(|| {
            ["main", "master", "develop", "trunk"]
                .into_iter()
                .find(|b| git.text(&["rev-parse", "--verify", "--quiet", &format!("refs/remotes/{remote}/{b}")]).is_ok())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "main".into());
    let count = |range: &str| -> Option<u32> { git.text(&["rev-list", "--count", range]).ok()?.trim().parse().ok() };
    let commits = count(&format!("{remote}/{base}..{branch}")).unwrap_or(0);
    let title = if commits == 1 {
        git.text(&["log", "-1", "--format=%s", branch]).map(|t| t.trim().to_string()).unwrap_or_default()
    } else {
        humanize_branch(branch)
    };
    let upstream = git
        .text(&["rev-parse", "--abbrev-ref", &format!("{branch}@{{upstream}}")])
        .ok()
        .map(|u| u.trim().to_string());
    let needs_push = match &upstream {
        Some(u) => count(&format!("{u}..{branch}")).unwrap_or(1) > 0,
        None => true,
    };
    Ok(PullDefaults { base, title, body: template(repo, fr.kind), needs_push, commits })
}

/// `feat/login-form` → `Login form`
pub fn humanize_branch(branch: &str) -> String {
    let last = branch.rsplit('/').next().unwrap_or(branch);
    let words = last.replace(['-', '_'], " ");
    let words = words.trim();
    let mut c = words.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => branch.to_string(),
    }
}

fn template(repo: &Repo, kind: Kind) -> String {
    let candidates: &[&str] = match kind {
        Kind::Github => &[
            ".github/pull_request_template.md",
            ".github/PULL_REQUEST_TEMPLATE.md",
            "pull_request_template.md",
            "PULL_REQUEST_TEMPLATE.md",
            "docs/pull_request_template.md",
        ],
        Kind::Gitlab => &[".gitlab/merge_request_templates/Default.md", ".gitlab/merge_request_templates/default.md"],
    };
    candidates
        .iter()
        .find_map(|c| std::fs::read_to_string(repo.root().join(c)).ok())
        .unwrap_or_default()
}

/// Push `branch` to the forge remote, setting the upstream the first time.
pub fn push_branch(repo: &Repo, fr: &ForgeRepo, branch: &str) -> Result<()> {
    crate::repo::validate_rev(branch)?;
    repo.git().run(&["push", "--set-upstream", &fr.remote, branch]).map(drop)
}

/// Check out a pull request: its own branch when it lives in this repository,
/// otherwise `pr/N` (`mr/N` on GitLab) fetched from the PR ref.
pub fn checkout(repo: &Repo, fr: &ForgeRepo, number: u64, head_branch: &str, from_fork: bool) -> Result<String> {
    let git = repo.git();
    let remote = &fr.remote;
    if !from_fork {
        crate::repo::validate_rev(head_branch)?;
        git.run(&["fetch", remote, &format!("+refs/heads/{head_branch}:refs/remotes/{remote}/{head_branch}")])?;
        repo.checkout(&format!("{remote}/{head_branch}"))?;
        return Ok(head_branch.to_string());
    }
    let (local, pr_ref) = match fr.kind {
        Kind::Github => (format!("pr/{number}"), format!("refs/pull/{number}/head")),
        Kind::Gitlab => (format!("mr/{number}"), format!("refs/merge-requests/{number}/head")),
    };
    let current = git.text(&["symbolic-ref", "--quiet", "--short", "HEAD"]).ok().map(|s| s.trim().to_string());
    if current.as_deref() == Some(local.as_str()) {
        // git refuses to fetch into the checked-out branch: fast-forward it instead
        git.run(&["fetch", remote, &pr_ref])?;
        git.run(&["merge", "--ff-only", "FETCH_HEAD"])?;
    } else {
        git.run(&["fetch", remote, &format!("+{pr_ref}:refs/heads/{local}")])?;
        git.run(&["switch", &local])?;
    }
    Ok(local)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_urls() {
        let gh = Some(("github.com".to_string(), "acme/widgets".to_string()));
        assert_eq!(parse_remote_url("git@github.com:acme/widgets.git"), gh);
        assert_eq!(parse_remote_url("https://github.com/acme/widgets"), gh);
        assert_eq!(parse_remote_url("https://user:pw@github.com/acme/widgets.git/"), gh);
        assert_eq!(parse_remote_url("ssh://git@github.com:22/acme/widgets.git"), gh);
        assert_eq!(
            parse_remote_url("git@gitlab.example.com:group/sub/project.git"),
            Some(("gitlab.example.com".into(), "group/sub/project".into()))
        );
        assert_eq!(parse_remote_url("/Users/me/repos/x"), None);
        assert_eq!(parse_remote_url("file:///Users/me/repos/x"), None);
        assert_eq!(parse_remote_url("../other"), None);
    }

    #[test]
    fn hosts() {
        assert_eq!(classify("github.com"), Some((Kind::Github, "github.com".into())));
        assert_eq!(classify("github.com-work"), Some((Kind::Github, "github.com".into())));
        assert_eq!(classify("ssh.github.com"), Some((Kind::Github, "github.com".into())));
        assert_eq!(classify("github.acme.io"), Some((Kind::Github, "github.acme.io".into())));
        assert_eq!(classify("gitlab.com"), Some((Kind::Gitlab, "gitlab.com".into())));
        assert_eq!(classify("code.gitlab.acme.io"), Some((Kind::Gitlab, "code.gitlab.acme.io".into())));
        assert_eq!(classify("bitbucket.org"), None);
    }

    #[test]
    fn iso_dates() {
        assert_eq!(iso_to_unix("1970-01-01T00:00:00Z"), 0);
        assert_eq!(iso_to_unix("2024-03-05T10:20:30Z"), 1_709_634_030);
        assert_eq!(iso_to_unix("2024-03-05T10:20:30.123Z"), 1_709_634_030);
        assert_eq!(iso_to_unix("2024-03-05T12:20:30.000+02:00"), 1_709_634_030);
        assert_eq!(iso_to_unix("nope"), 0);
    }

    #[test]
    fn branch_titles() {
        assert_eq!(humanize_branch("feat/login-form"), "Login form");
        assert_eq!(humanize_branch("fix_crash"), "Fix crash");
        assert_eq!(humanize_branch("main"), "Main");
    }

    #[test]
    fn reviews_keep_the_strongest_latest_state() {
        let v = json!([
            { "user": { "login": "ana" }, "state": "CHANGES_REQUESTED" },
            { "user": { "login": "ana" }, "state": "APPROVED" },
            { "user": { "login": "ana" }, "state": "COMMENTED" },
            { "user": { "login": "luis" }, "state": "COMMENTED" },
            { "user": { "login": "eva" }, "state": "DISMISSED" }
        ]);
        let r = github_reviews(&v);
        assert_eq!(r, vec![
            Review { author: "ana".into(), state: "approved".into() },
            Review { author: "luis".into(), state: "commented".into() },
        ]);
    }

    #[test]
    fn api_errors_are_readable() {
        let v = json!({ "message": "Validation Failed", "errors": [{ "message": "A pull request already exists for acme:feat." }] });
        assert_eq!(api_message(&v, 422), "Validation Failed: A pull request already exists for acme:feat.");
        assert_eq!(api_message(&json!({ "message": ["Another open merge request already exists"] }), 409), "Another open merge request already exists");
        assert_eq!(api_message(&Value::Null, 500), "HTTP 500");
    }
}
