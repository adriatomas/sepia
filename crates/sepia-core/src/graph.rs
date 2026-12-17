//! Commit-graph lane layout.
//!
//! Commits arrive in topological order (children before parents). Each lane
//! "waits" for a specific commit. A commit lands on the lowest lane waiting for
//! it (or on a fresh lane if it is a tip); its first parent continues on that
//! lane and any other parents join a lane already waiting for them or open a
//! new one. Lane indices never shift, so pass-through lines stay straight.
//!
//! The layout keeps its state between calls, so a long history can be laid out
//! page by page.

use crate::model::{Half, Segment};

pub const PALETTE_SIZE: u16 = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Lane {
    waiting_for: String,
    color: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowLayout {
    pub lane: u16,
    pub color: u16,
    pub segments: Vec<Segment>,
    pub width: u16,
}

#[derive(Debug, Default, Clone)]
pub struct LaneLayout {
    lanes: Vec<Option<Lane>>,
    next_color: u16,
}

impl LaneLayout {
    pub fn new() -> Self {
        Self::default()
    }

    fn new_color(&mut self) -> u16 {
        let c = self.next_color;
        self.next_color = (self.next_color + 1) % PALETTE_SIZE;
        c
    }

    fn first_free(&mut self) -> usize {
        match self.lanes.iter().position(|l| l.is_none()) {
            Some(i) => i,
            None => {
                self.lanes.push(None);
                self.lanes.len() - 1
            }
        }
    }

    /// Lay out one commit. `parents` in git order (first parent first).
    pub fn push(&mut self, sha: &str, parents: &[String]) -> RowLayout {
        let before = self.lanes.clone();
        let waiting: Vec<usize> = before
            .iter()
            .enumerate()
            .filter_map(|(i, l)| match l {
                Some(l) if l.waiting_for == sha => Some(i),
                _ => None,
            })
            .collect();

        let (node, node_color) = match waiting.first() {
            Some(&i) => (i, before[i].as_ref().map(|l| l.color).unwrap_or(0)),
            None => {
                let i = self.first_free();
                let c = self.new_color();
                (i, c)
            }
        };

        let mut segments = Vec::new();

        // Top half: everything that comes in from the row above.
        for (i, lane) in before.iter().enumerate() {
            if let Some(lane) = lane {
                let to = if lane.waiting_for == sha { node } else { i };
                segments.push(seg(i, to, lane.color, Half::Top));
            }
        }

        // The lanes that converged on this commit are done.
        for &i in &waiting {
            self.lanes[i] = None;
        }

        // Bottom half: pass-through lanes keep going straight down.
        for (i, lane) in before.iter().enumerate() {
            if let Some(lane) = lane {
                if lane.waiting_for != sha {
                    segments.push(seg(i, i, lane.color, Half::Bottom));
                }
            }
        }

        // Bottom half: edges to the parents.
        if let Some((first, rest)) = parents.split_first() {
            if self.lanes.len() <= node {
                self.lanes.resize(node + 1, None);
            }
            self.lanes[node] = Some(Lane {
                waiting_for: first.clone(),
                color: node_color,
            });
            segments.push(seg(node, node, node_color, Half::Bottom));

            for parent in rest {
                if parent == first {
                    continue;
                }
                let existing = self.lanes.iter().position(
                    |l| matches!(l, Some(l) if &l.waiting_for == parent),
                );
                match existing {
                    Some(k) => {
                        let color = self.lanes[k].as_ref().map(|l| l.color).unwrap_or(0);
                        segments.push(seg(node, k, color, Half::Bottom));
                    }
                    None => {
                        let k = self.first_free();
                        let color = self.new_color();
                        self.lanes[k] = Some(Lane {
                            waiting_for: parent.clone(),
                            color,
                        });
                        segments.push(seg(node, k, color, Half::Bottom));
                    }
                }
            }
        }

        while matches!(self.lanes.last(), Some(None)) {
            self.lanes.pop();
        }

        let width = segments
            .iter()
            .map(|s| s.from.max(s.to))
            .chain(std::iter::once(node as u16))
            .max()
            .unwrap_or(0)
            + 1;

        RowLayout {
            lane: node as u16,
            color: node_color,
            segments,
            width,
        }
    }

    /// Number of lanes currently open (useful for tests and diagnostics).
    pub fn open_lanes(&self) -> usize {
        self.lanes.iter().filter(|l| l.is_some()).count()
    }
}

fn seg(from: usize, to: usize, color: u16, half: Half) -> Segment {
    Segment {
        from: from as u16,
        to: to as u16,
        color,
        half,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn layout(commits: &[(&str, &[&str])]) -> Vec<RowLayout> {
        let mut l = LaneLayout::new();
        commits.iter().map(|(sha, parents)| l.push(sha, &p(parents))).collect()
    }

    fn has(row: &RowLayout, from: u16, to: u16, half: Half) -> bool {
        row.segments
            .iter()
            .any(|s| s.from == from && s.to == to && s.half == half)
    }

    #[test]
    fn linear_history_stays_on_lane_zero() {
        let rows = layout(&[("c3", &["c2"]), ("c2", &["c1"]), ("c1", &[])]);
        assert!(rows.iter().all(|r| r.lane == 0 && r.width == 1));
        // tip: no line above, line below
        assert!(!rows[0].segments.iter().any(|s| s.half == Half::Top));
        assert!(has(&rows[0], 0, 0, Half::Bottom));
        // middle: line above and below
        assert!(has(&rows[1], 0, 0, Half::Top) && has(&rows[1], 0, 0, Half::Bottom));
        // root: line above, nothing below
        assert!(has(&rows[2], 0, 0, Half::Top));
        assert!(!rows[2].segments.iter().any(|s| s.half == Half::Bottom));
        // whole history shares one color
        assert!(rows.iter().all(|r| r.color == rows[0].color));
    }

    #[test]
    fn branch_and_merge() {
        // m = merge(b2 on main, f2 on feature); both forked from base
        let rows = layout(&[
            ("m", &["b2", "f2"]),
            ("f2", &["f1"]),
            ("b2", &["base"]),
            ("f1", &["base"]),
            ("base", &[]),
        ]);
        // merge opens lane 1 for the second parent
        assert_eq!(rows[0].lane, 0);
        assert!(has(&rows[0], 0, 0, Half::Bottom));
        assert!(has(&rows[0], 0, 1, Half::Bottom));
        assert_ne!(rows[0].color, rows[1].color, "feature lane gets its own color");
        // f2 sits on lane 1 while lane 0 passes through
        assert_eq!(rows[1].lane, 1);
        assert!(has(&rows[1], 0, 0, Half::Top) && has(&rows[1], 0, 0, Half::Bottom));
        assert_eq!(rows[2].lane, 0);
        assert_eq!(rows[3].lane, 1);
        // base: both lanes converge into lane 0
        assert_eq!(rows[4].lane, 0);
        assert!(has(&rows[4], 0, 0, Half::Top));
        assert!(has(&rows[4], 1, 0, Half::Top));
        assert_eq!(rows[4].width, 2);
    }

    #[test]
    fn two_tips_sharing_a_parent_converge() {
        let rows = layout(&[("a", &["base"]), ("b", &["base"]), ("base", &[])]);
        assert_eq!(rows[0].lane, 0);
        assert_eq!(rows[1].lane, 1, "second tip opens a new lane");
        assert_eq!(rows[2].lane, 0);
        assert!(has(&rows[2], 1, 0, Half::Top), "branch-off curve into base");
    }

    #[test]
    fn octopus_merge_opens_one_lane_per_extra_parent() {
        let rows = layout(&[
            ("o", &["p1", "p2", "p3"]),
            ("p3", &["r"]),
            ("p2", &["r"]),
            ("p1", &["r"]),
            ("r", &[]),
        ]);
        assert!(has(&rows[0], 0, 0, Half::Bottom));
        assert!(has(&rows[0], 0, 1, Half::Bottom));
        assert!(has(&rows[0], 0, 2, Half::Bottom));
        assert_eq!(rows[0].width, 3);
        assert_eq!((rows[1].lane, rows[2].lane, rows[3].lane), (2, 1, 0));
        assert_eq!(rows[4].lane, 0);
        assert_eq!(rows[4].segments.iter().filter(|s| s.half == Half::Top).count(), 3);
    }

    #[test]
    fn unrelated_roots_reuse_freed_lanes() {
        let rows = layout(&[("x2", &["x1"]), ("x1", &[]), ("y1", &[])]);
        assert_eq!(rows[1].lane, 0);
        assert_eq!(rows[2].lane, 0, "lane 0 is free again after root x1");
        assert_ne!(rows[2].color, rows[0].color);
    }

    #[test]
    fn merge_parent_already_awaited_joins_existing_lane() {
        // a and b both tips; m merges a's parent which lane 0 already waits for
        let rows = layout(&[("a", &["base"]), ("m", &["x", "base"]), ("x", &["base"]), ("base", &[])]);
        assert_eq!(rows[1].lane, 1);
        assert!(has(&rows[1], 1, 0, Half::Bottom), "joins lane 0 instead of opening one");
        let mut l = LaneLayout::new();
        for (sha, parents) in [("a", vec!["base"]), ("m", vec!["x", "base"])] {
            l.push(sha, &p(&parents));
        }
        assert_eq!(l.open_lanes(), 2);
    }

    #[test]
    fn paging_keeps_state_between_calls() {
        let history: Vec<(&str, &[&str])> = vec![
            ("m", &["b1", "f1"]),
            ("f1", &["base"]),
            ("b1", &["base"]),
            ("base", &[]),
        ];
        let whole = layout(&history);
        let mut l = LaneLayout::new();
        let mut paged = Vec::new();
        for chunk in history.chunks(1) {
            for (sha, parents) in chunk {
                paged.push(l.push(sha, &p(parents)));
            }
        }
        assert_eq!(whole, paged);
    }
}
