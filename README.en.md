<img src="docs/media/hero-en.svg" width="1200" alt="2nd-brain — the AI writes, you approve: a personal wiki. You add material, the AI drafts wiki pages, the pages you approve link up and grow into a graph, and the chat answers from that wiki.">

<p align="center">
  <b>Drop in your material, the AI turns it into wiki pages, and you review them page by page.</b><br>
  A desktop app: no terminal, no git, no Obsidian setup.
</p>

<p align="center">
  <a href="#screens">Screens</a> ·
  <a href="#features">Features</a> ·
  <a href="#getting-started">Getting started</a> ·
  <a href="#faq">FAQ</a>
</p>

<p align="center">
  <a href="LICENSE"><img alt="Apache 2.0 License" src="https://img.shields.io/badge/license-Apache--2.0-FF8A3D?labelColor=20242C"></a>
  <img alt="macOS arm64 · Windows x64" src="https://img.shields.io/badge/macOS_arm64_·_Windows_x64-20242C?labelColor=20242C&color=20242C">
  <img alt="Claude Code · Codex" src="https://img.shields.io/badge/engine-Claude_Code_·_Codex-FF8A3D?labelColor=20242C">
  <a href="README.md"><img alt="한국어" src="https://img.shields.io/badge/README-한국어-20242C?labelColor=20242C&color=20242C"></a>
</p>

**Doki turns what you read into a wiki the AI writes and you approve.** Connect Claude, Codex, pi or OpenCode, drop in material,
and the AI writes linked wiki pages that you check one by one.

- **No terminal.** The app installs the Claude or Codex CLI and walks you through sign-in. Nothing else to install first. (pi and OpenCode need one provider sign-in in the terminal.)
- **Your accounts, no server.** It runs on your own AI subscription and GitHub account; this project runs no server, subscription or billing.
- **The vault is a git repository.** Every change is a commit you can undo, and the vault keeps working in Obsidian without the app.
- **Only approved pages enter the wiki.** Wiki pages the AI makes need your approval. Your own notes and plans are written at once and can be undone any time.
- **Teams too.** One GitHub sign-in lets you push, pull and open review requests (PRs) against a team repository.
- **Korean and English** screens, switchable in settings.

## Screens

<p align="center">
  <img src="docs/media/graph-growth.gif" alt="A 3D graph of a wiki growing from a single point to 2,359 pages along its links" width="720">
</p>
<p align="center"><sub>The graph's <b>growth replay</b>: the wiki grows from one point to the whole, following its real links. (Captions in the clip are Korean.)</sub></p>

### Read and write

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/en-doc-dark.png">
    <img src="docs/media/en-doc-light.png" alt="File tree on the left, a wiki document in the middle, chat on the right" width="860">
  </picture>
</p>

File tree, document, chat. Documents are a live-preview editor, so you read and edit in one place, and hovering a `[[link]]` previews that page.
In the chat on the right you ask for things in plain words ("Process my clippings"); answers land as files with an undo card.

### Find and graph

<p align="center">
  <img src="docs/media/en-search.png" alt="Keyword search results with highlighted snippets" width="49%">
  <img src="docs/media/en-graph.png" alt="A 3D graph of pages linked by wikilinks" width="49%">
</p>
<p align="center"><sub>Keyword search with Korean partial matching · A 3D graph of linked pages</sub></p>

Search finds documents by content and files such as PDFs and images by name. In the graph, pages with more links look
bigger and brighter; click one to open it beside the graph.

> These screens use a sample vault of about 80 pages of AI-agent notes.

## Features

**Setup and vault**

- Pick the AI — besides Claude and Codex you can pick pi or OpenCode. They sign in per provider, so readiness means "has a usable model"; without one the app shows the line to paste in a terminal (`pi` then `/login`, or `opencode auth login`). Models come from the list that program reports. When ollama runs on this computer its tool-capable local models join the list as `ollama/<name> · this computer`, overlaid per run without touching pi or OpenCode config files; with no other model the first local one is used. Drafts, lint and fixes run read-only; chat keeps one session per conversation (pi `--mode rpc`, `opencode serve` on 127.0.0.1 with a per-conversation password) and asks with an approval card before writes, commands and MCP tools
- Five-step first run — what to organize, AI connection (the app installs and signs in the Claude Code or Codex CLI), GitHub sign-in, vault creation, push to GitHub
- The vault is a git repository — every change is a commit; each document has history, diff and restore
- Open an existing Obsidian folder as is, or turn it into a vault without touching your files

