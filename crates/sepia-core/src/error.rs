use serde::Serialize;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not a git repository: {0}")]
    NotARepo(String),
    #[error("{message}")]
    GitFailed {
        message: String,
        stderr: String,
        exit_code: Option<i32>,
    },
    #[error("invalid params: {0}")]
    InvalidParams(String),
    #[error("unknown method: {0}")]
    UnknownMethod(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("internal error: {0}")]
    Internal(String),
    /// No usable credentials for a GitHub / GitLab host (`detail` = the host).
    #[error("connect your {host} account to use pull requests")]
    AuthRequired { host: String },
    /// The GitHub / GitLab API answered with an error.
    #[error("{message}")]
    Forge { status: u16, message: String },
    /// The API could not be reached at all.
    #[error("could not reach {0}")]
    Network(String),
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Error::NotARepo(_) => "not_a_repo",
            Error::GitFailed { stderr, .. } => {
                let s = stderr.to_ascii_lowercase();
                if s.contains("would be overwritten by") {
                    // local (tracked or untracked) files block a merge/checkout
                    "local_changes"
                } else if s.contains("not possible to fast-forward") {
                    "diverged"
                } else if s.contains("not fully merged") {
                    "not_merged"
                } else if s.contains("conflict") {
                    "conflict"
                } else if s.contains("could not read from remote")
                    || s.contains("could not resolve host")
                    || s.contains("authentication failed")
                    || s.contains("terminal prompts disabled")
                {
                    "network"
                } else {
                    "git_failed"
                }
            }
            Error::InvalidParams(_) => "invalid_params",
            Error::UnknownMethod(_) => "unknown_method",
            Error::Io(_) | Error::Internal(_) => "internal",
            Error::AuthRequired { .. } => "auth_required",
            Error::Forge { .. } => "forge_error",
            Error::Network(_) => "network",
        }
    }

    pub fn to_payload(&self) -> ErrorPayload {
        let (detail, files) = match self {
            Error::GitFailed { stderr, .. } => (
                Some(truncate(stderr, 4096)),
                (self.code() == "local_changes").then(|| blocking_files(stderr)),
            ),
            Error::AuthRequired { host } => (Some(host.clone()), None),
            _ => (None, None),
        };
        ErrorPayload {
            code: self.code(),
            message: self.to_string(),
            detail,
            files,
        }
    }
}

/// Files listed by git under "... would be overwritten by merge/checkout:" (one per
/// indented line).
fn blocking_files(stderr: &str) -> Vec<String> {
    let mut files = Vec::new();
    let mut in_list = false;
    for line in stderr.lines() {
        if line.contains("would be overwritten by") {
            in_list = true;
            continue;
        }
        if in_list {
            if line.starts_with('\t') || line.starts_with("    ") {
                let f = line.trim();
                if !f.is_empty() && !files.iter().any(|x| x == f) {
                    files.push(f.to_string());
                }
            } else {
                in_list = false;
            }
        }
    }
    files
}

#[derive(Debug, Serialize)]
pub struct ErrorPayload {
    pub code: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// For `local_changes`: the files git refused to overwrite.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<String>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_changes_lists_tracked_and_untracked_files() {
        let stderr = "error: Your local changes to the following files would be overwritten by merge:\n\tuv.lock\n\tsrc/a b.py\nPlease commit your changes or stash them before you merge.\nerror: The following untracked working tree files would be overwritten by merge:\n\tnew.txt\nPlease move or remove them before you merge.\nAborting";
        let e = Error::GitFailed { message: "x".into(), stderr: stderr.into(), exit_code: Some(1) };
        assert_eq!(e.code(), "local_changes");
        assert_eq!(e.to_payload().files.unwrap(), vec!["uv.lock", "src/a b.py", "new.txt"]);
    }

    #[test]
    fn diverged_code() {
        let e = Error::GitFailed {
            message: "x".into(),
            stderr: "hint: Diverging branches can't be fast-forwarded\nfatal: Not possible to fast-forward, aborting.".into(),
            exit_code: Some(128),
        };
        assert_eq!(e.code(), "diverged");
        assert!(e.to_payload().files.is_none());
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}
