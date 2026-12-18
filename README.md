<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-dark.jpg">
    <img src="docs/images/hero.jpg" alt="Sepia — the open-source Git client for macOS" width="100%">
  </picture>
</p>

<h1 align="center">Sepia <sup>beta</sup></h1>

<p align="center">
  <b>A fast, private Git client for macOS.</b><br>
  The visual Git workflow you love — in a <b>5.6 MB</b> app with <b>no telemetry</b> and <b>no account</b>.
</p>

<p align="center">
  <img src="docs/images/badges/status.svg" alt="Status: beta">
  <img src="docs/images/badges/macos.svg" alt="macOS 14+">
  <img src="docs/images/badges/rust.svg" alt="Core: Rust">
  <img src="docs/images/badges/tauri.svg" alt="Shell: Tauri 2">
  <img src="docs/images/badges/svelte.svg" alt="UI: Svelte 5">
  <img src="docs/images/badges/size.svg" alt="App size: 5.6 MB">
  <img src="docs/images/badges/telemetry.svg" alt="Telemetry: none">
  <a href="LICENSE"><img src="docs/images/badges/license.svg" alt="License: MIT"></a>
</p>

<p align="center">
  <a href="#why">Why Sepia</a> ·
  <a href="#benchmarks">Benchmarks</a> ·
  <a href="#features">Features</a> ·
  <a href="#compare">Compare</a> ·
  <a href="#install">Install</a> ·
  <a href="#shortcuts">Shortcuts</a> ·
  <a href="#privacy">Privacy</a>
</p>

> [!NOTE]
> 🧪 **Sepia is in beta.** It already handles everyday work — it was built and tested against real
> repositories — but it is young: expect rough edges, and keep your usual tools at hand for anything
> critical. Bug reports and ideas are very welcome.

<a id="why"></a>

## ✨ Why Sepia

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>⚡ Tiny and fast</h3>
      A <b>5.6 MB</b> app that uses about <b>150 MB</b> of memory with a repository open, and lays out
      the whole 54,693-commit history of Homebrew in <b>half a second</b>.
    </td>
    <td width="50%" valign="top">
      <h3>🔒 Private by design</h3>
      No telemetry, no analytics, no crash reporter, no account, no update pings. It talks to your Git
      remotes — and to GitHub or GitLab for pull requests, only when you use them.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>🧰 Everything you need</h3>
      Commit graph, line-by-line staging, interactive rebase, a conflict editor, undo with ⌘Z,
      an integrated terminal and pull requests — the features you open a Git client for.
    </td>
    <td width="50%" valign="top">
      <h3>🍎 At home on macOS</h3>
      Native window and menus, the system WebKit instead of a bundled browser, ⌘ shortcuts everywhere,
      and a sand-light and abyss-dark theme with a Dock icon that follows along.
    </td>
  </tr>
</table>

<a id="benchmarks"></a>

## 📊 Benchmarks

<p align="center">
  <img src="docs/images/benchmarks.svg" alt="Size on disk: GitKraken 665 MB, GitHub Desktop 398 MB, Sepia 5.6 MB. Memory with a repository open: GitKraken 747 MB, GitHub Desktop 595 MB, Sepia 151 MB." width="100%">
</p>

| | GitKraken 12.8 | GitHub Desktop 3.4 | **Sepia 0.1** |
|---|:---:|:---:|:---:|
| 📦 **Size on disk** | 665 MB | 398 MB | **5.6 MB** · 119× smaller |
| 🧠 **Memory, repo open** | 747 MB | 595 MB | **151 MB** · 5× less |
| ⚙️ **Engine** | Electron 44 (bundled Chromium + Node) | Electron 34 (bundled Chromium + Node) | **Rust + system WebKit** (Tauri 2) |
| 📡 **Telemetry** | Sentry, OpenTelemetry, remote config | Usage stats (opt-out) | **None** |
| 👤 **Account** | Required | Optional | **None** |
| 🔓 **Source** | Proprietary | Open source (MIT) | **Open source (MIT)** |

