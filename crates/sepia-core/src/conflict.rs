//! Conflict markers → chunks the UI can resolve one by one.
//!
//! Handles the default two-way style and diff3/zdiff3 (`|||||||` base section).

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Chunk {
    /// Lines both sides agree on.
    Common { lines: Vec<String> },
    /// One conflict: our version, their version and, with diff3 style, the base.
    Conflict {
        ours: Vec<String>,
        theirs: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        base: Option<Vec<String>>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictFile {
    pub path: String,
    pub chunks: Vec<Chunk>,
    /// Label after `<<<<<<<` (usually HEAD) and after `>>>>>>>` (the incoming side).
    pub ours_label: String,
    pub theirs_label: String,
    pub trailing_newline: bool,
    /// Binary or unreadable content: only "keep ours / keep theirs" makes sense.
    pub binary: bool,
    /// Which sides exist (a side may have deleted the file).
    pub has_ours: bool,
    pub has_theirs: bool,
}

enum State {
    Normal,
    Ours,
    Base,
    Theirs,
}

/// Split file content with conflict markers into chunks. Returns `(chunks, ours_label,
/// theirs_label)`; malformed markers fall back to plain common text.
pub fn parse(text: &str) -> (Vec<Chunk>, String, String) {
    let mut chunks = Vec::new();
    let mut common: Vec<String> = Vec::new();
    let (mut ours, mut base, mut theirs): (Vec<String>, Vec<String>, Vec<String>) = Default::default();
    let mut has_base = false;
    let (mut ours_label, mut theirs_label) = (String::new(), String::new());
    let mut state = State::Normal;
    let mut pending_raw: Vec<String> = Vec::new(); // raw lines of an open conflict, for recovery

    for line in text.lines() {
        match state {
            State::Normal => {
                if let Some(label) = line.strip_prefix("<<<<<<<") {
                    if !common.is_empty() {
                        chunks.push(Chunk::Common { lines: std::mem::take(&mut common) });
                    }
                    if ours_label.is_empty() {
                        ours_label = label.trim().to_string();
                    }
                    pending_raw = vec![line.to_string()];
                    state = State::Ours;
                } else {
                    common.push(line.to_string());
                }
            }
            State::Ours | State::Base | State::Theirs => {
                pending_raw.push(line.to_string());
                if matches!(state, State::Ours) && line.starts_with("|||||||") {
                    has_base = true;
                    state = State::Base;
                } else if matches!(state, State::Ours | State::Base) && line.starts_with("=======") && line.trim_end() == "=======" {
                    state = State::Theirs;
                } else if matches!(state, State::Theirs) && line.starts_with(">>>>>>>") {
                    if theirs_label.is_empty() {
                        theirs_label = line.trim_start_matches('>').trim().to_string();
                    }
                    chunks.push(Chunk::Conflict {
                        ours: std::mem::take(&mut ours),
                        theirs: std::mem::take(&mut theirs),
                        base: has_base.then(|| std::mem::take(&mut base)),
                    });
                    has_base = false;
                    pending_raw.clear();
                    state = State::Normal;
                } else {
                    match state {
                        State::Ours => ours.push(line.to_string()),
                        State::Base => base.push(line.to_string()),
                        State::Theirs => theirs.push(line.to_string()),
                        State::Normal => unreachable!(),
                    }
                }
            }
        }
    }
    if !matches!(state, State::Normal) {
        // unterminated conflict: keep the raw text as common lines
        common.extend(pending_raw);
    }
    if !common.is_empty() {
        // merge with a preceding common chunk instead of leaving two in a row
        if let Some(Chunk::Common { lines }) = chunks.last_mut() {
            lines.extend(common);
        } else {
            chunks.push(Chunk::Common { lines: common });
        }
    }
    (chunks, ours_label, theirs_label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_way_conflicts() {
        let text = "a\n<<<<<<< HEAD\nmine\n=======\ntheirs 1\ntheirs 2\n>>>>>>> feature\nb\n<<<<<<< HEAD\n=======\nadded\n>>>>>>> feature\n";
        let (chunks, ours, theirs) = parse(text);
        assert_eq!((ours.as_str(), theirs.as_str()), ("HEAD", "feature"));
        assert_eq!(chunks.len(), 4);
        assert_eq!(chunks[0], Chunk::Common { lines: vec!["a".into()] });
        assert_eq!(
            chunks[1],
            Chunk::Conflict { ours: vec!["mine".into()], theirs: vec!["theirs 1".into(), "theirs 2".into()], base: None }
        );
        assert_eq!(chunks[3], Chunk::Conflict { ours: vec![], theirs: vec!["added".into()], base: None });
    }

    #[test]
    fn diff3_base_section() {
        let text = "<<<<<<< ours\nx = 2\n||||||| base\nx = 1\n=======\nx = 3\n>>>>>>> theirs\n";
        let (chunks, _, _) = parse(text);
        assert_eq!(
            chunks,
            vec![Chunk::Conflict { ours: vec!["x = 2".into()], theirs: vec!["x = 3".into()], base: Some(vec!["x = 1".into()]) }]
        );
    }

    #[test]
    fn content_that_merely_looks_like_markers_is_kept() {
        let text = "title\n=========\n<<<<<<< HEAD\nunterminated\n";
        let (chunks, _, _) = parse(text);
        assert_eq!(chunks.len(), 1);
        let Chunk::Common { lines } = &chunks[0] else { panic!() };
        assert_eq!(lines.len(), 4);
    }
}
