//! Undo / redo of the last operations, like GitKraken's.
//!
//! Every undoable operation records what it changed. Undo only runs if the repo is
//! still exactly in the state the operation left it in (e.g. HEAD still points at the
//! commit it created); otherwise it refuses instead of guessing. History lives in
//! memory, per repository, for the current session.

use crate::error::{Error, Result};
use crate::git::Git;

/// What HEAD was: a branch, or a detached commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadRef {
    Branch(String),
    Detached(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// HEAD (and the current branch) moved from `before` to `after`. `soft` undo keeps
    /// the changes staged (undoing a commit); otherwise `reset --keep` keeps local edits.
    HeadMove { before: String, after: String, soft: bool },
    Checkout { before: HeadRef, after: HeadRef },
    BranchCreated { name: String, sha: String, checked_out_from: Option<HeadRef> },
    BranchDeleted { name: String, sha: String },
    BranchRenamed { from: String, to: String },
    TagCreated { name: String, object: String },
    TagDeleted { name: String, object: String },
    StashPushed { sha: String, message: Option<String> },
    /// A stash push that was undone (popped): redo stashes again.
    StashPopped(Option<String>),
    StashDropped { sha: String, message: String },
    /// A drop that was undone (stored back): redo drops it again.
    StashStored { sha: String, message: String },
    /// Every local change was put aside: `sha` is the stash commit that holds them.
    Discarded { sha: String },
    /// A discard that was undone (changes re-applied): redo discards them again.
    Restored,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub label: String,
    pub action: Action,
}

#[derive(Debug, Default)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
}

const MAX_ENTRIES: usize = 50;

/// Message of the hidden stash commit that keeps discarded changes recoverable.
pub const DISCARD_MESSAGE: &str = "GitOcean: discarded changes";