**Material and wiki-fying**

- Add material — text, URLs, PDF, Hangul (hwp, hwpx), Word, Excel and PowerPoint become text; clip the page open in a web tab
- Wiki-fy — the AI drafts wiki pages on a work branch; only pages you read and approve enter the wiki
- Check — structure checks plus an AI review (contradictions, stale content, missing pages, duplicates), and merging two duplicate pages

**Read and write**

- Live-preview editor — `[[` autocomplete, templates, image paste, AI rewrite of a selection
- Link previews, backlinks and broken links under each page
- Tabs, split view, web tabs, tags, ⌘K and ⌘P
- Previews for images, PDF, audio, video, Word, PowerPoint and Obsidian Bases

**Find and graph**

- Keyword search (BM25) with Korean partial matching, filtered by tag or file type
- 3D link graph with a growth replay

**Chat**

- Always open on the right (⌘J); one AI session per conversation keeps the context
- Attach documents with `@`, paste images, read GitHub PRs, issues and web pages, run `/` quick commands and external tools (MCP servers)
- Files an answer writes get a card to review and undo hunk by hunk; out-of-scope tools ask for approval
- Open vault tools: local tools the vault declares with a run command (such as its viewer) get an Open button above the input when you type "open the vault viewer", even without an AI program. A request from the chat AI takes the same path. Doki shows the command and asks the first time, and asks again when the tool files change. The tool opens in a web tab when ready, or right away if it is already running, and stops when the app quits

**Teams**

- One GitHub sign-in to create a team vault, invite people and join
- Change alerts with one-click pull; your edits go out as review requests (PRs), or straight to a repository only you use
- Never pushes to a public repository

**Also**

- Korean and English screens, light and dark themes, app updates, local-only diagnostic logs and export

## Getting started

**Installers** — download the mac `.dmg` or the Windows `setup.exe` from [Releases](https://github.com/lemoncloud-io/doki-app/releases). The first run asks one question ("What do you want to organize?"), connects your AI and creates a vault. GitHub sign-in can wait.

**From source** — Node 22, pnpm 10.

```sh
pnpm install
pnpm dev                # tauri dev (needs a Rust toolchain)
pnpm lint
pnpm test               # vitest (renderer, shared)
pnpm test:e2e           # web e2e: the renderer on a fake backend (Playwright, Chrome)
cargo test --workspace  # Rust crates and src-tauri
pnpm exec tauri build   # installers (release steps in docs/RELEASE.md)
```

Contributions: [CONTRIBUTING.md](CONTRIBUTING.md). Security reports: [SECURITY.md](SECURITY.md). Architecture notes are in [CLAUDE.md](CLAUDE.md), product assumptions in [PRODUCT.md](PRODUCT.md), design rules in [DESIGN.md](DESIGN.md), and past decisions in [`docs/decisions/`](docs/decisions) (Korean).

## FAQ

<details>
<summary><b>Is it free?</b></summary>

The app is open source under the Apache 2.0 license. The AI runs on your own Claude or Codex account, a provider you connect through pi or OpenCode, or ollama on this computer; this project charges no subscription.

</details>

<details>
<summary><b>Where does my data live?</b></summary>

The vault is a folder (a git repository) on your computer. This project has no server. The only things that leave your
machine are the questions and documents sent to your AI program, and the vault if you choose to push it to GitHub. It never pushes to a public repository.

</details>

<details>
<summary><b>What if the AI gets a page wrong?</b></summary>

Wiki-fying runs in a separate workspace, and only pages you approve enter the wiki. Rejected pages go back to how they
were, and you can undo right after merging. Every change is a commit, so a document's history can take you back to any earlier version.

</details>

<details>
<summary><b>Do I need Obsidian?</b></summary>

No. Reading, writing and search all happen in the app. The vault is a plain Markdown folder, so it also opens in Obsidian,
and you can open an existing Obsidian folder in the app.

</details>

<details>
<summary><b>Which computers does it run on?</b></summary>

Apple Silicon Macs (arm64) and Windows x64. There are no Intel Mac or Linux installers.

</details>

## License

[Apache 2.0](LICENSE)