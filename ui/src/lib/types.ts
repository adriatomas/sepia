// Mirrors crates/gitocean-core/src/model.rs (camelCase JSON).

export type RefKind = "head" | "local" | "remote" | "tag";
export interface RefLabel { name: string; kind: RefKind }

export interface Segment { from: number; to: number; color: number; half: "top" | "bottom" }

export interface GraphRow {
  sha: string;
  short: string;
  parents: string[];
  subject: string;
  author: string;
  email: string;
  time: number;
  refs: RefLabel[];
  lane: number;
  color: number;
  segments: Segment[];
  width: number;
}

export interface GraphPage { rows: GraphRow[]; loaded: number; hasMore: boolean; exhausted: boolean }

export interface Head { branch?: string; sha?: string; detached: boolean }

export interface Branch {
  name: string;
  full: string;
  sha: string;
  upstream?: string;
  ahead: number;
  behind: number;
  gone: boolean;
  isHead: boolean;
}

export interface Tag { name: string; sha: string }
export interface Stash { sha: string; selector: string; message: string }

export interface Refs { head: Head; local: Branch[]; remote: Branch[]; tags: Tag[]; stashes: Stash[] }

export interface FileChange { path: string; oldPath?: string; status: string }

export interface Status {
  branch: { head?: string; oid?: string; upstream?: string; ahead: number; behind: number };
  /** merge / cherry-pick / revert / rebase stopped half-way */
  operation?: string;
  staged: FileChange[];
  unstaged: FileChange[];
  conflicted: FileChange[];
}

export interface CommitDetail {
  sha: string;
  parents: string[];
  author: string;
  email: string;
  time: number;
  committer: string;
  committerEmail: string;
  commitTime: number;
  subject: string;
  body: string;
  files: FileChange[];
}

export interface DiffLine { kind: "ctx" | "add" | "del" | "meta"; text: string; old?: number; new?: number }
export interface Hunk { header: string; oldStart: number; oldLines: number; newStart: number; newLines: number; lines: DiffLine[] }
export interface FileDiff { path: string; binary: boolean; hunks: Hunk[]; truncated: boolean; additions: number; deletions: number }

export interface RepoInfo { path: string; name: string; head: Head }
export interface RecentRepo { path: string; name: string; openedAt: number }

export type DiffKind = "unstaged" | "staged" | "commit";
export interface DiffTarget { kind: DiffKind; file: FileChange; sha?: string }

export type Selection = { kind: "wip" } | { kind: "commit"; sha: string } | null;

export type PullMode = "ff-only" | "merge" | "rebase";
export type PullIssue = { kind: "diverged" };
export type PullAction = { do: "pull"; mode: PullMode };

export interface FoundRepo { path: string; name: string; known: boolean }

export interface MenuItem {
  label?: string;
  icon?: string;
  action?: () => void;
  danger?: boolean;
  disabled?: boolean;
  hint?: string;
  separator?: boolean;
  submenu?: MenuItem[];
}

/** What a right-click on a ref (pill, left panel) points at. */
export type RefTarget =
  | { kind: "local"; name: string; sha: string; isHead: boolean }
  | { kind: "remote"; name: string; sha: string }
  | { kind: "tag"; name: string; sha: string }
  | { kind: "stash"; selector: string; message: string };

export interface PromptField { key: string; label: string; value?: string; placeholder?: string; required?: boolean; multiline?: boolean }
export interface PromptSpec {
  title: string;
  text?: string;
  fields: PromptField[];
  confirm: string;
  danger?: boolean;
  onsubmit: (values: Record<string, string>) => Promise<boolean | void>;
}

export interface FileCommit {
  sha: string;
  short: string;
  parents: string[];
  author: string;
  email: string;
  time: number;
  subject: string;
  path: string;
  oldPath?: string;
  status: string;
}

export interface BlameLine { sha: string; line: number; text: string }
export interface BlameCommit { author: string; email: string; time: number; summary: string }
export interface Blame { lines: BlameLine[]; commits: Record<string, BlameCommit> }

export type CenterView =
  | { kind: "history"; path: string }
  | { kind: "blame"; path: string; sha?: string }
  | { kind: "rebase"; base: string; short: string }
  | { kind: "conflict"; path: string }
  | { kind: "pr"; number: number };

// ---- pull requests (GitHub) / merge requests (GitLab)

export type ForgeKind = "github" | "gitlab";

export interface ForgeInfo {
  kind: ForgeKind;
  host: string;
  path: string;
  remote: string;
  webUrl: string;
  /** "saved": a token saved in GitOcean; "gh": the GitHub CLI session */
  auth: "saved" | "gh" | null;
}

export interface PullRequest {
  number: number;
  title: string;
  author: string;
  state: "open" | "closed" | "merged";
  draft: boolean;
  headBranch: string;
  headSha: string;
  fromFork: boolean;
  baseBranch: string;
  url: string;
  created: number;
  updated: number;
  labels: string[];
}

export interface PullChecks { total: number; success: number; failure: number; pending: number; state: "success" | "failure" | "pending" | "none" }

export interface PullDetail extends PullRequest {
  body: string;
  additions: number | null;
  deletions: number | null;
  changedFiles: string | null;
  commits: number | null;
  comments: number | null;
  mergeable: boolean | null;
  checks: PullChecks | null;
  reviews: { author: string; state: "approved" | "changes_requested" | "commented" }[];
}

export interface PullDefaults { base: string; title: string; body: string; needsPush: boolean; commits: number }

export interface PullsState {
  forge: ForgeInfo;
  status: "loading" | "ready" | "auth" | "error";
  items: PullRequest[];
  error?: string;
}

export interface TabInfo { id: number; title: string; path?: string }

export interface RebaseCommit { sha: string; short: string; subject: string; message: string; author: string; email: string; time: number; pushed: boolean }
export type RebaseAction = "pick" | "reword" | "squash" | "fixup" | "drop";

export type ConflictChunk =
  | { kind: "common"; lines: string[] }
  | { kind: "conflict"; ours: string[]; theirs: string[]; base?: string[] };
export interface ConflictFile {
  path: string;
  chunks: ConflictChunk[];
  oursLabel: string;
  theirsLabel: string;
  trailingNewline: boolean;
  binary: boolean;
  hasOurs: boolean;
  hasTheirs: boolean;
}
