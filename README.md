<p align="center">
  <img src="assets/app-icon/icon-1024.png" alt="Atelier's icon" width="112">
</p>

<h1 align="center">Atelier</h1>

<p align="center">
  Pages, databases and whiteboards in a native app that works entirely on
  your computer, encrypted, without an account.
</p>

<p align="center">
  <a href="https://github.com/atelier-workspace/atelier-desktop/releases">Download</a>
  ·
  <a href="https://github.com/atelier-workspace/atelier-desktop/issues">Report a problem</a>
  ·
  <a href="DEVELOPING.md">Build it yourself</a>
</p>

> **Early alpha.** Atelier is a prototype used every day by the people who
> build it. Things change from one version to the next, and some features
> are still missing. Keep a copy of anything you can't afford to lose.

## Why Atelier

I forget everything, so I've relied on Notion as a second brain for years.
But my data never really felt like mine, and I couldn't gather my sketches,
notes and projects in one map. So I'm building Atelier: simple, private,
creative, and, I hope, one day shaped by its community.

## What it is

Atelier is a place for your notes and your knowledge: write pages, organise
them in databases, and lay them out on whiteboards. Its principles:

- **Native.** Written in Rust, drawn on the GPU: no browser inside, quick
  to open, light on memory.
- **Local-first.** Everything works offline, without an account or a
  server. Your workspace is a folder on your computer.
- **Encrypted.** The workspace is encrypted on your device, with a key
  kept in the system keychain and a recovery phrase only you hold.
- **For individuals.** Made for one person's notes and projects, not for a
  company's intranet.
- **Never lose anything.** Saved as you type, safe if the app or the
  computer crashes, backed up every day, and exportable to Markdown, CSV
  and HTML that open without Atelier.

## What you can do today

- **Pages** made of blocks: headings, lists, to-dos, toggles, quotes,
  callouts, code, equations, images, files and simple tables, with mentions
  and backlinks between pages.
- **Databases** with properties, and table, board and gallery views, with
  sorts and filters; inside a page or on their own; lock one, or copy rows
  from one to another.
- **Dates and reminders**: a date panel with end dates, and reminders that
  ring as macOS notifications.
- **Whiteboards**, infinite canvases: shapes with text, free text,
  sections, arrows that follow what they join, tables, images and files,
  and drawing by hand with a pen, a highlighter and an eraser. Pages and
  databases sit on them as cards or show their content, scenes keep a view
  to come back to, and a page can show a whole board, or one scene, in a
  frame that opens with a zoom.
- **Favourite pages, tabs, a side panel and search** across titles and
  content, with a command palette (⌘K).
- **A keyboard for everything**: shortcuts that follow your keyboard
  layout, a block menu from the keyboard, Markdown shortcuts while typing.
- **Your look**: a calm, flat design, seven tints and a dark mode.
- **Import** from Notion or an Obsidian vault, **export** to Markdown, CSV
  or HTML, **back up** and restore.
- **Updates** inside the app, signed, with your workspace upgraded safely.

What comes next (finishing touches, sync between devices, an iPad version
with handwriting) is on its way.

## Install

From a terminal, on macOS (Apple silicon) or Linux (x86-64):

```bash
curl -fsSL https://atelier-workspace.github.io/atelier-website/install.sh | sh
```

The [script](https://atelier-workspace.github.io/atelier-website/install.sh)
checks its download against the checksum recorded on the website, then puts
Atelier in `/Applications` (macOS), or the AppImage in `~/Applications`
(Linux). Installed this way, the app opens on a Mac without a warning.

Or download the latest version from the
[Releases](https://github.com/atelier-workspace/atelier-desktop/releases):

- **macOS**: the `.dmg`. The app is not notarised yet, so macOS refuses to
  open it the first time: open it once and close the warning, then in
  System Settings › Privacy & Security, choose **Open Anyway**.
- **Linux**: the `.AppImage`. Make it executable, then run it.

On Linux, the workspace key goes into the Secret Service (GNOME Keyring, or
KWallet with its Secret Service enabled).

Windows is not supported yet.

## How it is made

Atelier is built in four repositories:

| Repository | What it holds |
|---|---|
| `atelier-desktop` (this one) | The desktop app: windows, drawing, keyboard and mouse, built with [GPUI](https://gpui.rs), the UI framework of the Zed editor. |
| `atelier-core` | Every rule and all the data: the block tree, databases, saving, encryption, search. It never depends on a UI library. |
| [`atelier-docs`](https://github.com/atelier-workspace/atelier-docs) | The product spec (in French), the architecture with diagrams, and every design decision (ADRs). |
| `atelier-website` | The [website](https://atelier-workspace.github.io/atelier-website/), with the release notes of every version. |

The app builds the core from a clone of `atelier-core` next to this
repository. [DEVELOPING.md](DEVELOPING.md) explains how the app is built,
run and tested.

**Made by a human, with Claude's help.** Atelier is developed with the help
of Claude, Anthropic's AI, on the technical side (the Rust code): to get the
most out of the technology and keep development moving. The concept and the
design stay human-made as far as possible. I'm Alexandre, I design the
project and its architecture, and I'm always glad to talk about the app: its
direction, its problems and what comes next. Open an
[issue](https://github.com/atelier-workspace/atelier-desktop/issues) to
start.

## Licence

[GNU Affero General Public License v3.0 or later](https://www.gnu.org/licenses/agpl-3.0.html).
