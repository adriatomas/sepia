//! Thin, safe wrapper around the system `git` binary.

pub mod parse;

use crate::error::{Error, Result};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// Extra directories a GUI app launched from Finder does not have on its PATH
/// (Homebrew git, gpg, pinentry, git-lfs…).
const EXTRA_PATHS: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"];

fn git_binary() -> &'static PathBuf {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        if let Ok(custom) = std::env::var("GITOCEAN_GIT") {
            return PathBuf::from(custom);
        }
        for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
            let candidate = Path::new(dir).join("git");
            if candidate.exists() {
                return candidate;
            }
        }
        PathBuf::from("git")
    })
}

pub(crate) fn search_path() -> String {
    let current = std::env::var("PATH").unwrap_or_default();
    let mut parts: Vec<&str> = current.split(':').filter(|s| !s.is_empty()).collect();
    for extra in EXTRA_PATHS {
        if !parts.contains(extra) {
            parts.push(extra);
        }
    }
    parts.join(":")
}

#[derive(Debug, Clone)]
pub struct Git {
    workdir: PathBuf,
}

/// Raw result of a git invocation that is allowed to "fail" (e.g. `diff --no-index`).
pub struct Output {
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub code: Option<i32>,
}

impl Git {
    pub fn new(workdir: impl Into<PathBuf>) -> Self {
        Self {
            workdir: workdir.into(),
        }
    }

    pub fn workdir(&self) -> &Path {
        &self.workdir
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(git_binary());
        cmd.current_dir(&self.workdir)
            .env("GIT_TERMINAL_PROMPT", "0")
            // never open an editor: there is no terminal (continue/merge keep the prepared message)
            .env("GIT_EDITOR", "true")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("LC_ALL", "C")
            .env("PATH", search_path())
            .args(["-c", "core.quotepath=false", "-c", "color.ui=false"])
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd
    }

    /// Spawn git with stdout piped for incremental reading (e.g. a long `git log`).
    pub fn spawn(&self, args: &[&str]) -> Result<std::process::Child> {
        let mut cmd = self.command(args);
        cmd.stdin(Stdio::null()).stderr(Stdio::null());
        cmd.spawn().map_err(|e| {
            Error::Internal(format!("could not start git ({}): {e}", git_binary().display()))
        })
    }

    /// Spawn git with stderr piped (progress output) and stdout discarded.
    pub fn spawn_with_stderr(&self, args: &[&str]) -> Result<std::process::Child> {
        let mut cmd = self.command(args);
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        cmd.spawn().map_err(|e| {
            Error::Internal(format!("could not start git ({}): {e}", git_binary().display()))
        })
    }

    /// Run git and return the raw output whatever the exit code.
    pub fn exec(&self, args: &[&str], input: Option<&[u8]>) -> Result<Output> {
        let mut cmd = self.command(args);
        cmd.stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        let mut child = cmd.spawn().map_err(|e| {
            Error::Internal(format!("could not start git ({}): {e}", git_binary().display()))
        })?;
        if let Some(data) = input {
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(data)?;
            }
        }
        let out = child.wait_with_output()?;
        Ok(Output {
            stdout: out.stdout,
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
            code: out.status.code(),
        })
    }

    /// Run git, failing on a non-zero exit code.
    pub fn run(&self, args: &[&str]) -> Result<Vec<u8>> {
        self.run_input(args, None)
    }

    /// Like [`Git::run`] with extra environment variables (e.g. GIT_SEQUENCE_EDITOR).
    pub fn run_env(&self, args: &[&str], envs: &[(&str, &str)]) -> Result<Vec<u8>> {
        let mut cmd = self.command(args);
        cmd.stdin(Stdio::null());
        for (k, v) in envs {
            cmd.env(k, v);
        }
        let out = cmd.output().map_err(|e| {
            Error::Internal(format!("could not start git ({}): {e}", git_binary().display()))
        })?;
        let output = Output {
            stdout: out.stdout,
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
            code: out.status.code(),
        };
        if output.code == Some(0) {
            Ok(output.stdout)
        } else {
            Err(git_error(args, output))
        }
    }

    pub fn run_input(&self, args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>> {
        let out = self.exec(args, input)?;
        if out.code == Some(0) {
            Ok(out.stdout)
        } else {
            Err(git_error(args, out))
        }
    }

    /// Run git and return stdout as (lossy) UTF-8.
    pub fn text(&self, args: &[&str]) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.run(args)?).into_owned())
    }
}

pub(crate) fn git_error(args: &[&str], out: Output) -> Error {
    // Some failures (e.g. "nothing to commit") are reported on stdout.
    let stdout = String::from_utf8_lossy(&out.stdout);
    let from_stdout = out.stderr.trim().is_empty();
    let source = if from_stdout {
        stdout.trim()
    } else {
        out.stderr.as_str()
    };
    let lines = source.lines().map(str::trim).filter(|l| !l.is_empty());
    // stderr: the `fatal:`/`error:` line carries the reason; stdout (e.g. "nothing
    // to commit"): the summary is the last line.
    let chosen = if from_stdout {
        lines.last()
    } else {
        let all: Vec<&str> = lines.collect();
        all.iter()
            .find(|l| l.starts_with("fatal:") || l.starts_with("error:"))
            .or(all.first())
            .copied()
    };
    let first_line = chosen
        .unwrap_or("")
        .trim_start_matches("fatal: ")
        .trim_start_matches("error: ")
        .to_string();
    let verb = args.iter().find(|a| !a.starts_with('-')).copied().unwrap_or("git");
    let message = if first_line.is_empty() {
        format!("git {verb} failed (exit {:?})", out.code)
    } else {
        format!("git {verb}: {first_line}")
    };
    Error::GitFailed {
        message,
        stderr: source.to_string(),
        exit_code: out.code,
    }
}
