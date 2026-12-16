//! Partial patches: one hunk, or some lines of one hunk, out of a single-file diff,
//! ready for `git apply` (to stage, unstage or discard just that part).
//!
//! Line indices refer to the body lines of the hunk in diff order — the same order
//! the UI receives in `Hunk.lines` (context, `+`, `-` and `\ No newline` markers).

/// Which way the patch will be applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Apply {
    /// `git apply` (e.g. stage worktree changes into the index).
    Forward,
    /// `git apply -R` (e.g. unstage, or discard from the worktree).
    Reverse,
}

struct Parsed<'a> {
    header: Vec<&'a str>,
    hunks: Vec<(&'a str, Vec<&'a str>)>,
}

fn parse(diff: &str) -> Parsed<'_> {
    let mut header = Vec::new();
    let mut hunks: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in diff.lines() {
        if line.starts_with("@@") {
            hunks.push((line, Vec::new()));
        } else if let Some((_, body)) = hunks.last_mut() {
            body.push(line);
        } else {
            header.push(line);
        }
    }
    Parsed { header, hunks }
}

/// Number of hunks in a single-file diff.
pub fn hunk_count(diff: &str) -> usize {
    parse(diff).hunks.len()
}

/// One `+`/`-` line with its optional "\ No newline at end of file" marker.
struct Change<'a> {
    index: usize,
    line: &'a str,
    marker: Option<&'a str>,
}

