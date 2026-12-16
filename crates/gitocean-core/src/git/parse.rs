//! Parsers for git's machine-readable output. Pure functions, unit-tested with
//! captured samples.

use crate::model::*;

pub const FS: char = '\x1f'; // field separator
pub const RS: char = '\x1e'; // record separator

/// `git log --format=LOG_FORMAT`
pub const LOG_FORMAT: &str = "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%s%x1e";
/// `git show -s --format=SHOW_FORMAT`
pub const SHOW_FORMAT: &str = "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%cn%x1f%ce%x1f%ct%x1f%s%x1f%b";
/// `git for-each-ref --format=REF_FORMAT`
pub const REF_FORMAT: &str =
    "--format=%(refname)%1f%(objectname)%1f%(*objectname)%1f%(upstream:short)%1f%(upstream:track)%1f%(HEAD)";
/// `git stash list --format=STASH_FORMAT`
pub const STASH_FORMAT: &str = "--format=%H%x1f%gd%x1f%s";

pub fn parse_log(text: &str) -> Vec<Commit> {
    text.split(RS)
        .map(|r| r.trim_start_matches(['\n', '\r']))
        .filter(|r| !r.is_empty())
        .filter_map(|record| {
            let f: Vec<&str> = record.splitn(6, FS).collect();
            if f.len() < 6 || f[0].len() < 7 {
                return None;
            }
            Some(Commit {
                sha: f[0].to_string(),
                parents: f[1].split_whitespace().map(str::to_string).collect(),
                author: f[2].to_string(),
                email: f[3].to_string(),
                time: f[4].trim().parse().unwrap_or(0),
                subject: f[5].trim_end_matches(['\n', '\r']).to_string(),
            })
        })
        .collect()
}

pub fn parse_commit_detail(text: &str) -> Option<CommitDetail> {
    let f: Vec<&str> = text.splitn(10, FS).collect();
    if f.len() < 10 {
        return None;
    }
    Some(CommitDetail {
        sha: f[0].trim().to_string(),
        parents: f[1].split_whitespace().map(str::to_string).collect(),
        author: f[2].to_string(),
        email: f[3].to_string(),
        time: f[4].trim().parse().unwrap_or(0),
        committer: f[5].to_string(),
        committer_email: f[6].to_string(),
        commit_time: f[7].trim().parse().unwrap_or(0),
        subject: f[8].to_string(),
        body: f[9].trim_end().to_string(),
        files: Vec::new(),
    })
}

/// Parses `[ahead 1, behind 2]`, `[ahead 3]`, `[gone]`, ``.
pub fn parse_track(track: &str) -> (u32, u32, bool) {
    let inner = track.trim().trim_start_matches('[').trim_end_matches(']');
    if inner == "gone" {
        return (0, 0, true);
    }
    let mut ahead = 0;
    let mut behind = 0;
    for part in inner.split(',') {
        let mut it = part.split_whitespace();
        match (it.next(), it.next().and_then(|n| n.parse::<u32>().ok())) {
            (Some("ahead"), Some(n)) => ahead = n,
            (Some("behind"), Some(n)) => behind = n,
            _ => {}
        }
    }
    (ahead, behind, false)
}

pub struct ParsedRefs {
    pub local: Vec<Branch>,
    pub remote: Vec<Branch>,
    pub tags: Vec<Tag>,
}

