<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { cubicOut } from "svelte/easing";
  import { fade, fly } from "svelte/transition";
  import { call, copyText, isTauri, onRepoChanged, openExternal, pickSavePath, RpcError, unwatchRepo, watchRepo } from "./api";
  import ContextMenu from "./ContextMenu.svelte";
  import BlameView from "./BlameView.svelte";
  import FileHistory from "./FileHistory.svelte";
  import ConflictEditor from "./ConflictEditor.svelte";
  import InteractiveRebase from "./InteractiveRebase.svelte";
  import TerminalPanel, { terminalWasOpen } from "./TerminalPanel.svelte";
  import PrView from "./PrView.svelte";
  import CreatePrDialog from "./CreatePrDialog.svelte";
  import ConnectDialog from "./ConnectDialog.svelte";
  import PromptDialog from "./PromptDialog.svelte";
  import PullDialog from "./PullDialog.svelte";
  import { dur } from "./motion";
  import { APP_NAME, logoFor } from "./brand";
  import ThemeToggle from "./ThemeToggle.svelte";
  import CommitPanel from "./CommitPanel.svelte";
  import DiffView from "./DiffView.svelte";
  import Graph from "./Graph.svelte";
  import Icon from "./Icon.svelte";
  import LeftPanel from "./LeftPanel.svelte";
  import Splitter from "./Splitter.svelte";
  import { layout, MIN_CENTER, PANEL, type Side } from "./layout.svelte";
  import WipPanel from "./WipPanel.svelte";
  import { toast, toastError } from "./toast.svelte";
  import type {
    CenterView, DiffTarget, FileChange, ForgeInfo, GraphRow, MenuItem, PromptSpec, PullAction, PullIssue, PullMode, PullRequest, PullsState,
    RefTarget, Refs, RepoInfo, Selection, Status,
  } from "./types";

  let { info, onclose }: { info: RepoInfo; onclose: () => void } = $props();

  let refs = $state<Refs | null>(null);
  let status = $state<Status | null>(null);
  let selection = $state<Selection>(null);
  let diffTarget = $state<DiffTarget | null>(null);
  let diffReload = $state(0);
  let generation = $state(0);
  let busyOp = $state<string | null>(null);
  // side panels: their size and visibility are shared by every tab and remembered (see layout.svelte.ts)
  let repoWidth = $state(0);
  let resizing = $state(false);
  // padding (8 + 8) and the two column gaps (8 + 8)
  const FRAME = 32;
  /** Widths as shown: the saved ones, scaled down when the window can't fit them next to the graph. */
  const shown = $derived.by(() => {
    const left = layout.showLeft ? layout.left : 0;
    const right = layout.showRight ? layout.right : 0;
    const room = repoWidth - FRAME - MIN_CENTER;
    if (!repoWidth || left + right <= room) return { left, right };
    const scale = Math.max(0, room) / (left + right);
    const fit = (w: number, side: Side) => (w ? Math.max(PANEL[side].min, Math.floor(w * scale)) : 0);
    let l = fit(left, "left");
    let r = fit(right, "right");
    // one of them stopped at its minimum: the other one gives up the difference
    if (l && r && l + r > room) {
      if (l === PANEL.left.min) r = Math.max(PANEL.right.min, room - l);
      else l = Math.max(PANEL.left.min, room - r);
    }
    return { left: l, right: r };
  });
  /** Widest a panel can be dragged while keeping the graph at its minimum. */
  const widest = (other: number, side: Side) =>
    Math.max(PANEL[side].min, Math.min(PANEL[side].max, repoWidth - FRAME - MIN_CENTER - other));
  /** What's on screen becomes the saved size as soon as the user adjusts a panel (matters when a narrow window had shrunk them). */
  function resizePanel(side: Side, w: number) {
    const { left, right } = shown;
    if (layout.showLeft) layout.left = left;
    if (layout.showRight) layout.right = right;
    layout[side] = w;
  }
  let newBranch = $state<string | null>(null);
  let pullIssue = $state<PullIssue | null>(null);
  let pullBusy = $state(false);
  let menu = $state<{ items: MenuItem[]; x: number; y: number } | null>(null);
  let prompt = $state<PromptSpec | null>(null);
  let centerView = $state<CenterView | null>(null);
  // integrated terminal (the shell survives tab switches, see TerminalPanel)
  let termOpen = $state(untrack(() => terminalWasOpen(info.path)));
  let termHeight = $state(Number(localStorage.getItem("sepia.termHeight")) || 260);

  // ---- pull requests (GitHub) / merge requests (GitLab)
  let pulls = $state<PullsState | null>(null);
  let createPrFrom = $state<string | null>(null);
  let connectOpen = $state(false);
  const prWord = $derived(pulls?.forge.kind === "gitlab" ? "merge request" : "pull request");

  async function loadForge(refreshAuth = false) {
    try {
      const forge = await call<ForgeInfo | null>("forge.info", { repo: info.path, refresh: refreshAuth });
      pulls = forge ? { forge, status: "loading", items: pulls?.items ?? [] } : null;
      if (forge) await loadPrs();
    } catch {
      pulls = null; // no remote we can talk to: hide the section
    }
  }

  async function loadPrs() {
    if (!pulls) return;
    pulls.status = "loading";
    try {
      const items = await call<PullRequest[]>("forge.prs", { repo: info.path });
      if (pulls) pulls = { ...pulls, status: "ready", items, error: undefined };
    } catch (e) {
      if (!pulls) return;
      if (e instanceof RpcError && e.code === "auth_required") pulls = { ...pulls, status: "auth", items: [] };
      else pulls = { ...pulls, status: "error", error: e instanceof Error ? e.message : String(e) };
    }
  }

  /** The open PR whose head is this (non-fork) branch. */
  const prForBranch = (branch: string) => pulls?.items.find((p) => !p.fromFork && p.headBranch === branch);

  function openPr(pr: PullRequest | number) {
    diffTarget = null;
    centerView = { kind: "pr", number: typeof pr === "number" ? pr : pr.number };
  }

  /** The checked-out branch if it is this PR's. */
  function prLocalBranch(pr: PullRequest | undefined): string | null {
    const b = head?.branch;
    if (!pr || !b || !pulls) return null;
    const mine = pr.fromFork ? `${pulls.forge.kind === "gitlab" ? "mr" : "pr"}/${pr.number}` : pr.headBranch;
    return b === mine ? b : null;
  }

  function checkoutPr(pr: PullRequest) {
    act("checkout", "forge.checkoutPr", { number: pr.number, headBranch: pr.headBranch, fromFork: pr.fromFork }, `Checked out #${pr.number}`);
  }

  function startCreatePr(branch?: string) {
    if (!pulls) return;
    if (pulls.status === "auth") {
      connectOpen = true;
      return;
    }
    const b = branch ?? head?.branch;
    if (!b) {
      toast("error", `Check out a branch to create a ${prWord}`);
      return;
    }
    createPrFrom = b;
  }

  function prMenu(pr: PullRequest, x: number, y: number) {
    const site = pulls?.forge.kind === "gitlab" ? "GitLab" : "GitHub";
    openMenu([
      { label: `Open #${pr.number}`, icon: "pr", action: () => openPr(pr) },
      { label: "Checkout", icon: "branch", disabled: !!prLocalBranch(pr), hint: prLocalBranch(pr) ? "You're already on its branch" : "", action: () => checkoutPr(pr) },
      { separator: true },
      { label: `View on ${site}`, icon: "external", action: () => openExternal(pr.url) },
      { label: "Copy link", icon: "copy", action: () => copy(pr.url, "Link") },
    ], x, y);
  }

  // history/blame replace the diff (both handle Esc; only one may be open)
  const openHistory = (path: string) => { diffTarget = null; centerView = { kind: "history", path }; };
  const openBlame = (path: string, sha?: string) => { diffTarget = null; centerView = { kind: "blame", path, sha }; };
  const revealFromView = (sha: string) => { centerView = null; graph?.revealSha(sha); };
  const openConflict = (path: string) => { diffTarget = null; centerView = { kind: "conflict", path }; };
  /** conflicted files open the conflict editor, the rest the diff */
  const openFile = (t: DiffTarget) => (t.file.status === "U" ? openConflict(t.file.path) : (diffTarget = t));

  // ---- undo / redo (GitKraken-style, per repo, current session)
  let undoState = $state<{ undo: string | null; redo: string | null }>({ undo: null, redo: null });
  async function undoRedo(which: "undo" | "redo") {
    if (busyOp || !(which === "undo" ? undoState.undo : undoState.redo)) return;
    busyOp = which;
    try {
      const r = await call<{ label: string }>(`repo.${which}`, { repo: info.path });
      toast("success", `${which === "undo" ? "Undone" : "Redone"}: ${r.label}`);
    } catch (e) {
      toastError(e);
    } finally {
      busyOp = null;
      await refresh();
    }
  }
  const fileTools = (path: string, sha?: string): MenuItem[] => [
    { label: "File history", icon: "commit", action: () => openHistory(path) },
    { label: "Blame (who changed each line)", icon: "search", action: () => openBlame(path, sha) },
  ];
  let graph: Graph | undefined = $state();
  let wipPanel: WipPanel | undefined = $state();

  let refsSig = "";
  let refreshing = false;
  let refreshAgain = false;

  const wipCount = $derived(status ? status.staged.length + status.unstaged.length + status.conflicted.length : 0);
  const head = $derived(refs?.head);
  const branchStatus = $derived(status?.branch);

  async function refresh() {
    if (refreshing) {
      refreshAgain = true;
      return;
    }
    refreshing = true;
    try {
      call<{ undo: string | null; redo: string | null }>("repo.undoState", { repo: info.path })
        .then((u) => (undoState = u))
        .catch(() => {});
      const [st, rf] = await Promise.all([
        call<Status>("repo.status", { repo: info.path }),
        call<Refs>("repo.refs", { repo: info.path }),
      ]);
      status = st;
      refs = rf;
      const sig = JSON.stringify([
        rf.head,
        rf.local.map((b) => [b.name, b.sha]),
        rf.remote.map((b) => [b.name, b.sha]),
        rf.tags.map((t) => [t.name, t.sha]),
      ]);
      if (sig !== refsSig) {
        const first = refsSig === "";
        refsSig = sig;
        if (!first) generation++;
      }
      const dirty = st.staged.length + st.unstaged.length + st.conflicted.length > 0;
      if (selection?.kind === "wip" && !dirty) selection = rf.head.sha ? { kind: "commit", sha: rf.head.sha } : null;
      if (diffTarget && diffTarget.kind !== "commit") diffReload++;
    } catch (e) {
      toastError(e);
    } finally {
      refreshing = false;
      if (refreshAgain) {
        refreshAgain = false;
        refresh();
      }
    }
  }

  async function op(name: string, method: string, params: Record<string, unknown> = {}, done?: string) {
    if (busyOp) return;
    busyOp = name;
    try {
      await call(method, { repo: info.path, ...params });
      if (done) toast("success", done);
    } catch (e) {
      toastError(e);
    } finally {
      busyOp = null;
      await refresh();
    }
  }

  const fetchAll = async () => {
    await op("fetch", "repo.fetch", {}, "Fetched");
    loadPrs();
  };
  /** Pull; when git refuses, explain why and offer the ways out (PullDialog). */
  type Reapplied = { conflicts: string[]; overlaps: string[] };

  /** Tell what happened to local changes a pull put aside, and open the first conflict. */
  function reportReapplied(r: Reapplied, done: string) {
    if (r.conflicts.length) {
      const n = r.conflicts.length;
      toast("error", `${done}, but ${n === 1 ? "1 file conflicts" : `${n} files conflict`} with your local changes: resolve ${n === 1 ? "it" : "them"} (a backup stays in Stashes)`);
      select({ kind: "wip" });
      layout.showRight = true;
      openConflict(r.conflicts[0]);
    } else if (r.overlaps.length) {
      toast("success", `${done}. The pull also added ${r.overlaps.join(", ")}: your version is shown as a change over it`);
    } else {
      toast("success", `${done} — your local changes were put back`);
    }
  }

  /** Pull: local changes (staged, unstaged, untracked) are stashed first and popped after. */
  async function pull(mode: PullMode = "ff-only") {
    if (busyOp) return;
    busyOp = "pull";
    pullBusy = true;
    try {
      const r = await call<{ stashed: boolean } & Reapplied>("repo.pull", { repo: info.path, mode });
      pullIssue = null;
      if (r.stashed) reportReapplied(r, "Pulled");
      else toast("success", "Pulled");
    } catch (e) {
      if (e instanceof RpcError && e.code === "diverged") {
        pullIssue = { kind: "diverged" };
      } else if (e instanceof RpcError && e.code === "conflict") {
        pullIssue = null;
        toast("error", "The pull stopped on conflicts: resolve them, stage them and press Continue (or Abort). Your local changes come back when it ends");
        select({ kind: "wip" });
        layout.showRight = true;
      } else {
        pullIssue = null;
        toastError(e);
      }
    } finally {
      busyOp = null;
      pullBusy = false;
      await refresh();
    }
  }

  async function onPullAction(a: PullAction) {
    if (a.do === "pull") await pull(a.mode);
  }

  /** Continue or abort the merge / rebase / cherry-pick / revert in progress. */
  async function opStep(action: "continue" | "abort") {
    const label = OP_LABEL[status?.operation ?? ""] ?? "Operation";
    busyOp = "op";
    try {
      const r = await call<{ restored: boolean } & Reapplied>("repo.operation", { repo: info.path, action });
      const done = action === "abort" ? `${label} aborted` : `${label} completed`;
      if (r.restored) reportReapplied(r, done);
      else toast("success", done);
    } catch (e) {
      if (e instanceof RpcError && e.code === "conflict") toast("error", "More conflicts: resolve them, stage them and press Continue");
      else toastError(e);
    } finally {
      busyOp = null;
      await refresh();
    }
  }

  function discardAll() {
    const n = new Set([...(status?.staged ?? []), ...(status?.unstaged ?? []), ...(status?.conflicted ?? [])].map((f) => f.path)).size;
    confirmDanger(
      "Discard all changes?",
      `${n === 1 ? "1 changed file goes" : `${n} changed files go`} back to the last commit, and new untracked files are removed. Ignored files are not touched. You can undo it with ⌘Z while Sepia is open.`,
      "Discard all",
      () => act("discard-all", "repo.discardAll", {}, "All changes discarded (⌘Z to undo)"),
    );
  }

  const push = () => op("push", "repo.push", {}, "Pushed");

  // ---------------------------------------------------------------- actions
  const OP_LABEL: Record<string, string> = { merge: "Merge", "cherry-pick": "Cherry-pick", revert: "Revert", rebase: "Rebase" };

  /** Run one repo method; returns true on success. Conflicts get a friendly hint. */
  async function act(name: string, method: string, params: Record<string, unknown> = {}, done?: string): Promise<true | RpcError | Error> {
    busyOp = name;
    try {
      await call(method, { repo: info.path, ...params });
      if (done) toast("success", done);
      return true;
    } catch (e) {
      if (e instanceof RpcError && e.code === "conflict") {
        // git's own hints talk about CLI commands; the banner offers the buttons instead
        toast("error", "Conflicts: resolve them, stage them and press Continue (or Abort)");
        select({ kind: "wip" });
        layout.showRight = true;
      } else if (!(e instanceof RpcError && e.code === "not_merged")) {
        toastError(e);
      }
      return e instanceof Error ? e : new Error(String(e));
    } finally {
      busyOp = null;
      await refresh();
    }
  }

  function confirmDanger(title: string, text: string, confirm: string, run: () => Promise<unknown>) {
    prompt = { title, text, fields: [], confirm, danger: true, onsubmit: async () => { await run(); } };
  }

  async function copy(text: string, what: string) {
    if (await copyText(text)) toast("success", `${what} copied`);
    else toast("error", "Couldn't copy to clipboard");
  }

  function branchPrompt(from: string, label: string) {
    prompt = {
      title: "Create branch",
      text: `From ${label}. The new branch will be checked out.`,
      fields: [{ key: "name", label: "Name", placeholder: "feature/my-branch", required: true }],
      confirm: "Create branch",
      onsubmit: async (v) => {
        const r = await act("branch", "repo.branchCreate", { name: v.name.trim(), from, checkout: true }, `Branch ${v.name.trim()} created`);
        return r !== true; // keep the dialog open on error
      },
    };
  }

  function tagPrompt(sha: string, annotated: boolean) {
    prompt = {
      title: annotated ? "Create annotated tag" : "Create tag",
      fields: annotated
        ? [{ key: "name", label: "Name", placeholder: "v1.0.0", required: true }, { key: "message", label: "Message", required: true, multiline: true }]
        : [{ key: "name", label: "Name", placeholder: "v1.0.0", required: true }],
      confirm: "Create tag",
      onsubmit: async (v) => {
        const r = await act("tag", "repo.tagCreate", { name: v.name.trim(), sha, message: annotated ? v.message : undefined }, `Tag ${v.name.trim()} created`);
        return r !== true;
      },
    };
  }

  function worktreePrompt(row: GraphRow) {
    const parent = info.path.replace(/\/[^/]+\/?$/, "");
    prompt = {
      title: "Create worktree",
      text: `A second working directory for this repo, at commit ${row.short}.`,
      fields: [
        { key: "path", label: "New folder", value: `${parent}/${info.name}-${row.short}`, required: true },
        { key: "branch", label: "New branch (optional; without one it stays on a detached HEAD)", placeholder: "feature/in-parallel" },
      ],
      confirm: "Create worktree",
      onsubmit: async (v) => {
        const r = await act("worktree", "repo.worktreeAdd", { path: v.path.trim(), sha: row.sha, branch: v.branch.trim() || undefined }, "Worktree created");
        if (r === true) await call("app.addRepos", { paths: [v.path.trim()] }).catch(() => {});
        return r !== true;
      },
    };
  }

  async function savePatch(row: GraphRow) {
    const slug = row.subject.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 40) || "commit";
    const path = await pickSavePath(`${row.short}-${slug}.patch`);
    if (path) await act("patch", "repo.formatPatch", { sha: row.sha, path }, `Patch saved to ${path}`);
  }

  async function deleteBranch(name: string) {
    const r = await act("delete", "repo.branchDelete", { name }, `Branch ${name} deleted`);
    if (r instanceof RpcError && r.code === "not_merged") {
      confirmDanger(
        "This branch isn't merged",
        `${name} has commits that aren't on any other branch. If you delete it, those commits will be left unreferenced.`,
        "Delete anyway",
        () => act("delete", "repo.branchDelete", { name, force: true }, `Branch ${name} deleted`),
      );
    }
  }

  // ---------------------------------------------------------------- menus
  function openMenu(items: MenuItem[], x: number, y: number) {
    menu = { items, x, y };
  }

  function commitMenu(row: GraphRow, x: number, y: number) {
    const cur = head?.branch ?? "HEAD";
    const isHead = row.sha === head?.sha;
    const reset = (mode: string) => act("reset", "repo.reset", { sha: row.sha, mode }, `${cur} reset to ${row.short} (${mode})`);
    openMenu([
      { label: "Checkout this commit", icon: "commit", disabled: isHead, action: () => checkout(row.sha) },
      { label: "Create worktree from this commit…", icon: "worktree", action: () => worktreePrompt(row) },
      { separator: true },
      { label: "Create branch here…", icon: "branch", action: () => branchPrompt(row.sha, `commit ${row.short}`) },
      { label: "Cherry-pick commit", icon: "cherry", disabled: isHead, action: () => act("cherry-pick", "repo.cherryPick", { sha: row.sha }, `Cherry-picked ${row.short}`) },
      {
        label: `Reset ${cur} to this commit`, icon: "undo", disabled: isHead || head?.detached, submenu: [
          { label: "Soft · keep changes staged", action: () => reset("soft") },
          { label: "Mixed · keep changes unstaged", action: () => reset("mixed") },
          {
            label: "Hard · discard all changes", danger: true,
            action: () => confirmDanger(`Hard reset ${cur}?`, `${cur} goes back to ${row.short}. Uncommitted changes, and later commits that aren't on another branch, will be lost.`, "Reset (hard)", () => reset("hard")),
          },
        ],
      },
      { label: "Revert commit", icon: "undo", action: () => act("revert", "repo.revert", { sha: row.sha }, `Commit ${row.short} reverted`) },
      {
        label: `Interactive rebase of ${cur} from here…`, icon: "edit", disabled: isHead || head?.detached,
        hint: "Reorder, squash, reword or drop the commits after this one",
        action: () => { diffTarget = null; centerView = { kind: "rebase", base: row.sha, short: row.short }; },
      },
      { separator: true },
      { label: "Copy commit SHA", icon: "copy", action: () => copy(row.sha, "SHA") },
      { label: "Create patch from commit…", icon: "patch", action: () => savePatch(row) },
      { separator: true },
      { label: "Create tag here…", icon: "tag", action: () => tagPrompt(row.sha, false) },
      { label: "Create annotated tag here…", icon: "tag", action: () => tagPrompt(row.sha, true) },
    ], x, y);
  }

  function refMenu(t: RefTarget, x: number, y: number) {
    const cur = head?.branch;
    if (t.kind === "local") {
      const other = !t.isHead;
      openMenu([
        ...(other ? [{ label: `Checkout ${t.name}`, icon: "check", action: () => checkout(t.name) }] : [
          { label: "Pull", icon: "down", action: () => pull() },
          { label: "Push", icon: "up", action: push },
        ]),
        ...(other && cur ? [
          { label: `Merge ${t.name} into ${cur}`, icon: "merge", action: () => act("merge", "repo.merge", { ref: t.name }, `Merged ${t.name} into ${cur}`) },
          { label: `Rebase ${cur} onto ${t.name}`, icon: "commit", action: () => act("rebase", "repo.rebase", { onto: t.name }, `Rebased ${cur} onto ${t.name}`) },
        ] : []),
        { separator: true },
        ...(pulls ? [prForBranch(t.name)
          ? { label: `View ${prWord} #${prForBranch(t.name)!.number}`, icon: "pr", action: () => openPr(prForBranch(t.name)!) }
          : { label: `Create ${prWord}…`, icon: "pr", action: () => startCreatePr(t.name) }] : []),
        { label: "Create branch here…", icon: "branch", action: () => branchPrompt(t.name, t.name) },
        {
          label: "Rename…", icon: "edit", action: () => (prompt = {
            title: `Rename ${t.name}`,
            fields: [{ key: "to", label: "New name", value: t.name, required: true }],
            confirm: "Rename",
            onsubmit: async (v) => (await act("rename", "repo.branchRename", { from: t.name, to: v.to.trim() }, `Branch renamed to ${v.to.trim()}`)) !== true,
          }),
        },
        { label: "Copy branch name", icon: "copy", action: () => copy(t.name, "Branch name") },
        { separator: true },
        {
          label: `Delete ${t.name}`, icon: "trash", danger: true, disabled: t.isHead, hint: t.isHead ? "It's the current branch" : "",
          action: () => confirmDanger(`Delete ${t.name}?`, "Deletes the local branch (not the one on the remote).", "Delete branch", () => deleteBranch(t.name)),
        },
      ], x, y);
    } else if (t.kind === "remote") {
      openMenu([
        { label: `Checkout ${t.name}`, icon: "check", hint: "Creates (or reuses) the local branch that tracks it", action: () => checkout(t.name) },
        ...(cur ? [
          { label: `Merge ${t.name} into ${cur}`, icon: "merge", action: () => act("merge", "repo.merge", { ref: t.name }, `Merged ${t.name} into ${cur}`) },
          { label: `Rebase ${cur} onto ${t.name}`, icon: "commit", action: () => act("rebase", "repo.rebase", { onto: t.name }, `Rebased ${cur} onto ${t.name}`) },
        ] : []),
        { separator: true },
        ...(pulls && t.name.startsWith(`${pulls.forge.remote}/`) && prForBranch(t.name.slice(pulls.forge.remote.length + 1))
          ? [{ label: `View ${prWord} #${prForBranch(t.name.slice(pulls.forge.remote.length + 1))!.number}`, icon: "pr", action: () => openPr(prForBranch(t.name.slice(pulls!.forge.remote.length + 1))!) }]
          : []),
        { label: "Create branch here…", icon: "branch", action: () => branchPrompt(t.name, t.name) },
        { label: "Copy branch name", icon: "copy", action: () => copy(t.name, "Branch name") },
        { separator: true },
        {
          label: `Delete ${t.name} from remote`, icon: "trash", danger: true,
          action: () => confirmDanger(`Delete ${t.name} from remote?`, "The branch is removed from the server for everyone on the team.", "Delete from remote", () => act("delete", "repo.branchDeleteRemote", { name: t.name }, `Deleted ${t.name} from remote`)),
        },
      ], x, y);
    } else if (t.kind === "tag") {
      openMenu([
        { label: `Checkout ${t.name}`, icon: "check", action: () => checkout(t.name) },
        { label: "Create branch from tag…", icon: "branch", action: () => branchPrompt(t.name, `tag ${t.name}`) },
        { label: "Push tag to remote", icon: "up", action: () => act("push-tag", "repo.tagPush", { name: t.name }, `Tag ${t.name} pushed`) },
        { label: "Copy tag name", icon: "copy", action: () => copy(t.name, "Tag name") },
        { separator: true },
        {
          label: `Delete tag ${t.name}`, icon: "trash", danger: true,
          action: () => confirmDanger(`Delete tag ${t.name}?`, "Deletes the local tag (not the one on the remote).", "Delete tag", () => act("delete", "repo.tagDelete", { name: t.name }, `Tag ${t.name} deleted`)),
        },
      ], x, y);
    } else {
      openMenu([
        { label: "Apply stash", icon: "stash", action: () => act("stash", "repo.stash", { op: "apply", selector: t.selector }, "Stash applied") },
        { label: "Pop (apply and delete)", icon: "pop", action: () => act("stash", "repo.stash", { op: "pop", selector: t.selector }, "Stash popped") },
        { label: "Copy stash message", icon: "copy", action: () => copy(t.message, "Message") },
        { separator: true },
        {
          label: "Delete stash", icon: "trash", danger: true,
          action: () => confirmDanger("Delete stash?", `“${t.message}” will be lost.`, "Delete stash", () => act("stash", "repo.stash", { op: "drop", selector: t.selector }, "Stash deleted")),
        },
      ], x, y);
    }
  }

  function wipFileMenu(f: FileChange, list: "staged" | "unstaged" | "conflicted", x: number, y: number) {
    const paths = f.oldPath ? [f.path, f.oldPath] : [f.path];
    openMenu([
      list === "staged"
        ? { label: "Unstage file", icon: "minus", action: () => act("unstage", "repo.unstage", { paths }) }
        : { label: list === "conflicted" ? "Mark resolved" : "Stage file", icon: "plus", action: () => act("stage", "repo.stage", { paths }) },
      ...(list === "conflicted" ? [{ label: "Resolve conflict…", icon: "merge", action: () => openConflict(f.path) }] : []),
      ...(list === "unstaged" ? [{
        label: "Discard changes…", icon: "trash", danger: true,
        action: () => confirmDanger("Discard changes?", `${f.path}\n${f.status === "?" ? "The new file will be deleted." : "It goes back to how it was in the last commit."} This can't be undone.`, "Discard", () => act("discard", "repo.discard", { paths: [f.path] }, "Changes discarded")),
      }] : []),
      { separator: true },
      ...(f.status === "?" ? [] : fileTools(f.path)),
      { label: "Copy file path", icon: "copy", action: () => copy(f.path, "Path") },
    ], x, y);
  }

  function stashNow() {
    prompt = {
      title: "Stash changes",
      text: "Puts all your changes aside (new files included) and leaves the working directory clean.",
      fields: [{ key: "message", label: "Message (optional)", placeholder: "WIP: what I was working on" }],
      confirm: "Stash",
      onsubmit: async (v) => (await act("stash", "repo.stashPush", { message: v.message }, "Changes stashed")) !== true,
    };
  }
  const checkout = (ref: string) => op("checkout", "repo.checkout", { ref }, `Checked out ${ref}`);

  async function createBranch() {
    const name = newBranch?.trim();
    if (!name) return;
    const from = selection?.kind === "commit" ? selection.sha : undefined;
    newBranch = null;
    await op("branch", "repo.branchCreate", { name, from, checkout: true }, `Branch ${name} created`);
  }

  function select(s: Selection) {
    selection = s;
    if (diffTarget?.kind === "commit" && (s?.kind !== "commit" || s.sha !== diffTarget.sha)) diffTarget = null;
    if (s?.kind === "commit" && diffTarget && diffTarget.kind !== "commit") diffTarget = null;
  }

  function inTextField() {
    const a = document.activeElement as HTMLElement | null;
    return !!a && (a.tagName === "INPUT" || a.tagName === "TEXTAREA" || a.isContentEditable);
  }

  function onKey(e: KeyboardEvent) {
    // ⌥⌘T: the native app gets it from the View menu
    if (!isTauri && e.metaKey && e.altKey && e.code === "KeyT") {
      e.preventDefault();
      termOpen = !termOpen;
      return;
    }
    if (!isTauri && e.metaKey && e.key.toLowerCase() === "z" && !inTextField()) {
      e.preventDefault();
      undoRedo(e.shiftKey ? "redo" : "undo");
      return;
    }
    if (!e.metaKey) return;
    const k = e.key.toLowerCase();
    if (k === "l") { e.preventDefault(); fetchAll(); }
    else if (k === "j") { e.preventDefault(); layout.showLeft = !layout.showLeft; }
    else if (k === "k") { e.preventDefault(); layout.showRight = !layout.showRight; }
    else if (k === "b") { e.preventDefault(); newBranch = ""; }
    else if (k === "s" && e.shiftKey) { e.preventDefault(); op("stage", "repo.stageAll"); }
    else if (k === "u" && e.shiftKey) { e.preventDefault(); op("unstage", "repo.unstageAll"); }
    else if (k === "m" && e.shiftKey) { e.preventDefault(); select({ kind: "wip" }); layout.showRight = true; tick().then(() => wipPanel?.focusMessage()); }
  }

  onMount(() => {
    let unlisten: (() => void) | undefined;
    let closed = false;
    refresh();
    loadForge();
    watchRepo(info.path).catch(toastError);
    const onUndo = () => undoRedo("undo");
    const onRedo = () => undoRedo("redo");
    const onTerm = () => (termOpen = !termOpen);
    window.addEventListener("sepia:undo", onUndo);
    window.addEventListener("sepia:redo", onRedo);
    window.addEventListener("sepia:terminal", onTerm);
    onRepoChanged(() => refresh()).then((u) => (closed ? u() : (unlisten = u)));
    return () => {
      closed = true;
      unlisten?.();
      window.removeEventListener("sepia:undo", onUndo);
      window.removeEventListener("sepia:redo", onRedo);
      window.removeEventListener("sepia:terminal", onTerm);
      unwatchRepo(info.path).catch(() => {});
    };
  });

  function focusAuto(node: HTMLInputElement) {
    node.focus();
  }
