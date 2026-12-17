//! Finding repositories: scanning a folder tree, reading GitKraken's repository list,
//! and naming clones.

use serde::Serialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Folders that never contain the user's own repositories (or are huge).
const SKIP_DIRS: &[&str] = &[
    "node_modules", "target", "dist", "build", "vendor", "Library", "Applications",
    "venv", "__pycache__", "Pods", "DerivedData", "bower_components",
];
const MAX_VISITED_DIRS: usize = 60_000;
const MAX_FOUND: usize = 2_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundRepo {
    pub path: String,
    pub name: String,
}

impl FoundRepo {
    /// Uses the real path (symlinks resolved), the same form `git rev-parse
    /// --show-toplevel` returns, so library lookups match.
    fn from_path(p: &Path) -> Self {
        let real = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let p = real.as_path();
        Self {
            path: p.display().to_string(),
            name: p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.display().to_string()),
        }
    }
}

/// A directory is a repository root if it has a `.git` dir (normal clone) or a
/// `.git` file (worktree or submodule).
pub fn is_repo_root(dir: &Path) -> bool {
    dir.join(".git").exists()
}

/// Walk `root` up to `max_depth` levels looking for repository roots. Does not
/// descend into a repository once found, into hidden folders, into build/dependency
/// folders, or through symlinks. Bounded so a scan of `~` cannot run away.
pub fn scan(root: &Path, max_depth: usize) -> Vec<FoundRepo> {
    let mut found = Vec::new();
    let mut visited = 0usize;
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        visited += 1;
        if visited > MAX_VISITED_DIRS || found.len() >= MAX_FOUND {
            break;
        }
        if is_repo_root(&dir) {
            found.push(FoundRepo::from_path(&dir));
            continue;
        }
        if depth >= max_depth {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut children: Vec<PathBuf> = entries
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false)) // no symlinks
            .map(|e| e.path())
            .filter(|p| {
                let name = p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
                !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_ref())
            })
            .collect();
        children.sort();
        // reverse so the stack pops them in alphabetical order
        for child in children.into_iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.path.cmp(&b.path)));
    found
}

/// Repositories GitKraken knows about: `~/.gitkraken/profiles/*/localRepoCache`
/// (a JSON `{ "localRepoCache": [paths] }`) plus the paths of its open tabs. Only
/// folders that still exist and are repositories are returned. Reads nothing else.
pub fn gitkraken_repos(home: &Path) -> Option<Vec<FoundRepo>> {
    let profiles = home.join(".gitkraken").join("profiles");
    let entries = std::fs::read_dir(&profiles).ok()?;
    let mut paths = BTreeSet::new();
    for profile in entries.filter_map(|e| e.ok()).map(|e| e.path()) {
        if let Some(v) = read_json(&profile.join("localRepoCache")) {
            if let Some(list) = v.get("localRepoCache").and_then(|l| l.as_array()) {
                paths.extend(list.iter().filter_map(|p| p.as_str()).map(str::to_string));
            }
        }
        if let Some(v) = read_json(&profile.join("profile")) {
            if let Some(tabs) = v.pointer("/tabInfo/tabs").and_then(|t| t.as_array()) {
                paths.extend(
                    tabs.iter()
                        .filter_map(|t| t.get("repoPath").and_then(|p| p.as_str()))
                        .map(str::to_string),
                );
            }
        }
    }
    let mut found: Vec<FoundRepo> = paths
        .iter()
        .map(|p| {
            // localRepoCache stores the `.git` directory itself: use its worktree
            let p = PathBuf::from(p.trim_end_matches('/'));
            match p.file_name() {
                Some(n) if n == ".git" => p.parent().map(Path::to_path_buf).unwrap_or(p),
                _ => p,
            }
        })
        .filter(|p| p.is_dir() && is_repo_root(p))
        .map(|p| FoundRepo::from_path(&p))
        .collect();
    // the cache and the tabs overlap, and paths come in several spellings
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found.dedup_by(|a, b| a.path == b.path);
    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Some(found)
}