pub fn parse_refs(text: &str) -> ParsedRefs {
    let mut out = ParsedRefs {
        local: Vec::new(),
        remote: Vec::new(),
        tags: Vec::new(),
    };
    for line in text.lines() {
        let f: Vec<&str> = line.split(FS).collect();
        if f.len() < 6 {
            continue;
        }
        let (full, sha, peeled, upstream, track, head) = (f[0], f[1], f[2], f[3], f[4], f[5]);
        if let Some(name) = full.strip_prefix("refs/heads/") {
            let (ahead, behind, gone) = parse_track(track);
            out.local.push(Branch {
                name: name.to_string(),
                full: full.to_string(),
                sha: sha.to_string(),
                upstream: (!upstream.is_empty()).then(|| upstream.to_string()),
                ahead,
                behind,
                gone,
                is_head: head.trim() == "*",
            });
        } else if let Some(name) = full.strip_prefix("refs/remotes/") {
            if name.ends_with("/HEAD") {
                continue; // symbolic origin/HEAD
            }
            out.remote.push(Branch {
                name: name.to_string(),
                full: full.to_string(),
                sha: sha.to_string(),
                upstream: None,
                ahead: 0,
                behind: 0,
                gone: false,
                is_head: false,
            });
        } else if let Some(name) = full.strip_prefix("refs/tags/") {
            let target = if peeled.is_empty() { sha } else { peeled };
            out.tags.push(Tag {
                name: name.to_string(),
                sha: target.to_string(),
            });
        }
    }
    out
}

pub fn parse_stashes(text: &str) -> Vec<Stash> {
    text.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.splitn(3, FS).collect();
            (f.len() == 3).then(|| Stash {
                sha: f[0].to_string(),
                selector: f[1].to_string(),
                message: f[2].to_string(),
            })
        })
        .collect()
}