**Speed on a big repository** — [Homebrew/brew](https://github.com/Homebrew/brew), 54,693 commits:

| ⏱️ Task | Sepia |
|---|---:|
| Open the repository | 15 ms |
| Working-tree status | 50 ms |
| First rows of the graph on screen | 0.33 s |
| Whole history laid out (lanes for all 54,693 commits) | 0.48 s |
| *For reference: `git log --graph --oneline --all` printing its text graph* | *0.45 s* |

<details>
<summary>🔬 <b>How these numbers were measured</b></summary>

<br>

- **Machine:** Apple M3, 16 GB, macOS 14.4.1, git 2.39.3 — 16 December 2026.
- **Size:** `du -sh` of each installed `.app`.
- **Memory:** physical footprint (`footprint`, the number macOS itself uses) added up over **every**
  process of the app. For Sepia that includes the WebKit content, GPU and networking processes.
  - Sepia: median of 3 launches with a 278-commit repository open — `tools/measure-ram.sh`.
  - GitKraken: one reading while in everyday use.
  - GitHub Desktop: one reading 18 s after launch, with the repository it had open last.
- **Speed:** Sepia's core through its release-mode bridge, median of 5 runs — `tools/bench-rpc.sh`.
- **Telemetry:** endpoints found in the app bundles — GitKraken: `otel.gitkraken.com`,
  `ingest.sentry.io`, `configs.gitkraken.dev`; GitHub Desktop: `central.github.com/api/usage/desktop`
  with a setting to opt out. Sepia: none — `lsof` shows no connections other than your remotes and,
  for pull requests, the GitHub/GitLab API.

Your numbers will differ with your repositories; the scripts are in [`tools/`](tools).

</details>

<a id="features"></a>

## 🧭 Features

### 🌳 History

- 🌿 **Commit graph** with lanes, merges, branches, tags and HEAD — scroll through the entire history.
- 🔎 **Commit details** with per-file diffs, and a **WIP** row for your uncommitted work.
- 🕰️ **File history** that follows renames, and **blame** to see who changed each line.

### ✏️ Your working copy

- ✅ **Stage, unstage or discard** whole files, single hunks or **individual lines** (⇧-click for a range).
- 📝 **Commit** with summary and description (⌘⏎), or stage everything and commit (⌘⇧⏎).
- 📦 **Stash / Pop** from the toolbar, plus apply, pop and drop from the sidebar.
- 🗑️ **Discard all changes** in one click — and get them back with ⌘Z.

### 🔀 Branching and rewriting

- 🌱 Create, rename, check out and delete branches (locally or on the remote, with a warning if unmerged).
- 🍒 **Cherry-pick, revert, reset** (soft, mixed, hard), **merge** and **rebase** from any commit or branch.
- 🪄 **Interactive rebase**: drag to reorder, then pick, reword, squash, fixup or drop.
- 🧩 **Conflict editor**: both sides next to each other — choose per block, keep both, or edit by hand.
- ↩️ **Undo and redo** (⌘Z / ⇧⌘Z) for commits, cherry-picks, resets, merges, rebases, pulls, checkouts,
  branches, tags and stashes. It refuses rather than guesses if the repository changed meanwhile.

### ☁️ Remotes and collaboration

- ⬇️ **Pull that never gets stuck**: your local changes (staged, unstaged and new files) are stashed,
  the pull runs, and they come back. If they clash with what arrived, the conflict editor opens and a
  backup stays in Stashes; if the pull stops on a merge or rebase, they return when you continue or abort.
- ⬆️ **Push** (sets the upstream for you), **fetch** (⌘L) and **clone** with live progress.
- 🔃 **GitHub pull requests and GitLab merge requests**: list, details with checks and reviews,
  checkout (forks too), and create one from any branch — pushing it first if needed.
- 📥 **Import** your repositories from GitKraken or by scanning a folder.

### 💻 Comfort

- 🖥️ **Integrated terminal** (⌥⌘T): your own shell in the repository folder; it keeps running while hidden.
- 🗂️ **Tabs** for several repositories (⌘T, ⌘W, ⌘1…9, ⇧⌘T to reopen), remembered between launches.
- 🌗 **Light and dark themes** — follow the system or pick one.
- ↔️ **Resizable panels**: drag the gap beside the branches or the details panel (double-click resets it); sizes and hidden panels are remembered.
- 🔄 **Live refresh** when files change (build output and other ignored files don't count).

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/concept-ui-dark.jpg">
    <img src="docs/images/concept-ui.jpg" alt="Sepia interface concept" width="100%">
  </picture>
  <br><sub>Design concept used to guide the interface (generated image, not a screenshot).</sub>
</p>

<a id="compare"></a>

## 🆚 How it compares

| | GitKraken | GitHub Desktop | **Sepia** |
|---|:---:|:---:|:---:|
| Visual commit graph | ✅ | ❌ | ✅ |
| Line-by-line staging | ✅ | ✅ | ✅ |
| Interactive rebase | ✅ | ◐ reorder & squash | ✅ |
| Built-in conflict editor | ✅ | ❌ opens your editor | ✅ |
| Undo with ⌘Z | ✅ | ◐ last commit | ✅ |
| Integrated terminal | ✅ | ❌ | ✅ |
| GitHub pull requests | ✅ | ✅ | ✅ |
| GitLab merge requests | ✅ | ❌ | ✅ |
| Works without an account | ❌ | ✅ | ✅ |
| No telemetry | ❌ | ◐ opt-out | ✅ |
| Open source | ❌ | ✅ | ✅ |

<sub>✅ yes · ◐ partly · ❌ no — based on the versions benchmarked above. Spotted a mistake? Please open an issue.</sub>

<a id="install"></a>

## 🚀 Install

Sepia isn't on the App Store or Homebrew yet — building it takes a couple of minutes.

**1. Get the tools** — [Rust](https://rustup.rs) (stable), Node 20+, Xcode Command Line Tools and `git`.

**2. Build the app**

```bash
git clone <this-repository> sepia && cd sepia
npm --prefix ui install
npm --prefix ui run build
cd src-tauri && ../ui/node_modules/.bin/tauri build --bundles app
```

**3. Move it to Applications**

```bash
ditto ../target/release/bundle/macos/Sepia.app /Applications/Sepia.app
open -a Sepia --args /path/to/a/repo     # or open it and pick a repository
```

> 💡 The build is signed ad hoc for your own Mac. If you copy it to another Mac, open it the first time
> with right-click → **Open**.

<a id="shortcuts"></a>

## ⌨️ Keyboard shortcuts

| Shortcut | Action |
|---|---|
| ⌘L | Fetch |
| ⌘B | New branch from the selected commit |
| ⌘⇧S / ⌘⇧U | Stage all / unstage all |
| ⌘⏎ / ⌘⇧⏎ | Commit / stage all and commit |
| ⌘⇧M | Jump to the commit message |
| ⌘Z / ⇧⌘Z | Undo / redo the last Git operation (outside text fields) |
| ⌥⌘T | Show or hide the terminal · ⌘K clears it |
| ⌘T / ⌘W / ⇧⌘T | New tab / close tab / reopen closed tab |
| ⌘1 … ⌘9 | Go to tab |
| ↑ ↓ · J K | Previous / next commit |
| ⌘J / ⌘K | Show or hide the left / right panel (drag the gap beside it to resize) |
| Esc | Close the diff or the current view |

<a id="privacy"></a>

## 🔐 Privacy

Sepia has no servers and no account. Here is **everything** it connects to:

| What | When | Why |
|---|---|---|
| 🗄️ Your Git remotes | Fetch, pull, push, clone | Through your own `git`, with your SSH keys or Keychain credentials |
| 🐙 GitHub / GitLab API of your remote | When a repository opens, on fetch, or when you press refresh | Pull requests — skipped if the remote isn't on GitHub or GitLab |

No analytics, no crash reports, no update checks. For pull requests it reuses your **GitHub CLI**
(`gh`) session if you have one, or a personal token that is checked against the API and stored in the
**macOS Keychain**. Public GitHub repositories work without any credentials.

## 🛠️ Under the hood

| Layer | Technology |
|---|---|
| 🦀 Core | Rust — talks to the system `git`, parses its output, lays out the graph, one JSON RPC |
| 🪟 Shell | Tauri 2 — native window and menus, file watcher, PTY terminal, Dock icon |
| 🎨 Interface | Svelte 5 + TypeScript, ~200 KB of JavaScript (the terminal loads its 330 KB only when opened) |
| 🧪 Tests | 100+ tests against real Git repositories, real PTYs and a fake GitHub/GitLab API |

<details>
<summary>👩‍💻 <b>Development</b></summary>

<br>

```bash
npm --prefix ui install
cargo test --workspace                       # core, terminal, pull requests, file watcher
# The interface in a browser against real repositories (no Tauri):
cargo run -p sepia-devbridge -- /path/to/repo &
npm --prefix ui run dev                      # http://localhost:5174
# Native app in development mode:
cd src-tauri && ../ui/node_modules/.bin/tauri dev
```

| Folder | Contents |
|---|---|
| `crates/sepia-core` | Git backend, parsers, lane layout, terminal, GitHub/GitLab client, RPC |
| `src-tauri` | Window, `rpc` command, file watcher, native menu, Dock icon per theme |
| `ui` | Svelte 5 + Vite interface |
| `tools/devbridge` | Development-only HTTP bridge (runs the interface in a browser) |
| `tools/icon` | Original icon artwork and its macOS template |
| `tools/readme` | Generator for this README's badges and charts |
| `tools/measure-ram.sh`, `tools/bench-rpc.sh` | The benchmark scripts |
| `docs` | Technical specification (in Spanish) and images |

</details>

## 🦑 Why "Sepia"?

A sepia is a cuttlefish — a clever, eight-armed cousin of the octopus — and the warm brown ink it gives
its name to is the colour of the light theme. The app used to be called *GitOcean*; it was renamed so as
not to borrow the "Git" trademark, which the [Git trademark policy](https://git-scm.com/about/trademark)
reserves. Sepia is not affiliated with Git, GitKraken, Axosoft or GitHub.

## 📄 License

[MIT](LICENSE) © 2026 Adria Tomas Altes.