fn read_json(path: &Path) -> Option<serde_json::Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Folder name git would use for a clone of `url`:
/// `https://host/org/repo.git` → `repo`, `git@host:org/repo.git` → `repo`.
pub fn repo_name_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim().trim_end_matches('/');
    let trimmed = trimmed.strip_suffix(".git").unwrap_or(trimmed).trim_end_matches('/');
    let last = trimmed.rsplit(['/', ':', '\\']).next()?.trim();
    (!last.is_empty() && last != "." && last != "..").then(|| last.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_urls() {
        assert_eq!(repo_name_from_url("https://github.com/org/repo.git").as_deref(), Some("repo"));
        assert_eq!(repo_name_from_url("https://github.com/org/repo/").as_deref(), Some("repo"));
        assert_eq!(repo_name_from_url("git@github.com:org/my-repo.git").as_deref(), Some("my-repo"));
        assert_eq!(repo_name_from_url("ssh://git@host:22/team/proj.git").as_deref(), Some("proj"));
        assert_eq!(repo_name_from_url("/Users/me/remotes/thing.git").as_deref(), Some("thing"));
        assert_eq!(repo_name_from_url("  ").as_deref(), None);
        assert_eq!(repo_name_from_url("https://host/").as_deref(), Some("host"));
    }

    fn mkrepo(p: &Path) {
        std::fs::create_dir_all(p.join(".git")).unwrap();
    }

    #[test]
    fn scan_finds_repos_and_skips_noise() {
        let tmp = tempfile::tempdir().unwrap();
        let r = tmp.path();
        mkrepo(&r.join("alpha"));
        mkrepo(&r.join("group/beta"));
        mkrepo(&r.join("alpha/nested-should-not-appear")); // inside a repo
        mkrepo(&r.join("web/node_modules/dep")); // dependency folder
        mkrepo(&r.join(".hidden/secret")); // hidden folder
        std::fs::create_dir_all(r.join("worktree")).unwrap();
        std::fs::write(r.join("worktree/.git"), "gitdir: /somewhere").unwrap(); // .git file
        mkrepo(&r.join("a/b/c/d/too-deep"));

        let names: Vec<String> = scan(r, 3).into_iter().map(|f| f.name).collect();
        assert_eq!(names, vec!["alpha", "beta", "worktree"]);
        let deep: Vec<String> = scan(r, 6).into_iter().map(|f| f.name).collect();
        assert!(deep.contains(&"too-deep".to_string()));
    }

    #[test]
    fn scan_of_a_repo_returns_itself() {
        let tmp = tempfile::tempdir().unwrap();
        mkrepo(tmp.path());
        assert_eq!(scan(tmp.path(), 3).len(), 1);
    }

    #[test]
    fn gitkraken_cache_and_tabs() {
        let home = tempfile::tempdir().unwrap();
        let a = home.path().join("code/a");
        let b = home.path().join("code/b");
        mkrepo(&a);
        mkrepo(&b);
        let profile = home.path().join(".gitkraken/profiles/p1");
        std::fs::create_dir_all(&profile).unwrap();
        // real GitKraken format: paths of the `.git` directories
        std::fs::write(
            profile.join("localRepoCache"),
            serde_json::json!({ "localRepoCache": [a.join(".git"), "/does/not/exist/.git", format!("{}/.git/", a.display())] })
                .to_string(),
        )
        .unwrap();
        std::fs::write(
            profile.join("profile"),
            serde_json::json!({ "tabInfo": { "tabs": [ { "repoPath": b, "repoName": "b" }, { "type": "x" } ] } })
                .to_string(),
        )
        .unwrap();
        let names: Vec<String> = gitkraken_repos(home.path()).unwrap().into_iter().map(|f| f.name).collect();
        assert_eq!(names, vec!["a", "b"]);
        let empty = tempfile::tempdir().unwrap();
        assert!(gitkraken_repos(empty.path()).is_none());
    }
}