</script>

<svelte:window onkeydown={onKey} />

{#if menu}
  <ContextMenu items={menu.items} x={menu.x} y={menu.y} onclose={() => (menu = null)} />
{/if}
{#if prompt}
  {#key prompt}
    {@const spec = prompt}
    <!-- a dialog only closes itself: its action may already have opened the next one -->
    <PromptDialog {spec} onclose={() => { if (prompt === spec) prompt = null; }} />
  {/key}
{/if}

{#if createPrFrom && pulls}
  <CreatePrDialog
    repoPath={info.path}
    forge={pulls.forge}
    {refs}
    branch={createPrFrom}
    onclose={() => (createPrFrom = null)}
    onauth={() => { createPrFrom = null; connectOpen = true; }}
    oncreated={async (pr) => {
      createPrFrom = null;
      toast("success", `${prWord[0].toUpperCase()}${prWord.slice(1)} #${pr.number} created`);
      await refresh();
      await loadPrs();
      openPr(pr);
    }}
  />
{/if}
{#if connectOpen && pulls}
  <ConnectDialog
    repoPath={info.path}
    forge={pulls.forge}
    onclose={() => (connectOpen = false)}
    onconnected={(msg) => { connectOpen = false; toast("success", msg); loadForge(); }}
  />
{/if}

{#if pullIssue}
  <PullDialog
    issue={pullIssue}
    ahead={branchStatus?.ahead ?? 0}
    behind={branchStatus?.behind ?? 0}
    branch={head?.branch}
    busy={pullBusy}
    onaction={onPullAction}
    onclose={() => (pullIssue = null)}
  />
{/if}

<div class="repo" class:resizing bind:clientWidth={repoWidth} style:grid-template-columns="{shown.left}px minmax(0, 1fr) {shown.right}px">
  <div class="toolbar" class:tauri={isTauri} data-tauri-drag-region>
    <img class="app-logo" src={logoFor()} width="24" height="24" alt={APP_NAME} title={APP_NAME} />
    <button class="ghost repo-name" title="Close repository" onclick={onclose}>
      <Icon name="folder" /> <span class="ellipsis">{info.name}</span>
    </button>
    <span class="sep"></span>
    <span class="branch" title={head?.detached ? "Detached HEAD" : branchStatus?.upstream ? `Tracking ${branchStatus.upstream}` : "No upstream"}>
      <Icon name="branch" />
      {#if head?.detached}<span class="mono">{head.sha?.slice(0, 7)}</span> <span class="faint">(detached)</span>
      {:else}<strong>{head?.branch ?? info.head.branch ?? "—"}</strong>{/if}
    </span>
    <div class="actions" data-tauri-drag-region>
      <span class="undo-group">
        <button class="icon-btn" onclick={() => undoRedo("undo")} disabled={!!busyOp || !undoState.undo} title={undoState.undo ? `Undo: ${undoState.undo} (⌘Z)` : "Nothing to undo"} aria-label="Undo"><Icon name="undo" /></button>
        <button class="icon-btn" onclick={() => undoRedo("redo")} disabled={!!busyOp || !undoState.redo} title={undoState.redo ? `Redo: ${undoState.redo} (⇧⌘Z)` : "Nothing to redo"} aria-label="Redo"><Icon name="redo" /></button>
      </span>
      <button onclick={() => pull()} disabled={!!busyOp} title="Pull: bring in changes from the remote">
        <Icon name="down" /> Pull {#if branchStatus?.behind}<span class="num">{branchStatus.behind}</span>{/if}
      </button>
      <button onclick={push} disabled={!!busyOp} title="Push">
        <Icon name="up" /> Push {#if branchStatus?.ahead}<span class="num">{branchStatus.ahead}</span>{/if}
      </button>
      <button onclick={fetchAll} disabled={!!busyOp} title="Fetch all remotes (⌘L)">
        <span class:spin={busyOp === "fetch"}><Icon name="fetch" /></span> Fetch
      </button>
      <button onclick={stashNow} disabled={!!busyOp || wipCount === 0} title="Stash your changes"><Icon name="stash" /> Stash</button>
      <button onclick={() => act("stash", "repo.stash", { op: "pop" }, "Stash popped")} disabled={!!busyOp || !refs?.stashes.length} title="Apply the latest stash and delete it"><Icon name="pop" /> Pop</button>
      {#if newBranch === null}
        <button onclick={() => (newBranch = "")} disabled={!!busyOp} title="New branch from the selected commit (⌘B)"><Icon name="plus" /> Branch</button>
      {:else}
        <input
          class="branch-input"
          placeholder="branch-name ⏎"
          bind:value={newBranch}
          use:focusAuto
          onkeydown={(e) => { if (e.key === "Enter") createBranch(); if (e.key === "Escape") newBranch = null; }}
          onblur={() => (newBranch = null)}
        />
      {/if}
    </div>
    {#if busyOp}<span class="busy faint">{busyOp}…</span>{/if}
    <button class="icon-btn" class:on={termOpen} onclick={() => (termOpen = !termOpen)} title={termOpen ? "Hide terminal (⌥⌘T)" : "Terminal in this repo (⌥⌘T)"} aria-label="Terminal"><Icon name="terminal" /></button>
    <span class="sep"></span>
    <ThemeToggle />
  </div>

  {#if layout.showLeft}
    <Splitter side="left" label="Resize the branches panel" width={shown.left} min={PANEL.left.min} max={widest(shown.right, "left")}
      initial={PANEL.left.initial} onresize={(w) => resizePanel("left", w)} ondragging={(on) => (resizing = on)} />
    <div class="left card" transition:fade={{ duration: dur(150) }}>
      <LeftPanel {refs} onreveal={revealFromView} oncheckout={checkout} onmenu={refMenu}
        {pulls}
        activePr={centerView?.kind === "pr" ? centerView.number : null}
        onpr={openPr}
        onprmenu={prMenu}
        onprcreate={() => startCreatePr()}
        onprconnect={() => (connectOpen = true)}
        onprrefresh={() => loadPrs()} />
    </div>
  {/if}

  <div class="center card" class:with-term={termOpen} style:--term-h="{termHeight}px">
    {#if status?.operation}
      <div class="opbar" in:fly={{ y: -10, duration: dur(200) }}>
        <Icon name="merge" />
        <span><strong>{OP_LABEL[status.operation] ?? status.operation} in progress</strong>
          {#if status.conflicted.length}· {status.conflicted.length} {status.conflicted.length === 1 ? "conflicted file: resolve and stage it" : "conflicted files: resolve and stage them"}
          {:else}· no conflicts left{/if}</span>
        <span class="grow"></span>
        <button onclick={() => opStep("abort")} disabled={!!busyOp}>Abort</button>
        <button class="primary" onclick={() => opStep("continue")} disabled={!!busyOp || status.conflicted.length > 0}
          title={status.conflicted.length ? "Resolve and stage the conflicted files first" : ""}>Continue</button>
      </div>
    {/if}
    {#if !status?.operation && status?.conflicted.length}
      <div class="opbar" in:fly={{ y: -10, duration: dur(200) }}>
        <Icon name="merge" />
        <span><strong>Your local changes conflict with what you pulled</strong>
          · {status.conflicted.length} {status.conflicted.length === 1 ? "file" : "files"} to resolve. A backup of your changes stays in Stashes</span>
        <span class="grow"></span>
        <button class="primary" onclick={() => openConflict(status!.conflicted[0].path)}>Resolve…</button>
      </div>
    {/if}
    <div class="graph-wrap" class:hidden={!!diffTarget || !!centerView} class:with-bar={!!status?.operation || !!status?.conflicted.length}>
      <Graph
        bind:this={graph}
        repoPath={info.path}
        {generation}
        selected={selection}
        {wipCount}
        headSha={head?.sha}
        onselect={select}
        onrowmenu={commitMenu}
        onrefmenu={refMenu}
        active={!diffTarget && !centerView && !prompt && !menu}
      />
    </div>
    {#if diffTarget}
      <div class="diff-wrap" class:with-bar={!!status?.operation || !!status?.conflicted.length} in:fly={{ y: 14, duration: dur(200), easing: cubicOut }} out:fade={{ duration: dur(110) }}>
        <DiffView
          repoPath={info.path}
          target={diffTarget}
          reloadKey={diffReload}
          onclose={() => (diffTarget = null)}
          onchanged={refresh}
          onhistory={openHistory}
          onblame={openBlame}
        />
      </div>
    {/if}
    {#if centerView}
      <div class="diff-wrap" class:with-bar={!!status?.operation || !!status?.conflicted.length} in:fly={{ y: 14, duration: dur(200), easing: cubicOut }} out:fade={{ duration: dur(110) }}>
        {#if centerView.kind === "history"}
          <FileHistory repoPath={info.path} path={centerView.path} onclose={() => (centerView = null)} onreveal={revealFromView} onblame={openBlame} />
        {:else if centerView.kind === "pr" && pulls}
          {@const pr = pulls.items.find((p) => p.number === (centerView as { number: number }).number) ?? null}
          {#key centerView.number}
            <PrView
              repoPath={info.path}
              forge={pulls.forge}
              number={centerView.number}
              summary={pr}
              localBranch={prLocalBranch(pr ?? undefined)}
              busy={!!busyOp}
              onclose={() => (centerView = null)}
              oncheckout={checkoutPr}
              onreveal={revealFromView}
            />
          {/key}
        {:else if centerView.kind === "rebase"}
          <InteractiveRebase
            repoPath={info.path}
            base={centerView.base}
            baseShort={centerView.short}
            branch={head?.branch ?? "HEAD"}
            onclose={() => (centerView = null)}
            onstart={async (steps) => {
              const r = await act("rebase", "repo.rebaseInteractive", { base: (centerView as { base: string }).base, steps }, "Interactive rebase completed");
              // on conflicts the rebase is paused: close and let the banner take over
              return r === true || (r instanceof RpcError && r.code === "conflict");
            }}
          />
        {:else if centerView.kind === "conflict"}
          {#key centerView.path}
            <ConflictEditor
              repoPath={info.path}
              path={centerView.path}
              operation={status?.operation}
              onclose={() => (centerView = null)}
              ondone={async () => {
                centerView = null;
                await refresh();
                const next = status?.conflicted[0];
                if (next) openConflict(next.path); // straight to the next conflicted file
              }}
            />
          {/key}
        {:else if centerView.kind === "blame"}
          {#key `${centerView.path}@${centerView.sha ?? ""}`}
            <BlameView repoPath={info.path} path={centerView.path} sha={centerView.sha} onclose={() => (centerView = null)} onreveal={revealFromView} onhistory={openHistory} />
          {/key}
        {/if}
      </div>
    {/if}
    <TerminalPanel repoPath={info.path} visible={termOpen} bind:height={termHeight} onhide={() => (termOpen = false)} />
  </div>

  {#if layout.showRight}
    <Splitter side="right" label="Resize the details panel" width={shown.right} min={PANEL.right.min} max={widest(shown.left, "right")}
      initial={PANEL.right.initial} onresize={(w) => resizePanel("right", w)} ondragging={(on) => (resizing = on)} />
    <div class="right card" transition:fade={{ duration: dur(150) }}>
      {#key selection?.kind === "commit" ? selection.sha : selection?.kind}
        <div class="pane" in:fly={{ x: 10, duration: dur(170), easing: cubicOut }}>
          {#if selection?.kind === "wip"}
            <WipPanel bind:this={wipPanel} repoPath={info.path} {status} activeDiff={diffTarget} onopenfile={openFile} onchanged={refresh} onfilemenu={wipFileMenu} ondiscardall={discardAll} />
          {:else if selection?.kind === "commit"}
            <CommitPanel repoPath={info.path} sha={selection.sha} activeDiff={diffTarget} onopenfile={openFile} onreveal={revealFromView}
            onfilemenu={(f, x, y) => openMenu([...fileTools(f.path, f.status === "D" ? undefined : selection?.kind === "commit" ? selection.sha : undefined), { separator: true }, { label: "Copy file path", icon: "copy", action: () => copy(f.path, "Path") }], x, y)} />
          {:else}
            <div class="empty faint">Select a commit</div>
          {/if}
        </div>
      {/key}
    </div>
  {/if}
</div>

<style>
  .repo {
    position: relative; /* containing block for the dividers, see Splitter */
    height: 100%;
    display: grid;
    grid-template-rows: 50px minmax(0, 1fr);
    grid-template-areas: "tb tb tb" "left center right";
    column-gap: 8px;
    row-gap: 8px;
    padding: 0 8px 8px;
    background:
      radial-gradient(1200px 500px at 15% -10%, var(--glow-a), transparent 60%),
      radial-gradient(900px 400px at 100% 110%, var(--glow-b), transparent 60%),
      var(--app-bg);
    transition: grid-template-columns 0.22s var(--ease);
  }
  .repo.resizing { transition: none; } /* follow the pointer, don't chase it */
  .toolbar {
    grid-area: tb;
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 0 -8px;
    padding: 0 14px;
    background: linear-gradient(180deg, var(--toolbar-top), var(--toolbar-bottom));
    border-bottom: 1px solid var(--border);
    box-shadow: 0 1px 0 var(--hl) inset, 0 2px 10px rgba(var(--shadow-rgb), 0.06);
    backdrop-filter: saturate(1.4) blur(10px);
    -webkit-backdrop-filter: saturate(1.4) blur(10px);
    min-width: 0;
    position: relative;
    z-index: 5;
  }
  /* the traffic lights live in the tab bar above */
  .app-logo { flex: none; pointer-events: none; filter: drop-shadow(0 1px 2px rgba(var(--shadow-rgb), 0.22)); }
  .repo-name { display: inline-flex; align-items: center; gap: 7px; font-weight: 650; max-width: 220px; font-size: 13.5px; }
  .sep { width: 1px; height: 22px; background: linear-gradient(180deg, transparent, var(--border-strong), transparent); }
  .branch {
    display: inline-flex; align-items: center; gap: 6px; min-width: 0; white-space: nowrap;
    padding: 3px 10px; border-radius: 14px; background: var(--bg-sel); color: var(--accent-ink);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 18%, transparent);
  }
  .undo-group { display: inline-flex; gap: 2px; margin-right: 6px; }
  .icon-btn { padding: 5px 8px !important; }
  .actions { margin-left: auto; display: flex; align-items: center; gap: 7px; height: 100%; }
  .actions button { display: inline-flex; align-items: center; gap: 6px; padding: 5px 12px; }
  .num {
    background: linear-gradient(180deg, var(--accent-2), var(--accent)); color: #fff; border-radius: 9px;
    padding: 0 6px; font-size: 11px; font-weight: 600; box-shadow: 0 1px 3px color-mix(in srgb, var(--accent) 40%, transparent);
    animation: pop 0.35s var(--ease);
  }
  @keyframes pop { from { transform: scale(0.4); opacity: 0; } to { transform: scale(1); opacity: 1; } }
  .branch-input { width: 210px; padding: 5px 9px; animation: grow 0.18s var(--ease); }
  @keyframes grow { from { width: 60px; opacity: 0; } to { width: 210px; opacity: 1; } }
  .busy { font-size: 12px; width: 70px; animation: pulse 1.2s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: 0.45; } }
  .spin { display: inline-flex; animation: spin 0.9s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .card {
    background: var(--bg);
    border-radius: var(--radius);
    box-shadow: var(--shadow-2);
    border: 1px solid rgba(var(--shadow-rgb), 0.04);
    min-width: 0;
    min-height: 0;
    overflow: clip;
  }
  .left { grid-area: left; position: relative; z-index: 2; }
  .center { grid-area: center; position: relative; container-type: inline-size; --term-space: 0px; }
  .center.with-term { --term-space: var(--term-h); }
  .graph-wrap { position: absolute; inset: 0 0 var(--term-space) 0; }
  .graph-wrap.with-bar { top: 44px; }
  .diff-wrap.with-bar { top: 44px; } /* below the operation banner */
  .opbar {
    position: absolute;
    inset: 0 0 auto 0;
    height: 44px;
    z-index: 4;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 12px;
    font-size: 12.5px;
    color: var(--text);
    background: linear-gradient(180deg, color-mix(in srgb, var(--warn) 18%, var(--bg)), color-mix(in srgb, var(--warn) 10%, var(--bg)));
    border-bottom: 1px solid color-mix(in srgb, var(--warn) 40%, transparent);
    box-shadow: 0 2px 8px rgba(var(--shadow-rgb), 0.08);
  }
  .opbar .grow { flex: 1; }
  .opbar button { padding: 4px 12px; }
  .graph-wrap.hidden { visibility: hidden; }
  .diff-wrap { position: absolute; inset: 0 0 var(--term-space) 0; background: var(--bg); z-index: 3; }
  .icon-btn.on { color: var(--accent); background: var(--bg-sel); }
  .right { grid-area: right; position: relative; z-index: 2; }
  .pane { height: 100%; }
  .empty { padding: 20px; }
</style>
