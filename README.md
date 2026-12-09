<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="104" alt="Doki app icon">
</p>

<h1 align="center">Doki</h1>

<p align="center">
  <b>Doki turns what you read into a wiki. The AI writes the pages, and you decide which ones stay.</b><br>
  An open-source second brain app for macOS and Windows. You don't need a terminal or git, and there's no server to sign up for.
</p>

<p align="center">
  <a href="https://github.com/lemoncloud-io/doki-app/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/lemoncloud-io/doki-app?label=download&color=FF6B4A&labelColor=20242C"></a>
  <img alt="macOS arm64 · Windows x64" src="https://img.shields.io/badge/macOS_arm64_·_Windows_x64-2BA5A0?labelColor=20242C">
  <img alt="Claude Code · Codex" src="https://img.shields.io/badge/AI-Claude_Code_·_Codex-FFC43D?labelColor=20242C">
  <a href="LICENSE"><img alt="Apache 2.0" src="https://img.shields.io/badge/license-Apache--2.0-20242C?labelColor=20242C"></a>
</p>

<p align="center">
  <b>English</b> · <a href="README.ko.md">한국어</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/en-doc-dark.png">
    <img src="docs/media/en-doc-light.png" alt="Doki second brain app with the file tree on the left, a wiki page in the middle and a chat answer that cites the pages it used on the right" width="900">
  </picture>
</p>

**Doki is an open-source AI second brain app.** It turns the articles, PDFs and notes you save into a personal wiki: a
folder of linked Markdown pages written by the AI you already pay for (Claude Code or Codex). You read each page before it
goes in. Later, when you ask the chat a question, it answers from your own wiki and cites the pages it used.

Most of what we save never gets read again. Doki is for people who want to turn that pile into knowledge without
learning Obsidian, a terminal or git.

## How it works

| 1. Collect | 2. Draft | 3. Approve | 4. Ask |
| :-- | :-- | :-- | :-- |
| Drop in text, links, PDFs, Word, Excel, PowerPoint or HWP files. Doki converts each one to text. | The AI turns your sources into linked wiki pages. It works on a separate branch, so the wiki stays as it was. | Read each draft and include it or leave it out. Only the pages you include enter the wiki. | Chat answers from your wiki and lists the pages it read. |

## Why Doki

- **No setup.** Doki installs the Claude Code or Codex CLI for you and walks you through sign-in.
- **Your accounts, no server of ours.** Doki runs on your own AI subscription and GitHub account. This project has no server, subscription or billing.
- **Plain files you own.** Your vault is a folder of Markdown files kept in git. Every change is a commit, so you can undo anything.
- **You approve what goes in.** The AI drafts wiki pages, and you decide which ones join the wiki. Notes and plans you ask for in chat are written right away, and you can undo each one.
- **Teams.** With one GitHub sign-in you can share a vault, pull your team's changes and send your own as pull requests.
- **English and Korean.** Switch the app language in Settings.

## Tour

### Approvals

<p align="center">
  <img src="docs/media/en-review.png" alt="The Approvals tab with three draft pages, each with Read, Include and Leave out buttons" width="900">
</p>

New drafts wait in the Approvals tab. Open a page next to the list, read it, then include it or leave it out. If you
edited a draft page by hand while it waited, Doki marks it and locks the reject button, so you can't lose your edit by accident.

### Search and graph

<p align="center">
  <img src="docs/media/en-search.png" alt="Keyword search for memory with highlighted results" width="49%">
  <img src="docs/media/en-graph.png" alt="A 3D graph of linked wiki pages grouped into clusters" width="49%">
</p>

Search matches the text inside documents and finds PDFs and images by file name. In the 3D graph, pages with more links
are bigger and brighter, and clicking one opens it beside the graph.

### Growth replay

<p align="center">
  <img src="docs/media/en-graph-growth.webp" alt="The growth replay: the wiki graph grows from one page to the whole wiki, following its real links" width="760">
</p>

Growth replay redraws the graph from the first page to today along the links your wiki actually has.

<sub>The screenshots show a sample vault built from public notes on learning and memory, not anyone's real data.</sub>

## Features

**Getting started**