/// `git status --porcelain=v2 -z --branch --untracked-files=all`
pub fn parse_status_v2(raw: &[u8]) -> Status {
    let text = String::from_utf8_lossy(raw);
    let mut tokens = text.split('\0').peekable();
    let mut st = Status::default();

    while let Some(tok) = tokens.next() {
        if tok.is_empty() {
            continue;
        }
        if let Some(header) = tok.strip_prefix("# ") {
            let (key, value) = header.split_once(' ').unwrap_or((header, ""));
            match key {
                "branch.oid" if value != "(initial)" => st.branch.oid = Some(value.to_string()),
                "branch.head" if value != "(detached)" => st.branch.head = Some(value.to_string()),
                "branch.upstream" => st.branch.upstream = Some(value.to_string()),
                "branch.ab" => {
                    for part in value.split_whitespace() {
                        if let Some(n) = part.strip_prefix('+') {
                            st.branch.ahead = n.parse().unwrap_or(0);
                        } else if let Some(n) = part.strip_prefix('-') {
                            st.branch.behind = n.parse().unwrap_or(0);
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        let kind = tok.as_bytes()[0];
        match kind {
            b'1' => {
                // 1 XY sub mH mI mW hH hI path
                let f: Vec<&str> = tok.splitn(9, ' ').collect();
                if f.len() == 9 {
                    push_xy(&mut st, f[1], f[8], None);
                }
            }
            b'2' => {
                // 2 XY sub mH mI mW hH hI Xscore path \0 origPath
                let f: Vec<&str> = tok.splitn(10, ' ').collect();
                let orig = tokens.next().map(str::to_string);
                if f.len() == 10 {
                    push_xy(&mut st, f[1], f[9], orig);
                }
            }
            b'u' => {
                // u XY sub m1 m2 m3 mW h1 h2 h3 path
                let f: Vec<&str> = tok.splitn(11, ' ').collect();
                if f.len() == 11 {
                    st.conflicted.push(FileChange {
                        path: f[10].to_string(),
                        old_path: None,
                        status: "U".into(),
                    });
                }
            }
            b'?' => st.unstaged.push(FileChange {
                path: tok[2..].to_string(),
                old_path: None,
                status: "?".into(),
            }),
            _ => {} // '!' ignored files
        }
    }
    st
}

fn push_xy(st: &mut Status, xy: &str, path: &str, orig: Option<String>) {
    let mut chars = xy.chars();
    let x = chars.next().unwrap_or('.');
    let y = chars.next().unwrap_or('.');
    if x != '.' {
        st.staged.push(FileChange {
            path: path.to_string(),
            old_path: if matches!(x, 'R' | 'C') { orig.clone() } else { None },
            status: x.to_string(),
        });
    }
    if y != '.' {
        st.unstaged.push(FileChange {
            path: path.to_string(),
            old_path: None,
            status: y.to_string(),
        });
    }
}

/// `git show --format= --name-status -z …`: `M\0path\0R100\0old\0new\0…`
pub fn parse_name_status_z(raw: &[u8]) -> Vec<FileChange> {
    let text = String::from_utf8_lossy(raw);
    let mut tokens = text.split('\0').filter(|t| !t.is_empty());
    let mut files = Vec::new();
    while let Some(status) = tokens.next() {
        let letter = status.trim().chars().next().unwrap_or('M');
        if matches!(letter, 'R' | 'C') {
            let old = tokens.next().unwrap_or_default().to_string();
            let new = tokens.next().unwrap_or_default().to_string();
            files.push(FileChange {
                path: new,
                old_path: Some(old),
                status: letter.to_string(),
            });
        } else if let Some(path) = tokens.next() {
            files.push(FileChange {
                path: path.to_string(),
                old_path: None,
                status: letter.to_string(),
            });
        }
    }
    files
}

/// Parse a unified diff of (at most) one file. Lines beyond `max_lines` are
/// dropped and `truncated` is set.
pub fn parse_diff(text: &str, path: &str, max_lines: usize) -> FileDiff {
    let mut diff = FileDiff {
        path: path.to_string(),
        ..Default::default()
    };
    let mut total = 0usize;
    let mut old_no = 0u32;
    let mut new_no = 0u32;
    let mut in_hunk = false;

    for line in text.lines() {
        if line.starts_with("diff --git ") {
            in_hunk = false;
            continue;
        }
        if !in_hunk {
            if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
                diff.binary = true;
            }
            if !line.starts_with("@@") {
                continue;
            }
        }
        if line.starts_with("@@") {
            if let Some(h) = parse_hunk_header(line) {
                old_no = h.old_start;
                new_no = h.new_start;
                diff.hunks.push(h);
                in_hunk = true;
            }
            continue;
        }
        let Some(hunk) = diff.hunks.last_mut() else { continue };
        let (kind, body) = match line.as_bytes().first() {
            Some(b'+') => (LineKind::Add, &line[1..]),
            Some(b'-') => (LineKind::Del, &line[1..]),
            Some(b' ') => (LineKind::Ctx, &line[1..]),
            Some(b'\\') => (LineKind::Meta, line),
            None => (LineKind::Ctx, ""),
            _ => (LineKind::Ctx, line),
        };
        match kind {
            LineKind::Add => diff.additions += 1,
            LineKind::Del => diff.deletions += 1,
            _ => {}
        }
        total += 1;
        if total > max_lines {
            diff.truncated = true;
            continue; // keep counting additions/deletions
        }
        let (old, new) = match kind {
            LineKind::Add => {
                new_no += 1;
                (None, Some(new_no - 1))
            }
            LineKind::Del => {
                old_no += 1;
                (Some(old_no - 1), None)
            }
            LineKind::Ctx => {
                old_no += 1;
                new_no += 1;
                (Some(old_no - 1), Some(new_no - 1))
            }
            LineKind::Meta => (None, None),
        };
        hunk.lines.push(DiffLine {
            kind,
            text: body.to_string(),
            old,
            new,
        });
    }
    diff
}

fn parse_hunk_header(line: &str) -> Option<Hunk> {
    // @@ -a[,b] +c[,d] @@ context
    let rest = line.strip_prefix("@@ ")?;
    let end = rest.find(" @@")?;
    let mut ranges = rest[..end].split_whitespace();
    let (old_start, old_lines) = parse_range(ranges.next()?.strip_prefix('-')?);
    let (new_start, new_lines) = parse_range(ranges.next()?.strip_prefix('+')?);
    Some(Hunk {
        header: line.to_string(),
        old_start,
        old_lines,
        new_start,
        new_lines,
        lines: Vec::new(),
    })
}

fn parse_range(s: &str) -> (u32, u32) {
    match s.split_once(',') {
        Some((a, b)) => (a.parse().unwrap_or(0), b.parse().unwrap_or(0)),
        None => (s.parse().unwrap_or(0), 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_records_with_tricky_subjects() {
        let text = "aaaaaaaa1\x1fbbbbbbbb2 cccccccc3\x1fJosé Núñez\x1fjose@example.com\x1f1700000000\x1fMerge: a, b | c\x1e\n\
                    bbbbbbbb2\x1f\x1fAna\x1fana@x.org\x1f1690000000\x1f\x1e\n";
        let log = parse_log(text);
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].parents, vec!["bbbbbbbb2", "cccccccc3"]);
        assert_eq!(log[0].author, "José Núñez");
        assert_eq!(log[0].subject, "Merge: a, b | c");
        assert_eq!(log[0].time, 1_700_000_000);
        assert!(log[1].parents.is_empty());
        assert_eq!(log[1].subject, "");
    }

    #[test]
    fn track_info() {
        assert_eq!(parse_track("[ahead 1, behind 2]"), (1, 2, false));
        assert_eq!(parse_track("[behind 7]"), (0, 7, false));
        assert_eq!(parse_track("[gone]"), (0, 0, true));
        assert_eq!(parse_track(""), (0, 0, false));
    }

    #[test]
    fn refs_split_by_kind_and_skip_symbolic_head() {
        let text = "refs/heads/main\x1f111\x1f\x1forigin/main\x1f[ahead 1]\x1f*\n\
                    refs/heads/feat/x y\x1f222\x1f\x1f\x1f\x1f \n\
                    refs/remotes/origin/HEAD\x1f111\x1f\x1f\x1f\x1f \n\
                    refs/remotes/origin/main\x1f110\x1f\x1f\x1f\x1f \n\
                    refs/tags/v1\x1f999\x1f333\x1f\x1f\x1f \n\
                    refs/tags/light\x1f444\x1f\x1f\x1f\x1f \n";
        let r = parse_refs(text);
        assert_eq!(r.local.len(), 2);
        assert!(r.local[0].is_head);
        assert_eq!(r.local[0].upstream.as_deref(), Some("origin/main"));
        assert_eq!(r.local[0].ahead, 1);
        assert_eq!(r.local[1].name, "feat/x y");
        assert!(!r.local[1].is_head);
        assert_eq!(r.remote.len(), 1);
        assert_eq!(r.remote[0].name, "origin/main");
        assert_eq!(r.tags[0].sha, "333", "annotated tag is peeled");
        assert_eq!(r.tags[1].sha, "444");
    }

    #[test]
    fn status_porcelain_v2() {
        let raw = b"# branch.oid abc\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\0\
1 .M N... 100644 100644 100644 h1 h2 src/a b.rs\0\
1 A. N... 000000 100644 100644 h1 h2 new.txt\0\
1 MM N... 100644 100644 100644 h1 h2 both.txt\0\
2 R. N... 100644 100644 100644 h1 h2 R100 renamed.txt\0original.txt\0\
u UU N... 100644 100644 100644 100644 h1 h2 h3 conflict.txt\0\
? untracked dir/file.txt\0";
        let st = parse_status_v2(raw);
        assert_eq!(st.branch.head.as_deref(), Some("main"));
        assert_eq!(st.branch.upstream.as_deref(), Some("origin/main"));
        assert_eq!((st.branch.ahead, st.branch.behind), (2, 1));
        let staged: Vec<_> = st.staged.iter().map(|f| (f.status.as_str(), f.path.as_str())).collect();
        assert_eq!(staged, vec![("A", "new.txt"), ("M", "both.txt"), ("R", "renamed.txt")]);
        assert_eq!(st.staged[2].old_path.as_deref(), Some("original.txt"));
        let unstaged: Vec<_> = st.unstaged.iter().map(|f| (f.status.as_str(), f.path.as_str())).collect();
        assert_eq!(unstaged, vec![("M", "src/a b.rs"), ("M", "both.txt"), ("?", "untracked dir/file.txt")]);
        assert_eq!(st.conflicted[0].path, "conflict.txt");
    }

    #[test]
    fn status_initial_and_detached() {
        let st = parse_status_v2(b"# branch.oid (initial)\0# branch.head (detached)\0");
        assert_eq!(st.branch.oid, None);
        assert_eq!(st.branch.head, None);
        assert!(st.is_clean());
    }

    #[test]
    fn name_status_with_renames() {
        let raw = b"M\0src/main.rs\0R087\0old name.txt\0new name.txt\0A\0x\0";
        let files = parse_name_status_z(raw);
        assert_eq!(files.len(), 3);
        assert_eq!(files[1].status, "R");
        assert_eq!(files[1].old_path.as_deref(), Some("old name.txt"));
        assert_eq!(files[1].path, "new name.txt");
        assert_eq!(files[2].path, "x");
    }

    #[test]
    fn unified_diff_with_line_numbers() {
        let text = "diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n@@ -1,3 +1,3 @@ fn main\n a\n-b\n+B\n c\n@@ -10 +10,2 @@\n x\n+y\n\\ No newline at end of file\n";
        let d = parse_diff(text, "f", 1000);
        assert!(!d.binary && !d.truncated);
        assert_eq!(d.hunks.len(), 2);
        assert_eq!((d.additions, d.deletions), (2, 1));
        let h = &d.hunks[0];
        assert_eq!((h.old_start, h.old_lines, h.new_start, h.new_lines), (1, 3, 1, 3));
        assert_eq!(h.lines[1].kind, LineKind::Del);
        assert_eq!(h.lines[1].old, Some(2));
        assert_eq!(h.lines[2].kind, LineKind::Add);
        assert_eq!(h.lines[2].new, Some(2));
        assert_eq!(h.lines[3].old, Some(3));
        assert_eq!(h.lines[3].new, Some(3));
        let h2 = &d.hunks[1];
        assert_eq!((h2.old_start, h2.old_lines), (10, 1));
        assert_eq!(h2.lines[1].new, Some(11));
        assert_eq!(h2.lines[2].kind, LineKind::Meta);
    }

    #[test]
    fn diff_lines_starting_with_markers_inside_content() {
        // a context line whose content starts with "--- " must not end the hunk
        let text = "@@ -1,2 +1,2 @@\n --- not a header\n-+old\n++new\n";
        let d = parse_diff(text, "f", 1000);
        assert_eq!(d.hunks[0].lines[0].text, "--- not a header");
        assert_eq!(d.hunks[0].lines[1].text, "+old");
        assert_eq!(d.hunks[0].lines[2].text, "+new");
    }

    #[test]
    fn binary_and_truncation() {
        let d = parse_diff("diff --git a/i b/i\nBinary files a/i and b/i differ\n", "i", 10);
        assert!(d.binary);
        let big: String = std::iter::once("@@ -0,0 +1,50 @@\n".to_string())
            .chain((0..50).map(|i| format!("+line {i}\n")))
            .collect();
        let d = parse_diff(&big, "big", 20);
        assert!(d.truncated);
        assert_eq!(d.hunks[0].lines.len(), 20);
        assert_eq!(d.additions, 50);
    }

    #[test]
    fn commit_detail_with_multiline_body() {
        let text = "abc\x1fp1 p2\x1fAna\x1fana@x\x1f100\x1fBob\x1fbob@x\x1f200\x1fSubject\x1fLine 1\n\nLine 3\x1f with sep\n";
        let c = parse_commit_detail(text).unwrap();
        assert_eq!(c.parents.len(), 2);
        assert_eq!(c.committer, "Bob");
        assert_eq!(c.commit_time, 200);
        assert_eq!(c.body, "Line 1\n\nLine 3\x1f with sep");
    }
}

/// `git log --follow --format=%x1e%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%s --name-status -- path`
pub fn parse_file_history(text: &str) -> Vec<FileCommit> {
    text.split(RS)
        .filter(|r| !r.trim().is_empty())
        .filter_map(|record| {
            let mut lines = record.lines();
            let f: Vec<&str> = lines.next()?.splitn(6, FS).collect();
            if f.len() < 6 {
                return None;
            }
            // last non-empty name-status line: "M\tpath" or "R087\told\tnew"
            let ns = lines.filter(|l| !l.trim().is_empty()).last().unwrap_or("");
            let parts: Vec<&str> = ns.split('\t').collect();
            let status = parts.first().and_then(|s| s.chars().next()).unwrap_or('M').to_string();
            let (path, old_path) = match parts.len() {
                3 => (parts[2].to_string(), Some(parts[1].to_string())),
                2 => (parts[1].to_string(), None),
                _ => (String::new(), None),
            };
            Some(FileCommit {
                short: f[0].chars().take(7).collect(),
                sha: f[0].to_string(),
                parents: f[1].split_whitespace().map(str::to_string).collect(),
                author: f[2].to_string(),
                email: f[3].to_string(),
                time: f[4].trim().parse().unwrap_or(0),
                subject: f[5].to_string(),
                path,
                old_path,
                status,
            })
        })
        .collect()
}

/// `git blame --porcelain`: a header line per blamed line (`sha orig final [n]`),
/// commit metadata the first time a commit appears, then the content after a tab.
pub fn parse_blame(text: &str) -> Blame {
    let mut blame = Blame::default();
    let mut current: Option<(String, u32)> = None;
    let mut meta: Option<BlameCommit> = None;
    for line in text.lines() {
        if let Some(content) = line.strip_prefix('\t') {
            if let Some((sha, n)) = current.take() {
                if let Some(m) = meta.take() {
                    blame.commits.entry(sha.clone()).or_insert(m);
                }
                blame.lines.push(BlameLine { sha, line: n, text: content.to_string() });
            }
            continue;
        }
        let mut parts = line.splitn(2, ' ');
        let key = parts.next().unwrap_or("");
        let value = parts.next().unwrap_or("");
        if key.len() == 40 && key.chars().all(|c| c.is_ascii_hexdigit()) {
            let final_line = value.split_whitespace().nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
            current = Some((key.to_string(), final_line));
            if !blame.commits.contains_key(key) {
                meta = Some(BlameCommit { author: String::new(), email: String::new(), time: 0, summary: String::new() });
            }
            continue;
        }
        if let Some(m) = meta.as_mut() {
            match key {
                "author" => m.author = value.to_string(),
                "author-mail" => m.email = value.trim_matches(['<', '>']).to_string(),
                "author-time" => m.time = value.parse().unwrap_or(0),
                "summary" => m.summary = value.to_string(),
                _ => {}
            }
        }
    }
    blame
}

#[cfg(test)]
mod history_blame_tests {
    use super::*;

    #[test]
    fn history_with_rename() {
        let text = "\x1eaaa1111\x1fppp\x1fAna\x1fa@x\x1f200\x1fRename it\n\nR090\told.txt\tnew.txt\n\x1ebbb2222\x1f\x1fAna\x1fa@x\x1f100\x1fAdd\n\nA\told.txt\n";
        let h = parse_file_history(text);
        assert_eq!(h.len(), 2);
        assert_eq!((h[0].status.as_str(), h[0].path.as_str(), h[0].old_path.as_deref()), ("R", "new.txt", Some("old.txt")));
        assert_eq!((h[1].status.as_str(), h[1].path.as_str()), ("A", "old.txt"));
        assert!(h[1].parents.is_empty());
    }

    #[test]
    fn blame_porcelain() {
        let a = "a".repeat(40);
        let b = "b".repeat(40);
        let text = format!(
            "{a} 1 1 2\nauthor Ana\nauthor-mail <ana@x>\nauthor-time 100\nsummary First\nfilename f\n\tline one\n{a} 2 2\n\tline two\n{b} 3 3 1\nauthor Bob\nauthor-mail <bob@x>\nauthor-time 200\nsummary Second\nfilename f\n\t\tindented\n"
        );
        let bl = parse_blame(&text);
        assert_eq!(bl.lines.len(), 3);
        assert_eq!(bl.lines[1].sha, a);
        assert_eq!(bl.lines[1].line, 2);
        assert_eq!(bl.lines[2].text, "\tindented");
        assert_eq!(bl.commits[&a].author, "Ana");
        assert_eq!(bl.commits[&b].email, "bob@x");
        assert_eq!(bl.commits[&b].summary, "Second");
    }
}