/// Build a patch with only hunk `hunk` (and, if given, only `lines` of it).
///
/// Unselected lines are turned into context or dropped so that the result still
/// applies: going forward an unselected `-` stays as context and an unselected `+`
/// disappears; in reverse it is the other way round. Hunk line counts are left for
/// `git apply --recount` to fix.
///
/// Inside a block of changes git lists every `-` before every `+`. Turning an
/// unselected `-` into context in place would move the selected `+` lines after it
/// (staging "line 2 → LINE TWO" out of a two-line replacement would yield
/// `line 3, LINE TWO`). So the i-th removed line is paired with the i-th added line
/// and each pair is emitted together, which keeps replacements in their place.
pub fn partial(diff: &str, hunk: usize, lines: Option<&[usize]>, apply: Apply) -> Option<String> {
    let parsed = parse(diff);
    let (head, body) = parsed.hunks.get(hunk)?;
    if parsed.header.is_empty() {
        return None;
    }
    let selected = |i: usize| lines.map_or(true, |l| l.contains(&i));
    let mut out_body: Vec<String> = Vec::new();
    let mut changed = false;

    let emit = |c: &Change, out: &mut Vec<String>, changed: &mut bool| {
        let is_del = c.line.starts_with('-');
        let line = if selected(c.index) {
            *changed = true;
            Some(c.line.to_string())
        } else if is_del == (apply == Apply::Forward) {
            // forward: unselected removal stays; reverse: unselected addition stays
            Some(format!(" {}", &c.line[1..]))
        } else {
            None
        };
        if let Some(l) = line {
            out.push(l);
            if let Some(m) = c.marker {
                out.push(m.to_string());
            }
        }
    };

    let mut i = 0;
    while i < body.len() {
        let line = body[i];
        if !(line.starts_with('-') || line.starts_with('+')) {
            if !line.starts_with('\\') {
                out_body.push(line.to_string());
            }
            i += 1;
            continue;
        }
        // collect one block of consecutive changes
        let (mut dels, mut adds) = (Vec::new(), Vec::new());
        while i < body.len() && (body[i].starts_with('-') || body[i].starts_with('+')) {
            let marker = body.get(i + 1).filter(|l| l.starts_with('\\')).copied();
            let c = Change { index: i, line: body[i], marker };
            if body[i].starts_with('-') { dels.push(c) } else { adds.push(c) }
            i += if marker.is_some() { 2 } else { 1 };
        }
        if lines.is_none() {
            // whole hunk: keep git's order exactly
            for c in dels.iter().chain(adds.iter()) {
                emit(c, &mut out_body, &mut changed);
            }
            continue;
        }
        for k in 0..dels.len().max(adds.len()) {
            if let Some(d) = dels.get(k) {
                emit(d, &mut out_body, &mut changed);
            }
            if let Some(a) = adds.get(k) {
                emit(a, &mut out_body, &mut changed);
            }
        }
    }
    if !changed {
        return None;
    }
    let mut out = String::new();
    for h in &parsed.header {
        out.push_str(h);
        out.push('\n');
    }
    out.push_str(head);
    out.push('\n');
    for l in out_body {
        out.push_str(&l);
        out.push('\n');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n@@ -1,4 +1,4 @@\n a\n-b\n+B\n c\n-d\n+D\n@@ -10,2 +10,3 @@\n x\n+y\n z\n";

    #[test]
    fn whole_hunk() {
        let p = partial(DIFF, 1, None, Apply::Forward).unwrap();
        assert!(p.starts_with("diff --git a/f b/f\n"));
        assert!(p.contains("@@ -10,2 +10,3 @@\n x\n+y\n z\n"));
        assert!(!p.contains("-b"), "other hunks are not included");
        assert_eq!(hunk_count(DIFF), 2);
    }

    #[test]
    fn some_lines_forward() {
        // body of hunk 0: [" a", "-b", "+B", " c", "-d", "+D"]; select only the b→B change
        let p = partial(DIFF, 0, Some(&[1, 2]), Apply::Forward).unwrap();
        assert!(p.ends_with("@@ -1,4 +1,4 @@\n a\n-b\n+B\n c\n d\n"), "{p}");
    }

    #[test]
    fn some_lines_reverse() {
        let p = partial(DIFF, 0, Some(&[4, 5]), Apply::Reverse).unwrap();
        // unselected "+B" stays as context, unselected "-b" is dropped
        assert!(p.ends_with("@@ -1,4 +1,4 @@\n a\n B\n c\n-d\n+D\n"), "{p}");
    }

    // git groups a two-line replacement as "-l2 -l3 +L2 +L3"
    const REPLACE: &str = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,4 +1,4 @@\n l1\n-l2\n-l3\n+L2\n+L3\n l4\n";

    #[test]
    fn staging_the_first_pair_keeps_it_in_place() {
        // select "-l2" (1) and "+L2" (3): result must be l1, L2, l3, l4
        let p = partial(REPLACE, 0, Some(&[1, 3]), Apply::Forward).unwrap();
        assert!(p.ends_with("@@ -1,4 +1,4 @@\n l1\n-l2\n+L2\n l3\n l4\n"), "{p}");
    }

    #[test]
    fn staging_the_second_pair_keeps_it_in_place() {
        // select "-l3" (2) and "+L3" (4): result must be l1, l2, L3, l4
        let p = partial(REPLACE, 0, Some(&[2, 4]), Apply::Forward).unwrap();
        assert!(p.ends_with("@@ -1,4 +1,4 @@\n l1\n l2\n-l3\n+L3\n l4\n"), "{p}");
    }

    #[test]
    fn unstaging_one_pair_in_reverse() {
        // index has L2,L3; unstage only the second pair → index becomes l1, L2, l3, l4
        let p = partial(REPLACE, 0, Some(&[2, 4]), Apply::Reverse).unwrap();
        assert!(p.ends_with("@@ -1,4 +1,4 @@\n l1\n L2\n-l3\n+L3\n l4\n"), "{p}");
    }

    #[test]
    fn nothing_selected_or_bad_index() {
        assert!(partial(DIFF, 0, Some(&[0, 3]), Apply::Forward).is_none(), "only context selected");
        assert!(partial(DIFF, 5, None, Apply::Forward).is_none());
    }

    #[test]
    fn no_newline_marker_follows_its_line() {
        let diff = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+c\n\\ No newline at end of file\n";
        // stage only the deletion of "b": the "+c" line and its marker are dropped
        let p = partial(diff, 0, Some(&[1]), Apply::Forward).unwrap();
        assert!(p.ends_with("@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n"), "{p}");
    }
}
