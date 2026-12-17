//! Local settings: recent repositories and the last opened one. Nothing else is
//! stored — no install IDs, no accounts, no usage data.

use crate::error::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The repository library (opened, cloned and imported repos). Opening one moves it
/// to the top; imported ones that were never opened have `opened_at == 0`.
const MAX_RECENT: usize = 500;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecentRepo {
    pub path: String,
    pub name: String,
    pub opened_at: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub recent: Vec<RecentRepo>,
    pub last_repo: Option<String>,
    /// Parent folder used for the last clone (default for the next one).
    pub last_clone_dir: Option<String>,
}

/// `~/Library/Application Support/Sepia`, overridable with `SEPIA_CONFIG_DIR`.
pub fn default_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("SEPIA_CONFIG_DIR") {
        return PathBuf::from(dir);
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let support = Path::new(&home).join("Library/Application Support");
    let dir = support.join(crate::APP_NAME);
    migrate_legacy(&support.join(LEGACY_NAME), &dir);
    dir
}

/// The app was called GitOcean before; its settings move over once.
const LEGACY_NAME: &str = "GitOcean";

/// Copy `settings.json` from the old folder if the new one has none yet. The old
/// folder is left in place (nothing is deleted).
pub fn migrate_legacy(old: &Path, new: &Path) {
    let (from, to) = (old.join("settings.json"), new.join("settings.json"));
    if to.exists() || !from.exists() {
        return;
    }
    if std::fs::create_dir_all(new).is_ok() {
        let _ = std::fs::copy(&from, &to);
    }
}

pub struct Store {
    file: PathBuf,
}

impl Store {
    pub fn new(dir: impl AsRef<Path>) -> Self {
        Self {
            file: dir.as_ref().join("settings.json"),
        }
    }

    pub fn load(&self) -> Settings {
        std::fs::read(&self.file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, s: &Settings) -> Result<()> {
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.file.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(s).map_err(|e| crate::Error::Internal(e.to_string()))?)?;
        std::fs::rename(tmp, &self.file)?;
        Ok(())
    }

    /// Move `path` to the top of the recent list and mark it as last opened.
    pub fn touch_repo(&self, path: &str, name: &str) -> Result<Settings> {
        let mut s = self.load();
        s.recent.retain(|r| r.path != path);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        s.recent.insert(
            0,
            RecentRepo {
                path: path.to_string(),
                name: name.to_string(),
                opened_at: now,
            },
        );
        s.recent.truncate(MAX_RECENT);
        s.last_repo = Some(path.to_string());
        self.save(&s)?;
        Ok(s)
    }

    /// Add repositories to the library without opening them. Returns how many were new.
    pub fn add_repos(&self, repos: &[(String, String)]) -> Result<usize> {
        let mut s = self.load();
        let mut added = 0;
        for (path, name) in repos {
            if s.recent.iter().any(|r| &r.path == path) {
                continue;
            }
            s.recent.push(RecentRepo {
                path: path.clone(),
                name: name.clone(),
                opened_at: 0,
            });
            added += 1;
        }
        s.recent.truncate(MAX_RECENT);
        self.save(&s)?;
        Ok(added)
    }

    pub fn set_last_clone_dir(&self, dir: &str) -> Result<()> {
        let mut s = self.load();
        s.last_clone_dir = Some(dir.to_string());
        self.save(&s)
    }

    pub fn forget_repo(&self, path: &str) -> Result<Settings> {
        let mut s = self.load();
        s.recent.retain(|r| r.path != path);
        if s.last_repo.as_deref() == Some(path) {
            s.last_repo = None;
        }
        self.save(&s)?;
        Ok(s)
    }

    pub fn clear_last(&self) -> Result<()> {
        let mut s = self.load();
        s.last_repo = None;
        self.save(&s)
    }
}

#[cfg(test)]
mod legacy_tests {
    use super::*;

    #[test]
    fn settings_move_over_from_the_old_name_once() {
        let tmp = tempfile::tempdir().unwrap();
        let (old, new) = (tmp.path().join("GitOcean"), tmp.path().join("Sepia"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("settings.json"), r#"{"recent":[{"path":"/r","name":"r","openedAt":1}]}"#).unwrap();
        migrate_legacy(&old, &new);
        assert_eq!(Store::new(&new).load().recent[0].path, "/r");
        assert!(old.join("settings.json").exists(), "the old folder is left alone");
        // later changes in the new folder are never overwritten
        std::fs::write(new.join("settings.json"), "{}").unwrap();
        migrate_legacy(&old, &new);
        assert!(Store::new(&new).load().recent.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_list_is_deduplicated_and_ordered() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        store.touch_repo("/a", "a").unwrap();
        store.touch_repo("/b", "b").unwrap();
        let s = store.touch_repo("/a", "a").unwrap();
        let paths: Vec<_> = s.recent.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(paths, vec!["/a", "/b"]);
        assert_eq!(s.last_repo.as_deref(), Some("/a"));
        let s = store.forget_repo("/a").unwrap();
        assert_eq!(s.recent.len(), 1);
        assert_eq!(s.last_repo, None);
    }

    #[test]
    fn imported_repos_go_to_the_end_without_changing_last_repo() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        store.touch_repo("/a", "a").unwrap();
        let added = store
            .add_repos(&[("/b".into(), "b".into()), ("/a".into(), "a".into()), ("/c".into(), "c".into())])
            .unwrap();
        assert_eq!(added, 2);
        let s = store.load();
        let paths: Vec<_> = s.recent.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(paths, vec!["/a", "/b", "/c"]);
        assert_eq!(s.recent[1].opened_at, 0);
        assert_eq!(s.last_repo.as_deref(), Some("/a"));
        // opening an imported repo moves it to the top
        store.touch_repo("/c", "c").unwrap();
        assert_eq!(store.load().recent[0].path, "/c");
    }

    #[test]
    fn corrupt_file_falls_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("settings.json"), b"{not json").unwrap();
        assert_eq!(Store::new(dir.path()).load(), Settings::default());
    }
}