impl History {
    pub fn record(&mut self, entry: Entry) {
        self.undo.push(entry);
        if self.undo.len() > MAX_ENTRIES {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn labels(&self) -> (Option<String>, Option<String>) {
        (self.undo.last().map(|e| e.label.clone()), self.redo.last().map(|e| e.label.clone()))
    }

    pub fn undo(&mut self, git: &Git) -> Result<String> {
        let entry = self.undo.last().cloned().ok_or_else(|| Error::InvalidParams("nothing to undo".into()))?;
        let action = revert(git, &entry.action)?;
        self.undo.pop();
        self.redo.push(Entry { label: entry.label.clone(), action });
        Ok(entry.label)
    }

    pub fn redo(&mut self, git: &Git) -> Result<String> {
        let entry = self.redo.last().cloned().ok_or_else(|| Error::InvalidParams("nothing to redo".into()))?;
        let action = revert(git, &entry.action)?;
        self.redo.pop();
        self.undo.push(Entry { label: entry.label.clone(), action });
        Ok(entry.label)
    }
}

pub fn rev(git: &Git, r: &str) -> Option<String> {
    let out = git.exec(&["rev-parse", "-q", "--verify", r], None).ok()?;
    (out.code == Some(0)).then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn head_ref(git: &Git) -> Option<HeadRef> {
    let branch = git.exec(&["symbolic-ref", "-q", "--short", "HEAD"], None).ok()?;
    if branch.code == Some(0) {
        return Some(HeadRef::Branch(String::from_utf8_lossy(&branch.stdout).trim().to_string()));
    }
    rev(git, "HEAD").map(HeadRef::Detached)
}

/// No staged, unstaged or untracked changes (ignored files do not count).
pub fn is_clean(git: &Git) -> bool {
    git.text(&["status", "--porcelain"]).map(|s| s.trim().is_empty()).unwrap_or(false)
}

/// Put every local change (staged, unstaged and untracked; not ignored files) into a
/// stash commit that is *not* kept in the stash list, and return it. The commit stays
/// in the object store, so the changes can be brought back while GitOcean remembers it.
pub fn put_aside(git: &Git, message: &str) -> Result<String> {
    git.run(&["stash", "push", "--include-untracked", "-q", "-m", message])?;
    let sha = rev(git, "refs/stash").ok_or_else(|| Error::Internal("the stash was not created".into()))?;
    git.run(&["stash", "drop", "-q", "stash@{0}"])?;
    Ok(sha)
}

/// Re-apply a stash commit, restoring what was staged when possible.
pub fn apply_stash(git: &Git, sha: &str) -> Result<()> {
    let out = git.exec(&["stash", "apply", "--index", "-q", sha], None)?;
    if out.code == Some(0) {
        return Ok(());
    }
    // the staged part cannot be rebuilt: bring the changes back unstaged
    git.run(&["stash", "apply", "-q", sha]).map(drop)
}

fn changed() -> Error {
    Error::InvalidParams("the repository changed since that action, so it can no longer be undone safely".into())
}

fn switch_to(git: &Git, target: &HeadRef) -> Result<()> {
    match target {
        HeadRef::Branch(b) => git.run(&["switch", b]).map(drop),
        HeadRef::Detached(sha) => git.run(&["switch", "--detach", sha]).map(drop),
    }
}

/// Apply the inverse of `action` and return the action that would redo it.
fn revert(git: &Git, action: &Action) -> Result<Action> {
    use Action::*;
    Ok(match action {
        HeadMove { before, after, soft } => {
            if rev(git, "HEAD").as_deref() != Some(after.as_str()) {
                return Err(changed());
            }
            git.run(&["reset", "-q", if *soft { "--soft" } else { "--keep" }, before, "--"])?;
            HeadMove { before: after.clone(), after: before.clone(), soft: *soft }
        }
        Checkout { before, after } => {
            if head_ref(git).as_ref() != Some(after) {
                return Err(changed());
            }
            switch_to(git, before)?;
            Checkout { before: after.clone(), after: before.clone() }
        }
        BranchCreated { name, sha, checked_out_from } => {
            let full = format!("refs/heads/{name}");
            if rev(git, &full).as_deref() != Some(sha.as_str()) {
                return Err(changed());
            }
            if let Some(prev) = checked_out_from {
                if head_ref(git) != Some(HeadRef::Branch(name.clone())) {
                    return Err(changed());
                }
                switch_to(git, prev)?;
            }
            git.run(&["branch", "-D", name])?;
            BranchDeleted { name: name.clone(), sha: sha.clone() }
        }
        BranchDeleted { name, sha } => {
            git.run(&["branch", name, sha])?;
            BranchCreated { name: name.clone(), sha: sha.clone(), checked_out_from: None }
        }
        BranchRenamed { from, to } => {
            git.run(&["branch", "-m", to, from])?;
            BranchRenamed { from: to.clone(), to: from.clone() }
        }
        TagCreated { name, object } => {
            let full = format!("refs/tags/{name}");
            if rev(git, &full).as_deref() != Some(object.as_str()) {
                return Err(changed());
            }
            git.run(&["update-ref", "-d", &full, object])?;
            TagDeleted { name: name.clone(), object: object.clone() }
        }
        TagDeleted { name, object } => {
            // empty old value: only create it, never overwrite another tag
            git.run(&["update-ref", &format!("refs/tags/{name}"), object, ""])?;
            TagCreated { name: name.clone(), object: object.clone() }
        }
        StashPushed { sha, message } => {
            if rev(git, "refs/stash").as_deref() != Some(sha.as_str()) {
                return Err(changed());
            }
            git.run(&["stash", "pop", "--index", "-q"])?;
            StashPopped(message.clone())
        }
        StashPopped(message) => {
            let mut args = vec!["stash", "push", "--include-untracked", "-q"];
            if let Some(m) = message {
                args.extend(["-m", m.as_str()]);
            }
            git.run(&args)?;
            let sha = rev(git, "refs/stash").ok_or_else(changed)?;
            StashPushed { sha, message: message.clone() }
        }
        StashDropped { sha, message } => {
            git.run(&["stash", "store", "-m", message, sha])?;
            StashStored { sha: sha.clone(), message: message.clone() }
        }
        StashStored { sha, message } => {
            if rev(git, "refs/stash").as_deref() != Some(sha.as_str()) {
                return Err(changed());
            }
            git.run(&["stash", "drop", "-q", "stash@{0}"])?;
            StashDropped { sha: sha.clone(), message: message.clone() }
        }
        Discarded { sha } => {
            if !is_clean(git) {
                return Err(Error::InvalidParams(
                    "there are new local changes: commit, stash or discard them before undoing the discard".into(),
                ));
            }
            apply_stash(git, sha)?;
            Restored
        }
        Restored => Discarded { sha: put_aside(git, DISCARD_MESSAGE)? },
    })
}
