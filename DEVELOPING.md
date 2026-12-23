# Developing atelier-desktop

How to build, run and check the desktop app of Atelier. What the app is,
for visitors, is in the [README](README.md).

All the rules and the data live in `atelier-core`; this app turns keyboard
and mouse events into calls to the core, and draws the result. Built with
[GPUI](https://gpui.rs), the UI framework of the Zed editor, taken from
Zed's repository at a pinned commit
([ADR 0006](../atelier-docs/adr/0006-gpui-from-zed-repository.md)). The
interface uses San Francisco (the system font) on macOS and Inter on Linux;
the shipped fonts are in `assets/fonts/`.

The links to `../atelier-core` and `../atelier-docs` work in a checkout
where the three repositories sit side by side.

## Where to find what

- `src/main.rs`: the entry point; `src/editor/`: the window, one module per
  feature; `src/commands/`: every shortcut. Every module:
  [code layout](../atelier-docs/architecture/code-layout.md#atelier-desktop).
- How the app works, with diagrams:
  [desktop interface](../atelier-docs/architecture/desktop-interface.md) and
  [saving, backups and crashes](../atelier-docs/architecture/saving-and-crashes.md).
- `assets/`: fonts, icons, the app's icon; `examples/`: small prototypes;
  `scripts/`: checks, signed runs, bundles and releases.
- What is being built: [where we are](../atelier-docs/roadmap/status.md).

## Getting the code

The three repositories are cloned side by side: the app builds the core from
`../atelier-core`.

```bash
mkdir Atelier && cd Atelier
git clone git@github.com:atelier-workspace/atelier-core.git
git clone git@github.com:atelier-workspace/atelier-desktop.git
git clone git@github.com:atelier-workspace/atelier-docs.git
cd atelier-desktop
git -C ../atelier-core switch proto && git -C ../atelier-docs switch proto && git switch proto
```

Work happens on `proto`; `main` only holds releases.

## Requirements

- **Rust**, recent stable, installed with [rustup](https://rustup.rs) (GPUI
  from Zed's repository follows the latest releases). The first build
  downloads Zed's repository and takes a while.
- **macOS**: the Command Line Tools are enough (`xcode-select --install`);
  Metal shaders are compiled at launch.
- **Linux**: a C compiler and the development files of the window system,
  fonts, Vulkan and OpenSSL (SQLCipher, which encrypts the workspace, uses
  OpenSSL on Linux). On Debian or Ubuntu:

  ```bash
  sudo apt install build-essential cmake clang pkg-config libssl-dev \
      libfontconfig-dev libwayland-dev libxkbcommon-x11-dev libx11-xcb-dev \
      libglib2.0-dev libvulkan1 mesa-vulkan-drivers
  ```

  On Fedora: `gcc gcc-c++ cmake clang openssl-devel fontconfig-devel
  wayland-devel libxkbcommon-x11-devel libxcb-devel glib2-devel
  vulkan-loader`. On Arch: `base-devel cmake clang openssl fontconfig wayland
  libxkbcommon-x11 libxcb glib2 vulkan-icd-loader`. If a build still misses a
  library, Zed's own script installs everything Zed needs (a superset):
  `script/linux` in Zed's repository, also in Cargo's copy of it
  (`~/.cargo/git/checkouts/zed-*/*/script/linux`).

  The workspace key goes into the **Secret Service** (GNOME Keyring, or
  KWallet with its Secret Service enabled). Without one running, use
  `--insecure-dev-keys` (see below).

## Running

Arguments go after `--` with `cargo run`. Release builds (`--release`) are
much faster: use them to judge speed.

```bash
cargo run                                   # your workspace (opened, or created on first launch)
cargo run --release                         # the same, optimized
scripts/run.sh                              # the same, signed on macOS (see below)
```

### Options

| Option | What it does |
|---|---|
| *(none)* | Opens your workspace from the app's data folder (see [Your workspace](#your-workspace)), or creates one on first launch, with the welcome pages and a recovery phrase to note down. |
| `--workspace <folder>` | Opens (or creates) the workspace in another folder, for example a throwaway one: `--workspace /tmp/try`. |
| `--insecure-dev-keys` | Keeps the workspace key in a plain file of the workspace folder (`insecure-dev-keys/`) instead of the system keychain. **Not secure**: for tests, scripts, and Linux without a Secret Service. Use it with `--workspace` on a throwaway folder. |
| `--bench [block count]` | A page of generated blocks (10,000 by default) in memory, nothing saved: `--bench 50000`. For speed checks, in a release build. |
| `--stress` | A big generated workspace in memory, nothing saved: 2,000 pages up to 6 levels deep, pages of 10,000, 20,000 and 50,000 blocks, and a "Stress test" page that explains it. Prints timings. |
| `--stress-databases [row count]` | A generated workspace to measure databases and images, in memory, nothing saved: a database of 10,000 rows by default, inline databases, a page of photos, a gallery with covers. Prints timings. Its own options are [below](#databases-and-images---stress-databases). |
| `--timings` | Prints timings in the terminal: time to the first frame, to open a page, to show a key… |
| `--typing-test` | Types by itself, like a fast typist, then prints how long keys took to handle and to show, and how long saves took. Use it on a throwaway workspace: `--workspace /tmp/try --typing-test`. |
| `--simulate-update` | Opens the workspace as if Atelier had just been updated, changing nothing: the short "Getting your workspace ready…" screen for 3 seconds, then the editor with the "Atelier was updated" card. Ignored in official builds and release candidates. |
| `--simulate-failed-update` | The same, but the short screen ends on the failure screen; "Try again" then succeeds. Ignored in official builds and release candidates. |
| `--simulate-newer-workspace` | Shows the screen of a workspace a newer Atelier updated ("Update Atelier", "Restore the backup from before the update…"), changing nothing: "Restore" opens the workspace as it is. Ignored in official builds and release candidates. |
| `--scroll-test` | Scrolls the open page by itself, then prints how regular the frames were. Pairs with `--bench`. |

Options combine, for example:

```bash
cargo run -- --workspace /tmp/try --insecure-dev-keys
cargo run --release -- --bench 10000 --scroll-test
cargo run --release -- --workspace /tmp/try --insecure-dev-keys --typing-test --timings
```

### Shortcuts: cargo aliases

`.cargo/config.toml` gives the usual runs a short name. `cargo --list`
shows them, and zsh's completion for cargo offers them on `cargo <Tab>`.
Extra words go to the app: `cargo bench-page 50000`.

| Alias | Runs |
|---|---|
| `cargo try` | A throwaway workspace in `/tmp/atelier-try`, key in a plain file |
| `cargo typing-test` | The same workspace, release build, `--typing-test --timings` |
| `cargo bench-page` | `--bench`, release build |
| `cargo stress` | `--stress`, release build |
| `cargo stress-db` | `--stress-databases`, release build |
| `cargo sim-update` | `--simulate-update` |
| `cargo sim-failed-update` | `--simulate-failed-update` |
| `cargo sim-newer` | `--simulate-newer-workspace` |

To turn on zsh's completion for cargo (once per computer):

```bash
mkdir -p ~/.zfunc && rustup completions zsh cargo > ~/.zfunc/_cargo
```

Then, in `~/.zshrc`:

```bash
fpath=(~/.zfunc $fpath); autoload -Uz compinit && compinit
```

### Databases and images: `--stress-databases`

`--stress-databases [row count]` builds four pages; `--open` picks the one
shown at launch. The other options refine them.

| Option | What it does |
|---|---|
| `--open tasks` | *(default)* The big database: every common property type, and four views (table, board by status, gallery, a table that filters and sorts). |
| `--open inline` | A page holding 20 databases of 200 rows, shown in the page as tables, boards and galleries in turn. |
| `--open photos` | A page with a cover and one image block per photo. |
| `--open gallery` | A database of pages shown as a gallery, each page with a photo as its cover. |
| `--layout table\|board\|gallery\|filtered` | Which view of the big database comes first (`table` by default). |
| `--photos <folder>` | The photos to use (JPEG, PNG, GIF, WebP, HEIC; at most 200). Without it, generated pictures stand in for photos. |
| `--gallery-pages <n>` | Pages in the gallery (300 by default); the photos are used again in turn when there are fewer. |
| `--on-disk` | Keeps the workspace in an encrypted database in a temporary folder (emptied at each launch with it), as the app keeps yours: reading an image then costs what it costs for real. Without it, everything stays in memory. |

```bash
cargo run --release -- --stress-databases 50000 --layout board --scroll-test
cargo run --release -- --stress-databases --open inline --scroll-test
cargo run --release -- --stress-databases --on-disk --open photos --photos ~/Pictures/Trip --scroll-test
cargo run --release -- --stress-databases --on-disk --open gallery --gallery-pages 500 --photos ~/Pictures/Trip --scroll-test
```

To see the peak memory too, run the built app through `/usr/bin/time -l`
on macOS (`/usr/bin/time -v` on Linux):

```bash
cargo build --release
/usr/bin/time -l target/release/atelier --stress-databases --open gallery --scroll-test
```

### Prototypes (examples)

Small standalone windows that tried an idea before it went into the app.

```bash
cargo run --release --example motion                  # animations (springs), with the mouse
cargo run --release --example motion -- --autoplay    # plays every animation in a loop
cargo run --release --example whiteboard              # infinite canvas: draw, pan, pinch
cargo run --release --example fonts                   # compares the bundled fonts
```

The whiteboard takes these options:

| Option | What it does |
|---|---|
| `--strokes <n>` | Fills the board with `n` random scribbles (10,000 without a number). |
| `--zoom <z>` | Starts at that zoom (`0.04` shows every scribble). |
| `--pan-test` | Moves and zooms by itself, then prints how regular the frames were. |

```bash
cargo run --release --example whiteboard -- --strokes 20000 --pan-test
```

### Signed builds on macOS: `scripts/run.sh`

`cargo build` gives the app a new signature at every rebuild, and the macOS
Keychain then asks for the Mac's password again. `scripts/run.sh` builds,
signs with a local certificate, and runs: one "Always Allow" is enough.
Once per Mac, create a code-signing certificate in Keychain Access
(Certificate Assistant › Create a Certificate, type "Code Signing") and put
its name in `~/.zshrc`:

```bash
export ATELIER_SIGNING_IDENTITY="<the certificate's name>"
```

Then use it like `cargo run`, with the same options (`--release` first):

```bash
scripts/run.sh --release --workspace /tmp/try
```

On Linux it runs the app without signing.

## Your workspace

Without `--workspace`, the app uses the first workspace of its data folder:

| System | Official build (a release) or local release candidate | Development build (`cargo run`, `scripts/run.sh`, tests) |
|---|---|---|
| macOS | `~/Library/Application Support/Atelier/workspaces/<id>/` | `~/Library/Application Support/Atelier Dev/workspaces/<id>/` |
| Linux | `$XDG_DATA_HOME/atelier/workspaces/<id>/`, usually `~/.local/share/atelier/workspaces/<id>/` | the same, in `atelier-dev` |

Only the release workflow makes official builds (it sets
`ATELIER_OFFICIAL_BUILD` at compile time), and only
`scripts/install-candidate.sh` makes release candidates (it sets
`ATELIER_CANDIDATE_VERSION`), so nothing else built from this folder
touches the notes of the installed app (`src/build_kind.rs`, ADRs 0039
and 0043). A release candidate **is** the installed app: it uses your
real workspace, and if it changes a saved format, its first launch
updates the workspace (after a backup), so the previous official app can
then only read it or offer to update. To try a development build on real
notes, copy the workspace folder and open the copy with `--workspace`;
the key is found in the keychain, which both share.

A workspace folder holds `workspace.db` (the pages, encrypted with
SQLCipher), `keys` (the workspace key, locked by the recovery phrase) and
`workspace.lock` (only one app opens it at a time). The key itself stays in
the system keychain (macOS Keychain, or the Secret Service on Linux), under the service "Atelier", entry `workspace-<id>`. Copying the
folder to another computer works: the app asks for the recovery phrase
there.

**Backups** go next to the workspaces, in `backups/<id>/` of the same
data folder (daily, kept 7 days, 4 weeks and 6 months; "Back up now" and
restoring are in Settings). **The log** is
`~/Library/Logs/Atelier/atelier.log` on macOS,
`~/.local/state/atelier/atelier.log` on Linux (`Atelier Dev` and
`atelier-dev` for a build that isn't official): it never holds the
content of pages.

**Starting over** (a workspace from an older prototype can't be opened, see
ADR 0009): move the folder away rather than deleting it, and the next launch
creates a new workspace.

```bash
mv ~/Library/Application\ Support/Atelier/workspaces/<id> ~/Desktop/atelier-old-workspace
```

## Checks

```bash
scripts/check.sh    # formatting, lints (warnings are errors), every test: before every commit
cargo test          # the tests only, UI tests included
cargo test gallery  # only the tests whose name holds "gallery"
```

Some tests are too slow for every run and only run on demand
(`--ignored`):

| Test | What it does |
|---|---|
| `a_gallery_of_real_photos_fills_hundreds_of_pages` | Builds a gallery of hundreds of pages with the photos of the folder in `ATELIER_PHOTOS` as covers. |

```bash
ATELIER_PHOTOS=~/Pictures/Trip cargo test --release -- --ignored gallery_of_real_photos
```

## Other scripts

| Script | What it does |
|---|---|
| `scripts/bundle-macos.sh [label]` | Builds `Atelier.app`, signed, inside a `.dmg`, in `target/bundle/`. Signed with `ATELIER_SIGNING_IDENTITY` when set, ad hoc otherwise. |
| `scripts/bundle-linux.sh [label]` | Builds an AppImage in `target/bundle/` (needs `appimagetool`). |
| `scripts/release.sh [--dry-run] [--clean] <version>` | Cuts an official release, a plain `X.Y.Z` equal to `Cargo.toml`'s version: checks the three repositories, merges `proto` into `main`, tags `v<version>` and pushes; the tag starts the GitHub workflow that publishes the DMG, the AppImage and the update feed. `--dry-run` checks everything and changes nothing. It stops if `release-notes/<version>.md` is missing or still a draft. |
| `python3 scripts/release-notes.py draft\|check <version>` | Drafts the release notes of a version from the commits of the core and the app since the last release (`feat`, `fix`, `perf`, `style`), into `release-notes/<version>.md`, to rewrite for users; `check` checks them as `release.sh` does. The GitHub Release and the website's release notes page show them (ADR 0050). |
| `scripts/check-release.sh [branch]` | Says everything a release branch (`release/X.Y.Z`) still misses: its version in `Cargo.toml`, a `core-version` of the same `X.Y`, its release notes, its commits back in `proto`. GitHub runs it at each push on such a branch, with `scripts/check.sh` (ADR 0111). |
| `scripts/release-core.sh find\|released …` | Used by GitHub's checks: finds the core named by `core-version`, and says whether it is released as it was tested. |
| `scripts/install-candidate.sh [--dry-run] <X.Y.Z-rc.N> [--app <Atelier.app> \| --appimage <file>]` | Builds a release candidate from committed code (`Cargo.toml` must say `X.Y.Z`), signs it ad hoc like the release workflow, and installs it in place of `/Applications/Atelier.app` (or the given app or AppImage), the old one going to the Bin. Nothing is tagged or published; the candidate updates itself to the official `X.Y.Z` when it comes out (ADR 0043). The first launch asks once for the Mac's password: "Always Allow". |
| `scripts/generate_icon_keywords.py <downloads folder>` | Rebuilds the search keywords of the icon picker (`assets/search/*.tsv`) from downloaded emoji and icon data (see the script's header). |

Both bundle scripts take the app's icon from `assets/app-icon/icon-1024.png`
(see [its README](assets/app-icon/README.md)).

## Branches

- `proto`: day-to-day work during prototyping.
- `main`: releases only, tagged `vX.Y.Z`.
