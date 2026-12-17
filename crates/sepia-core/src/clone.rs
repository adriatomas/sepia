//! `git clone` with live progress.

use crate::error::{Error, Result};
use crate::git::{git_error, Git, Output};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Clone `url` into `parent/name` (name derived from the URL when `None`) and return
/// the new worktree path. `progress` receives git's progress lines as they arrive
/// ("Receiving objects:  42% (420/1000)").
///
/// Credentials come from the user's git setup (SSH agent, osxkeychain helper); git is
/// never allowed to prompt, so a private HTTPS URL without stored credentials fails
/// with a clear error instead of hanging.
pub fn clone_repo(
    url: &str,
    parent: &Path,
    name: Option<&str>,
    progress: &mut dyn FnMut(&str),
) -> Result<PathBuf> {
    let url = url.trim();
    if url.is_empty() || url.starts_with('-') || url.contains('\0') || url.contains('\n') {
        return Err(Error::InvalidParams("invalid repository URL".into()));
    }
    let name = match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => n.to_string(),
        None => crate::discover::repo_name_from_url(url)
            .ok_or_else(|| Error::InvalidParams("could not derive a folder name from the URL".into()))?,
    };
    if name.contains('/') || name.contains('\0') || name == "." || name == ".." || name.starts_with('-') {
        return Err(Error::InvalidParams(format!("invalid folder name: {name}")));
    }
    if !parent.is_dir() {
        return Err(Error::InvalidParams(format!("destination folder does not exist: {}", parent.display())));
    }
    let dest = parent.join(&name);
    if dest.exists() {
        let empty = dest.is_dir() && std::fs::read_dir(&dest).map(|mut d| d.next().is_none()).unwrap_or(false);
        if !empty {
            return Err(Error::InvalidParams(format!("{} already exists and is not empty", dest.display())));
        }
    }

    let dest_str = dest.display().to_string();
    let args = ["clone", "--progress", "--", url, dest_str.as_str()];
    let mut child = Git::new(parent).spawn_with_stderr(&args)?;
    let mut stderr = child.stderr.take().ok_or_else(|| Error::Internal("git clone has no stderr".into()))?;

    // git rewrites progress lines with '\r'; split on both '\r' and '\n'.
    let mut log = String::new();
    let mut line = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = stderr.read(&mut buf)?;
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if b == b'\r' || b == b'\n' {
                if !line.is_empty() {
                    let text = String::from_utf8_lossy(&line).trim().to_string();
                    if !text.is_empty() {
                        progress(&text);
                        log.push_str(&text);
                        log.push('\n');
                    }
                    line.clear();
                }
            } else {
                line.push(b);
            }
        }
    }
    if !line.is_empty() {
        let text = String::from_utf8_lossy(&line).trim().to_string();
        progress(&text);
        log.push_str(&text);
    }
    let status = child.wait()?;
    if !status.success() {
        return Err(git_error(
            &args,
            Output { stdout: Vec::new(), stderr: last_lines(&log, 20), code: status.code() },
        ));
    }
    Ok(dest)
}

fn last_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}
