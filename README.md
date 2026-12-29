<h1 align="center">
  <img src="assets/icon/icon.png" alt="MikroTik RIF Viewer" width="128" height="128"><br>
  MikroTik RIF Viewer
</h1>

<p align="center">
  A desktop viewer for MikroTik RouterOS support captures (<code>supout.rif</code>).
</p>

<p align="center">
  <a href="https://github.com/balakar94/mikrotik-rif/actions/workflows/ci.yml"><img src="https://github.com/balakar94/mikrotik-rif/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
</p>

A RouterOS support capture is a single text file that packs dozens of
diagnostic parts — the running configuration, interface and routing tables,
logs, and the output of many `/export` and diagnostic commands. It is what a
technician generates when something is wrong, and reading it normally means
scrolling through one enormous blob of text.

This viewer opens the file, indexes every part without unpacking all of it, and
presents them as a searchable module list beside the decoded text. It runs
entirely in the process: there is no backend, no upload step, and no network
traffic other than the opt-out update check described below.

- **Product name:** MikroTik RIF Viewer
- **Package / binary:** `mikrotik-rif`
- **Stack:** Rust (edition 2024) · [eframe/egui](https://github.com/emilk/egui) 0.38
- **License:** [MIT](LICENSE)

## Highlights

- **Indexes first, decodes on demand.** Opening a capture transcodes each part
  body once into a single buffer and records where its compressed payload
  starts, so there is no second copy of every payload to hold. A part is
  inflated only when you select it, so peak memory tracks the open module rather
  than the whole file.
- **Responsive on huge captures.** Reading, indexing and decompression run on a
  background worker thread, and the module list and text view are virtualized,
  so a module with hundreds of thousands of lines still scrolls smoothly.
  In-flight indexing and expansion can be cancelled cooperatively, so a new
  choice does not wait for the old one to finish. The name filter takes an
  ASCII fast path, and long scans check for cancellation every 1 MiB.
- **Honest about damage.** A part that cannot be indexed is still listed and
  marked, instead of being silently dropped. Structural problems in the
  container itself are surfaced in a dismissible notes banner rather than
  swallowed.
- **Everything stays on the machine.** The parser is UI-agnostic and touches no
  files: capture content is read from the path you open, never uploaded, and the
  CLI writes only where you ask it to. The app itself keeps a little local state
  (preferences, window geometry and the last update check), may append a panic
  log in the system temporary directory, and saves installers to disk when you
  accept an update ([`PRIVACY.md`](PRIVACY.md)). The panic log is private to the
  user and never writes through a pre-existing symlink (the mid-open swap is
  re-checked by device and inode on Unix only).
- **Follows your system, remembers your choice.** Light/dark theme and
  interface language are detected from the OS and can be changed at any time in
  the Settings screen, where the choice is remembered across runs.
- **Updates on your terms.** On every launch, while it is enabled, the app asks
  the GitHub releases API whether a newer version exists (opt out in Settings).
  Settings shows the running version and a short build hash, offers the
  matching download (or opens the release page when no asset matches the
  platform), verifies the installer against the release's `SHA256SUMS.txt`, and
  always leaves the final install step to you — macOS only downloads the `.dmg`.
  **Skip this version** keeps the automatic check quiet until you run a manual
  check from Settings.

## Install

Pre-built packages are attached to every tagged release. They all share one
name, `mikrotik-rif_<version>_<arch>.<ext>`, where `<arch>` is `amd64` (64-bit
Intel/AMD) or `arm64`:

| OS | Architectures | Package | First launch |
| --- | --- | --- | --- |
| **Windows** | `amd64`, `arm64` | `-setup.exe` installer (NSIS) | Unsigned: SmartScreen may warn — **More info → Run anyway**. |
| **macOS** | Apple Silicon (`arm64`), Intel (`amd64`) | `.dmg` (`_arm64` / `_amd64`) | Unsigned: Gatekeeper blocks it — right-click the app → **Open**, or run `xattr -dr com.apple.quarantine "/Applications/MikroTik RIF Viewer.app"`. |
| **Debian / Ubuntu** | `amd64`, `arm64` | `.deb` | Installs a menu entry, an icon and the `.rif` file-type association. |
| **Fedora / RHEL** | `amd64`, `arm64` | `.rpm` | Same as `.deb`. |
| **Any Linux** | `amd64`, `arm64` | portable `.AppImage` | `chmod +x` and run it; no installation. |

The Windows, macOS and Linux packages register the `.rif` extension, so
double-clicking a capture opens it straight in the viewer (the path arrives as
`argv[1]`); the portable `.AppImage` relies on the host to integrate its
bundled MIME definition.

```sh
# Debian / Ubuntu
sudo apt install ./mikrotik-rif_<version>_amd64.deb

# Fedora / RHEL
sudo dnf install ./mikrotik-rif_<version>_amd64.rpm

# AppImage (any Linux distribution)
chmod +x mikrotik-rif_<version>_amd64.AppImage && ./mikrotik-rif_<version>_amd64.AppImage
```

Swap `amd64` for `arm64` on 64-bit ARM machines; Intel Macs get the `amd64`
`.dmg`. Every download is listed in `SHA256SUMS.txt`, so you can check it with
`sha256sum -c SHA256SUMS.txt`.

The Linux artifacts are built on Ubuntu 24.04, so they require **glibc 2.39 or
newer** — Ubuntu 24.04+, Debian 13+, Fedora 40+ and RHEL 10+ work. Debian 12,
Ubuntu 22.04 and RHEL 9 are below that floor: build from source, or use an
AppImage built against an older glibc (none of the current releases are).

These builds are intentionally not code-signed. Removing the first-launch
warnings needs paid Apple and Windows certificates. On macOS it also needs notarization
through Apple's notary service plus a hardened-runtime and entitlements review,
which CI secrets alone cannot provide; both remain [`ROADMAP.md`](ROADMAP.md)
items.

## Using the app

The interface moves through four stages:

1. **Welcome.** The product name, a small diagram of the workflow (router →
   capture → technician) and a single **Start** action.
2. **Home.** Drag a `supout.rif` anywhere onto the window, or click the drop
   target to pick one.
3. **Opening.** While the capture is read and indexed, a page stack fans open
   under a magnifying glass. The animation tracks the real byte-read progress,
   then fades into the workspace over 0.35 s on a repaint driver.
4. **Workspace.** A **Modules** rail on the left with a name filter, and the
   decoded output of the selected module on the right.

In the workspace:

- The open capture is a chip in the top bar: click it (or `Cmd/Ctrl+O`) to open
  another file, so the action sits next to the file name it acts on. The chip
  and the icon buttons expose accessible names and roles.
- The **gear** on the right opens **Settings** (see below).
- The rail can be collapsed from the panel button in the top bar, giving the
  text the full width.
- Modules that share a label are disambiguated as `· copy 2`, `· copy 3`, and
  unreadable modules are listed in the alert colour.
- **Structural notes.** When the scanner notices marker damage while indexing,
  a dismissible banner appears above the text; it names how many oddities were
  found and can list up to 50 of them, each as a kind and a byte offset. It
  stays dismissed until another capture is opened.
- **Global module search.** The magnifier in the rail header opens a search
  across every readable module: the scan expands modules one at a time on the
  worker, reports progress while it runs, marks the matching modules in the
  list, and can be cancelled at any point.
- Revisiting a module opened earlier in the session is instant: expanded text
  and its line index are cached (bounded to 8 modules or 64 MiB) instead of
  being inflated again.
- **Line numbers** toggles the gutter.
- The **magnifier** on the reading surface opens in-module search; matches are
  highlighted and counted, with previous/next navigation. Enter jumps to the
  next match, Shift+Enter to the previous one, and Esc closes the bar.
- **Copy** puts the open module on the clipboard; **Save as…** writes it to a
  text file.

Keyboard shortcuts (Command on macOS, Control elsewhere):

| Shortcut | Action |
| --- | --- |
| `Cmd/Ctrl+O` | Open a capture |
| `Cmd/Ctrl+S` | Save the open module as… |
| `Cmd/Ctrl+F` | Search in the open module |
| `Cmd/Ctrl+,` | Open Settings |
| `Esc` | Close the search bar or Settings |

## Headless CLI

The same binary is also a headless reader for scripted use. A bare path or no
arguments still starts the desktop viewer; a recognised command runs without
opening a window.

```sh
mikrotik-rif --help                          # usage
mikrotik-rif --version                       # version and exit (also -V)
mikrotik-rif --list supout.rif               # ordinal, label, compressed bytes, status
mikrotik-rif --list --json supout.rif        # { "schema": 1, "parts": [...] } for scripts
mikrotik-rif --extract supout.rif --module firewall --stdout
mikrotik-rif --extract supout.rif --all --out parts/
```

`--extract` selects either the first part whose label matches `--module` exactly
or, with `--all`, every readable part. Module labels are the short section names
used inside a capture (`firewall`, `export`, `interface`, …), not RouterOS menu
paths; run `--list` (or `--list --json`, whose `label` field is the exact label
with unsafe display characters JSON-escaped) to see the labels in a given file. Output goes to
`<dir>/<sanitised-label>.txt` with `--out`, to standard output with `--stdout`,
or by default to a `<capture-stem>.parts/` directory beside the capture. `--all`
disambiguates colliding labels with a numeric suffix instead of overwriting. A
leading `--` treats the next argument as a path even if it starts with `-`. Exit
codes are `0` for success, `1` for an operational failure (missing file,
unreadable module) and `2` for a malformed command line. Captures larger than
512 MiB are rejected up-front with `file too large (>512 MiB)`.

A capture body is untrusted input. When `--stdout` writes to a live terminal,
control characters and bidi or zero-width format characters other than tab, CR
and LF are replaced with `?`, so a hostile module cannot emit ANSI/OSC
sequences (clipboard writes, fake prompts, screen clears) or spoof displayed
text. Redirecting or piping keeps the bytes exact; pass `--force-raw` to keep
them exact on a terminal too.

On Windows, release builds are GUI-subsystem executables (so double-clicking
does not open a console window). If a console does not attach their standard
output, redirect it to a file (`mikrotik-rif --list supout.rif > listing.txt`)
or use a development build.

## Settings

The gear in the top bar (and on the welcome and home screens), or
`Cmd/Ctrl+,`, opens a modal with three tabs:

- **General** — theme (follow the system, light or dark) and interface language,
  both remembered across runs.
- **Updates** — the running version and a short build hash (SHA-256 of the
  compilation commit; the commit itself is in the tooltip), the automatic-check
  toggle and a manual **Check for updates**. The automatic check runs on every
  launch while enabled and reuses the previous response's trimmed ETag, so an
  unchanged release answers `304` instead of consuming the GitHub API quota;
  skipping a version keeps it quiet, and a manual check always surfaces it
  again. The tab also shows when the last check ran and avoids per-frame
  clones while polling. When a newer release exists it shows its
  notes and one action: **Download and install** on Windows and Linux,
  **Download the .dmg** on macOS. A download is SHA-256-verified against the
  release's `SHA256SUMS.txt` before anything is handed to the operating system
  (and against its optional minisign signature when the build embeds a signing
  key), and a dot on the gear marks an update found by the automatic check.
- **About** — version, copyright, the MIT licence, a link to the GitHub
  repository and third-party credits (egui/eframe and the bundled fonts).

## Requirements

- Rust 1.101.0 or newer (edition 2024) to build.
- A Vulkan/Metal/DX12-capable GPU for the default eframe `wgpu` renderer.
- No runtime dependencies beyond the bundled fonts. On Linux, a desktop with
  X11 or Wayland plus glibc 2.39 or newer (see [Install](#install)).

## Build from source

```sh
cargo run                  # launch the app
cargo run -- supout.rif    # open a capture straight away
cargo build --release      # optimized binary in target/release/mikrotik-rif
```

Quality gates, the same ones CI runs:

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo test --doc
```

Beyond the gates, the parser has a `cargo-fuzz` harness and a Criterion bench
suite; both need no extra setup to read:

```sh
cargo bench --bench parser    # indexing, expansion and cache benchmarks
cargo +nightly fuzz run parse_capture   # needs a nightly toolchain; see fuzz/README.md
```

The fuzz campaign is scheduled and non-blocking (findings are surfaced as a
failed job plus an uploaded crash artifact, never as a gate on a pull request).
The normal CI path only replays the committed seed corpus and checks that it
matches `gen_corpus.py`; the scheduled campaign explores new inputs. See
[`fuzz/README.md`](fuzz/README.md) and [`benches/README.md`](benches/README.md)
for the details.

The icon assets can be regenerated with `python3 tools/make_icon.py` (needs
Pillow; uses `iconutil` on macOS).

## Capture format

A capture is a text container. Each part is delimited by
`--BEGIN ROUTEROS SUPOUT SECTION` and `--END ROUTEROS SUPOUT SECTION` lines. The
body between them uses a base64-family alphabet (`A–Z a–z 0–9 + / =`) with an
unusual packing: each group of four symbols is read as a little-endian base-64
number and emitted least-significant byte first. The decoded bytes are a
NUL-terminated part label followed by a zlib stream.

The reader transcodes each part body once to recover its label and keeps the
payload compressed, then inflates a single part on demand, under configurable
budgets:

| Limit | Default |
| --- | --- |
| Parts per capture | 100 000 |
| Part label | 4 KiB |
| Raw part body | 128 MiB |
| Decompressed part | 256 MiB |
| Transcoded payloads (all parts) | 512 MiB |
| Container line length | 128 MiB |

The CLI additionally rejects files larger than 512 MiB up-front. No real
capture is committed to this repository: captures can carry sensitive
router configuration, so the tests build synthetic captures in memory.

## Localization

The interface language follows the system locale and falls back to English, and
can be switched at runtime from Settings. Translations are plain
[Fluent](https://projectfluent.org/) files under `locales/<tag>/mikrotik-rif.ftl`:
the build script discovers them and embeds them at compile time, with no
registry to update by hand, and a test asserts that every locale defines exactly
the same identifiers as the base file. Set `MIKROTIK_RIF_LANG` to force a locale
for one run:

```sh
MIKROTIK_RIF_LANG=de cargo run -- supout.rif
```

## Layout

```
Cargo.toml
app.rc               Windows icon resource compiled into the .exe
LICENSE
PRIVACY.md           what stays local and the single network request
SECURITY.md          vulnerability reporting and threat model
THIRD-PARTY-NOTICES.md  dependency licence texts, shipped inside every package
about.toml           cargo-about policy for the third-party notices
about.hbs            template used to render THIRD-PARTY-NOTICES.md
.github/workflows/   CI, the release pipeline, packaging smoke, scheduled fuzz and advisories
docs/RELEASE.md      release engineering and verified prerequisites
src/
  lib.rs             library root: exposes the parser, starts the app or dispatches the CLI
  main.rs            thin binary wrapper around mikrotik_rif::run
  cli.rs             headless --list / --extract reader
  build_info.rs      version, git commit and the short build hash
  app.rs             application shell, stages and orchestration
  app/workspace.rs   module rail, text view, in-module search and the notes banner
  app/update_ui.rs   updater state machines and hand-off
  app/settings.rs    settings modal: shell, theme and language
  app/settings/      updates.rs and about.rs tabs
  splash.rs          welcome, home and the opening animation
  theme.rs           light/dark palettes, background gradient, fonts
  icons.rs           vector icons drawn with the painter
  i18n.rs            Fluent loading, OS detection, fallback chain
  panic.rs           last-resort panic log and dialog
  update.rs          updater's public surface, version and asset rules
  update/net.rs      HTTP transport, release fetch and installer download
  update/handoff.rs  installer hand-off and AppImage self-replace
  update/tests.rs    updater tests (fake transport, no network)
  worker.rs          background reading, indexing and decoding, with cancellation
  parser/            capture format reader (codec, scanner, deflate, capture, limits, error)
tests/               parser integration, property and cancellation tests
fuzz/                cargo-fuzz harness, seed corpus and generator (see fuzz/README.md)
benches/             Criterion parser benchmarks (see benches/README.md)
locales/<tag>/mikrotik-rif.ftl
assets/fonts/        bundled Inter, JetBrains Mono and Noto Sans SC (OFL)
assets/fonts/egui/   licence texts for egui's embedded default fonts
assets/icon/         application icon (PNG / ICNS / ICO / GitHub mark)
assets/linux/        freedesktop entry, MIME definition and 512 px icon
assets/macos/        disk image background
tools/make_icon.py   regenerates the icon assets
dist/                generated installers (git-ignored)
```

## Fonts

The interface bundles three fonts, all under the
[SIL Open Font License](https://openfontlicense.org/):

- [Inter](https://rsms.me/inter/) for the interface,
- [JetBrains Mono](https://www.jetbrains.com/lp/mono/) for capture text,
- [Noto Sans SC](https://fonts.google.com/noto/specimen/Noto+Sans+SC) as the CJK
  fallback, so Chinese (and any CJK content inside a capture) renders without
  relying on system fonts.

egui does not use system fonts, so every glyph the interface can show has to be
bundled. Inter covers Latin and Cyrillic; anything else falls through to Noto.
Each bundled font keeps its OFL text next to it in the source tree
(`assets/fonts/OFL-Inter.txt`, `OFL-JetBrainsMono.txt`, `OFL-NotoSansSC.txt`),
and the Linux packages install all three under
`/usr/share/licenses/mikrotik-rif/`.

Because the fonts are embedded, the release binary is around 19 MB, most of it
the CJK font.

## Privacy and security

[`PRIVACY.md`](PRIVACY.md) lists exactly what is stored locally and describes
the single network request the app makes. To report a vulnerability, use
GitHub's private Security Advisories as described in
[`SECURITY.md`](SECURITY.md); please do not open a public issue for a security
problem.

## Roadmap

What is intentionally not done yet — including the minisign release-signing path
(code implemented, off by default, not operational until a key pair is
configured) and OS code signing — lives in [`ROADMAP.md`](ROADMAP.md).

## License

Released under the [MIT License](LICENSE). You are free to use, modify and
redistribute it, provided the copyright notice and permission notice are kept.

The binary also embeds third-party code and fonts. Their copyright notices and
licence texts are collected in
[`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md) and installed with every
package (regenerate with `cargo about generate about.hbs --output-file
THIRD-PARTY-NOTICES.md`; CI fails if the file drifts from `Cargo.lock`).

## Trademarks

This is an independent tool and is **not affiliated with, endorsed by or
sponsored by MikroTik**. "MikroTik" and "RouterOS" are trademarks of their
respective owner and are used here only to describe interoperability. The
router glyph in the application icon and on the welcome screen is a generic
access-point drawing, not the MikroTik logo.

The GitHub mark in the About tab is GitHub's official logo, unmodified and used
only as a link to this project's repository; the project is not affiliated with
or endorsed by GitHub.