- A five-step first run: what you want to organize, connecting an AI, GitHub sign-in (optional), creating a vault and putting it on GitHub. If you're signed in, Doki makes you a private `doki` repository from the starter template.
- Open a Markdown folder you already have, or turn it into a vault. Doki doesn't change your existing files.
- The starter vault includes `areas/` (daily notes, weekly reports, ideas) with templates. `private/` is ignored by git, so it is never committed or shared.
- The Help menu has a usage guide, a seven-card tour, a shortcut sheet and a way to report a problem.

**Sources and drafts**

- Add text, URLs, PDF, HWP/HWPX, Word, Excel and PowerPoint. Clip the page you're viewing in a web tab.
- While the AI writes a draft, you can follow each source's progress and read the text as it appears.
- Check runs a structure lint and an AI review for contradictions, outdated content, missing pages and duplicates, and can merge two pages that say the same thing.

**Reading and writing**

- A live-preview Markdown editor: `[[` autocomplete, templates, image paste, and AI edits on a selection.
- Link previews on hover, backlinks, broken links and unlinked mentions.
- Tabs, side-by-side split, web tabs, tags, and a Focus mode that hides everything but the document.
- Previews for images, PDF, audio, video, Word and PowerPoint. Open Bases (`.base`) files as a table, cards, a list or a kanban board.
- Every document has a history: compare versions and restore any of them.

**Search and graph**

- BM25 keyword search with partial matching for Korean. Filter by tag and file type.
- A 3D link graph with clusters and growth replay.

**Chat**

- The chat is always on the right (⌘J). Each conversation keeps its AI session open, so it remembers what you said before.
- Attach documents with `@`, paste images, read GitHub PRs, issues and web pages, run `/` quick commands and connect MCP servers.
- When an answer writes files, a card lets you review each change and undo it. Tools outside the allowed scope ask you first.
- Select text in a document and send it to the chat as a quote.
- Choose the model and its reasoning effort, and see how full the conversation is and how much of your plan you've used.
- Open tools your vault declares, such as a vault viewer, from the chat or from **Mini apps** in the sidebar (shown only when the vault has some). Apps inside a tool get their own buttons. Doki shows the command and asks once, then opens the tool in its own window.

**Teams**

- Create a team vault, invite people and join one, all with a GitHub sign-in.
- Doki tells you when your team pushes changes, and you pull them in one click.
- Your edits and approved pages go to GitHub. A repository only you use gets a direct push. A team repository gets a pull request. Doki never pushes to a public repository.

**And more**

- Use your vault from other AI apps. Connect a read-only MCP server (search, read, backlinks, list) to Claude Code, the Claude app or Codex, for each vault.
- Light and dark themes, in-app updates, and diagnostic logs that stay on your computer until you export them.
- Development builds can also use pi and OpenCode, including local ollama models.

## Getting started

1. Download the latest `.dmg` (Mac) or `setup.exe` (Windows) from [Releases](https://github.com/lemoncloud-io/doki-app/releases/latest).
2. Open Doki. The first run asks one question at a time: what you want to organize, which AI to connect, then where to keep your vault.
3. Drop in a few sources, start a draft and approve the pages you want.

You can sign in to GitHub later. For install details, see [Install and uninstall](#install-and-uninstall).

## FAQ

### What is Doki?

Doki is a free, open-source second brain app for macOS and Windows. You add sources, and Claude Code or Codex drafts
linked wiki pages from them. Only the pages you approve stay, and the chat answers your questions from that wiki.

### What is a second brain?

A second brain is a personal knowledge base: what you read and learn, kept outside your head so you can find it and use
it again. Most second brain and PKM (personal knowledge management) tools leave the writing and linking to you. In Doki
the AI writes and links the pages, and you decide which ones stay.

### How is Doki different from Obsidian?

Obsidian is a Markdown editor where you write and link pages yourself, and AI comes through plugins you set up. Doki
starts from the AI: it installs Claude Code or Codex for you, drafts the pages and asks you to approve each one. You read,
write and search in Doki, and you can view Bases files as tables and cards. Your vault is still a plain Markdown folder,
so any other Markdown editor can open it.

### How is Doki different from NotebookLM or uploading files to ChatGPT?

Those tools answer from files you upload to their service. Doki writes what the AI finds in your sources into wiki
pages on your own computer and keeps them in git. You can read, edit, search and undo every page, and the files stay
readable without Doki.

### Which AI does Doki use?

The one you already have. Doki runs the Claude Code CLI (with your Claude account) or the Codex CLI (with your ChatGPT
account), and installs either one for you on the first run. You pick the model and reasoning effort in the chat.

### Is it free?

Yes. Doki is open source under the Apache 2.0 license. The AI runs on your own Claude or Codex account, and this project
charges nothing.

### Where does my data live?

On your computer. Your vault is a folder (a git repository), and this project has no server. Only two things leave your
computer: what you send to your AI program, and your vault, if you choose to put it on GitHub. Doki never pushes to a
public repository.

### What if the AI gets a page wrong?

Leave it out. Drafts are written on a separate branch, and only the pages you include enter the wiki. Right after you add
pages, you can undo the whole merge. Because every change is a commit, a document's history can also take you back to any
earlier version.

### Can I use my existing notes?

Yes. Open a Markdown folder you already have, or turn it into a vault. Doki doesn't change your existing files.

### Can a team share one wiki?

Yes. With one GitHub sign-in you can share a vault, pull your team's changes and send your own as pull requests.

### Which computers does it run on?

Apple Silicon Macs (arm64) and Windows x64. There are no installers for Intel Macs or Linux.


## Install and uninstall

**Mac.** Open the `.dmg` and drag Doki into `Applications`. To uninstall, run
`bash "/Applications/Doki.app/Contents/Resources/Uninstall Doki.command"` in Terminal. It removes the app, its data and the
CLIs Doki installed. Moving the app to the Trash removes only the app.

**Windows.** Run `setup.exe`. You don't need admin rights. The installer isn't code-signed yet, so if SmartScreen warns
you, click **More info**, then **Run anyway**. To uninstall, use **Settings → Apps → Installed apps**.
If Doki installed a CLI, the uninstaller asks once whether to remove it too. Check **Delete app data** to remove Doki's
settings as well.

The Claude and Codex CLIs aren't bundled. Doki downloads them when you click **Install** on the first screen. Uninstalling
Doki never touches your vault folders or any CLI you installed yourself. Details are in [`docs/RELEASE.md`](docs/RELEASE.md)
§ 언인스톨 and [`docs/INSTALL-TEST.md`](docs/INSTALL-TEST.md).

## Development

Doki is built with Tauri 2 and Rust, with a React 19 front end. You need Node 22, pnpm 10 and the Rust toolchain from
`rust-toolchain.toml`.

```sh
pnpm install
pnpm dev                # dev window (tauri dev)
pnpm lint
pnpm typecheck
pnpm test               # vitest (renderer and shared code)
pnpm test:e2e           # web e2e: the renderer in Chrome on a fake backend (Playwright)
cargo test --workspace  # Rust crates and src-tauri
pnpm exec tauri build   # installers (release steps: docs/RELEASE.md)
```

- `src/renderer` is the React app, `src-tauri` is the Tauri shell and its commands, and `crates/*` hold the
  domain logic (git, vault, wiki, search, engines, chat, drafts, approvals, GitHub). [CLAUDE.md](CLAUDE.md) maps it all.
- Every pull request to main runs `ci.yml` (lint, typecheck, vitest and build, with web e2e in parallel). Pull
  requests that touch Rust also run `rust.yml` (cargo test on macOS and Windows). The `macos` gate in `ci` must be green to merge.
- The app doesn't use git or Python from the user's computer. It bundles git (`node scripts/fetch-git.mjs`), and Rust
  (`crates/doki-verify`) checks a draft before it merges.
- The images in this README come from `scripts/capture-readme-shots.mjs`, which drives the web e2e app on a sample vault (`?demo=en|ko`).

Read [CONTRIBUTING.md](CONTRIBUTING.md) before you open a pull request. Report security issues as described in
[SECURITY.md](SECURITY.md). For the product's assumptions, see [PRODUCT.md](PRODUCT.md). For screen design, see
[DESIGN.md](DESIGN.md). Design decisions are recorded in [`docs/decisions/`](docs/decisions).

## License

[Apache 2.0](LICENSE)
