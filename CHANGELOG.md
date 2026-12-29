# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versioning
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.2.1] - 2026-12-29

### Fixed

- Release: the Linux x64 AppImage packaging failed because `cargo-packager`
  0.11.8 writes `AppRun-*` with mode `0764` and the current `appimagetool`
  requires at least `0755`. The build now pre-seeds the packager cache with a
  `0755` AppRun. The `v1.2.0` tag build failed before creating a release, so
  `v1.2.1` is the first published 1.2 release.

## [1.2.0] - 2026-12-29

### Security

- Dependencies: `serde_json` 1.0.154 → 1.0.157 (RUSTSEC-2026-0649,
  RUSTSEC-2026-0650 and RUSTSEC-2026-0659), `zbus`/`zbus_macros` 5.19.0 →
  5.19.1 (RUSTSEC-2026-0724), `serde`/`serde_core`/`serde_derive` 1.0.229 →
  1.0.230, `pin-project-lite` 0.2.17 → 0.2.19, `owned_ttf_parser` 0.25.1 →
  0.25.3 and `ab_glyph` 0.2.32 → 0.2.33. The update also drops the duplicate
  `windows-sys` 0.60.2/`windows-targets` 0.53.5 tree. `cargo deny check
  advisories licenses sources` is clean, and `THIRD-PARTY-NOTICES.md` was
  regenerated.
- CLI: `--stdout` sanitisation on a live terminal now replaces bidi and
  zero-width format characters with `?` as well as C0/C1 controls, reusing
  the same classification as label/file-name escaping so a hostile module
  cannot visually spoof text.

### Changed

- Dependencies: `eframe`/`egui` 0.37.0 → 0.38.1 and `rfd` 0.17.2 → 0.18.0;
  `ureq` 3.5.0 → 3.6.1 with `rustls` 0.23.49 pinned to the pure-Rust `ring`
  provider (no `aws-lc-rs` CMake/NASM build dependency). Third-party notices
  regenerated.
- Toolchain: pinned Rust **1.101.0** in `rust-toolchain.toml`, `Cargo.toml`
  (`rust-version`), every CI/release/advisory job and matching workflow
  comments. The fuzz campaign pins `nightly-2026-12-28` for reproducibility.
- CLI: `--list --json` now preserves the exact capture label (so scripts can
  feed it back to `--extract --module`) while escaping unsafe display
  characters as JSON `\uXXXX`; the TSV listing and `--stdout` headers keep
  their neutralised `escape_label` form.
- Viewer: in-module find scans now run on a dedicated cancellable background
  thread instead of walking the whole module on the interface thread on every
  keystroke; stale results are discarded by request sequence, and the find bar
  shows a localized “Searching…” state while a scan is pending.
- Settings: redesigned the modal with a wider sidebar-and-content layout and
  grouped cards. General uses a segmented theme picker and a full-width
  language selector; About groups identity, links and credits. Updates now
  has a dedicated version/status card with a divider-separated status area,
  consistent primary/secondary actions, a footer with last-checked and
  check/retry controls, a visual automatic-updates switch and a “What's new”
  card whose changelog opens in a centred modal instead of a floating window.
  A 304 response with nothing pending now returns to “You are up to date”
  instead of blanking the status area.
- CI: added the weekly `.github/workflows/advisories.yml` run of `cargo deny
  check advisories licenses sources`, with a failure notification that opens
  or comments on one tracking issue; the packaging workflow now runs a
  three-OS `verify` matrix (Linux, macOS, Windows) with formatting, clippy,
  tests and doctests before building any installer; fuzz corpus drift checking
  detects untracked seeds and the generator removes stale ones.
- Docs: corrected stale workflow, permission, DMG-background, signing and
  roadmap-status descriptions; added explicit fuzz replay commands and removed
  unused roadmap status words.

### Fixed

- Parser: the scanner bounds each line read to the valid line envelope (plus
  CRLF) instead of scanning the rest of an oversized line before reporting
  `LineTooLong`, and checks cancellation at every 1 MiB checkpoint inside a
  single long line.
- Updater: a failed handoff restores the verified installer and surfaces the
  error so the user can retry without re-downloading; a `Location` that is
  only a query or fragment now resolves against the current path instead of
  inventing a path segment.
- Tests: the GUI fallback test uses a deterministic test-only entry seam
  instead of a wall-clock liveness probe.

## [1.1.0] - 2026-11-24

### Security

- Dependencies: `rustix` 1.1.4 → 1.1.6 (RUSTSEC-2026-0486, unsound
  zero-length xattr buffer), `url` 2.5.8 → 2.5.9 (RUSTSEC-2026-0592, stack
  overflow in `Url::origin()` on nested `blob:` URLs) and `async-executor`
  1.14.0 → 1.14.1 (yanked release). `cargo deny check advisories licenses
  sources` is clean, and `THIRD-PARTY-NOTICES.md` was regenerated.
- Parser: part labels are capped at a new `MAX_LABEL_BYTES` (4 KiB). A
  malicious capture could previously declare multi-megabyte labels that were
  retained and cloned into the index, the duplicate map and the viewer's filter
  mirror — enough to turn a 512 MiB file into gigabytes of RSS and make every
  filter keystroke walk them. Oversized labels now flag that part as unreadable
  and leave the rest of the capture usable. Labels are stored once behind an
  `Arc<str>`, and the viewer no longer keeps a second `Vec<String>` copy.
- CLI: `--stdout` now replaces C0/C1 control characters other than tab, CR and
  LF with `?` when writing to a live terminal, so a hostile module cannot emit
  ANSI/OSC sequences (clipboard writes, fake prompts, screen clears). Pipes and
  redirections stay byte-exact; `--force-raw` opts out on a terminal.
- CLI: sanitised file names are capped on both characters (64) and UTF-8 bytes
  (120), so a label made of four-byte characters can no longer exceed common
  filesystem component limits and abort `--extract --all` midway. Bidi and
  zero-width format characters are neutralised in file names and terminal
  labels.
- Panic log: on Unix, an oversized existing log is shortened with `set_len`
  only after the opened handle's device/inode matches the inspected entry.
  Previously the reopen used `truncate` before the identity check, so a link
  swapped in during that window could have truncated its target.
- Parser: `Debug` for `Part`, `PartText` and `PartCache` no longer prints the
  decoded payload, so a debug print cannot dump capture text or credentials.

### Added

- CLI: `--version` / `-V`, and `--list --json` with a versioned
  `{ "schema": 1, "parts": [...] }` document. Each part carries `index` (its
  position, unlike the TSV's duplicate ordinal), `label`, `ordinal`,
  `compressed_bytes`, `readable` and `fault`.
- Viewer: a global-search hit now remembers its first matching line; selecting
  the hit jumps there and seeds the in-module highlight instead of requiring a
  second search. Empty modules and dot-prefixed RouterOS internals are labelled,
  each module remembers its scroll position, and the module filter is cleared
  when a new capture is opened.
- Parser: `Capture::notes_total()` reports every structural oddity seen,
  including those beyond the retained-notes cap, so the banner no longer reports
  a flood as exactly 1000. `Capture::filter_indices()` filters without a label
  mirror, and `line_of_offset` maps a match offset to its row.
- Distribution: Intel macOS (`macos-15-intel`) builds an `_amd64.dmg`, and the
  updater selects the DMG by architecture marker instead of assuming a single
  Apple Silicon image.
- `PRIVACY.md` documents the only network request and all local state;
  `SECURITY.md` documents private vulnerability reporting and the threat model.
  The Updates tab states what the automatic check sends.

### Changed

- Release: builds run under one `concurrency` group, the tag must be an ancestor
  of `main`, and a release is created as a draft, verified against
  `SHA256SUMS.txt`, then promoted with `--latest`.
- CI: the MSRV gate now checks `--all-targets`; `cargo-deny` also enforces
  `[sources]` (crates.io only); `cargo-semver-checks` gates the published 1.x
  library surface against the `v1.0.0` tag. The RPM package declares its SPDX
  licence expression.
- Toolchain: pinned Rust **1.100.0** in `rust-toolchain.toml`, `Cargo.toml`
  (`rust-version`) and every CI/release job, so local builds, the 3-OS matrix,
  the MSRV/formatting gate, packaging and fuzz tooling use one version.
- Docs: the Linux glibc 2.39 floor (Ubuntu 24.04+, Debian 13+, Fedora 40+,
  RHEL 10+) is stated explicitly; the false "writes nothing to disk" claim and
  the "notarization via CI secrets" claim were corrected; build-provenance
  attestations are marked done in the roadmap.

## [1.0.0] - 2026-10-19

### Security

- Updater: `rustls` 0.23.45 → 0.23.46, closing four RustSec advisories on the
  TLS stack behind the opt-in update check — RUSTSEC-2026-0346 (`Debug` on
  client session values exposed TLS secrets), RUSTSEC-2026-0347 (buffered
  application data sent after ECH rejection), RUSTSEC-2026-0348 (Brotli
  certificate decompression could allocate 1 GiB before authentication) and
  RUSTSEC-2026-0349 (unauthenticated ServerHello could downgrade later
  connections to classical key exchange).
- `deny.toml`: record RUSTSEC-2026-0370/0371/0372 (`zvariant` and
  `zvariant_derive` 5.x, `zbus_names` 4.x; all unmaintained) with explicit
  follow-up reasons.
  All three carry `patched = []` — no release can satisfy them — and the only
  way out is a future `accesskit_unix`/egui release that moves off zbus 5
  (0.24 still requires `zbus ^5.19`). They are Linux-only (AT-SPI
  accessibility) but stay visible as ignored rather than hidden.
- Panic log: the file is now created exclusively (`O_CREAT|O_EXCL`, mode
  `0600`) and an existing path is only opened after confirming it is not a
  symlink; the opened handle is compared against the inspected inode, so a
  link planted in the shared temporary directory can no longer redirect
  panic text (or a chmod/truncate) into another file.
- Viewer: replace the unbounded line-start vector with a checkpointed
  `LineIndex` that keeps one offset per 1024 lines and scans forward on
  demand. A part made only of newlines expands to as much as 256 MiB but
  compresses to a few hundred KiB; the old index allocated 8 bytes per line
  (up to ~2 GiB) on the UI thread, an infallible allocation failure that
  aborts the process before the panic hook can run. The index is built lazily
  (the global search no longer indexes every module it scans) and its
  footprint is counted in the view-cache byte budget.
- CLI: `--extract` now enforces a 1 GiB aggregate cap on expanded output
  (`MAX_EXTRACT_BYTES`), so `--all` over a 512 MiB capture of highly
  compressible modules can no longer write hundreds of GiB to
  `--out`/`--stdout`. The cap fails closed: the first part that would cross
  it is refused with an operational error (exit 1) before its output file is
  created, while output already written stays in place.
- CLI: `--extract --out` also caps the number of files one run may create
  (`MAX_EXTRACT_FILES`, 10 000). The byte budget could not bound inode/block
  usage: a crafted capture of 100 000 empty modules expands to about zero
  bytes and still writes 100 000 files. The count is checked before the
  destination is touched, so a refused run writes nothing and leaves no
  partial directory behind; `--stdout` creates no files and is exempt.
- Release: generate the CycloneDX SBOM in a dedicated `contents: read` job
  and hand it to the publishing job as an artifact. `cargo install` compiles
  and runs a third-party build script, so it no longer executes in the job
  that holds the write token, the OIDC grant and `MINISIGN_SECRET_KEY`.
- Updater (Linux AppImage): the staging path `<AppImage>.update` is
  predictable, so `install_appimage_file` no longer copies through an
  existing entry. It unlinks it first (removing a symlink instead of
  following it), creates the staging file with `create_new`, copies into the
  open handle and applies `0o755` to that handle before the rename. A local
  user who could write to the AppImage directory could otherwise pre-plant a
  symlink so the next in-app update overwrote and chmodded an arbitrary
  user-writable file (e.g. `~/.bashrc`) and left the launcher pointing at it.
  Covered by `appimage_install_does_not_follow_a_planted_staging_symlink` and
  `appimage_install_refuses_a_staging_directory` on Linux.

### Fixed

- Updates tab: strip inline markdown links with the nearest preceding `[`
  before each `](`, instead of abandoning the scan at the first stray bracket.
  A line like `a [stray and [a link](url)` now renders its link as text
  instead of leaving the raw markdown in place.
- CLI: `unique_stem` counts collisions with a `u64` instead of a saturating
  `u32`, so a pathological destination can no longer pin the counter at
  `4294967295` and regenerate the same candidate forever.
- CI: pin `dtolnay/rust-toolchain` to a `master` commit instead of the
  `stable` branch. dtolnay force-rewrites `stable` on every Rust release, so
  the pinned commit stops being reachable from any ref and zizmor's
  `impostor-commit` audit failed every run — the second occurrence after
  3e5fd9e. `toolchain:` is now passed explicitly at each call site, since
  `master`'s `action.yml` marks that input required.
- CI: correct the MSRV job comment, which claimed the `test` matrix covers
  newer toolchains; `rust-toolchain.toml` pins channel 1.95 for local
  development, and the matrix now overrides it with `RUSTUP_TOOLCHAIN:
  stable`.
- CI: correct the fuzz workflow comment claiming the toolchain action exports
  `RUSTUP_TOOLCHAIN`; it only runs `rustup default`, which
  `rust-toolchain.toml` overrides, so the steps use `cargo +nightly`.
- Worker: `Event::Expanded` carries the cache's `Arc<PartText>` instead of
  `Arc::unwrap_or_clone`, so a cache hit no longer deep-copies a payload that
  can reach `CaptureLimits::max_part_bytes` (256 MiB by default).
- File names: Windows-reserved stems are matched after stripping trailing dots
  and spaces, so `CON .txt` and `COM1. .log` no longer pass as ordinary names.
- CLI: `--list`/`--extract` refuse a path that is not a regular file
  (directory, FIFO, device) instead of reading it; `fs::read` on `/dev/zero`
  had no cap and could grow without bound.
- Updater: `check_url` refuses an explicit non-443 port and matches the host
  ASCII case-insensitively, so `https://github.com:8443/…` is no longer
  accepted on the strength of its host name.

### Changed

- Updater: the check/download state and the `poll` transitions moved from
  `Viewer` into a standalone `Updater` struct, so they can be exercised
  without an `eframe` context or a network. Fifteen unit tests now cover an
  offered release, a skipped tag (quiet on automatic checks, shown on manual
  ones), `304 Not Modified`, up-to-date answers, manual vs automatic failures,
  dropped channels, stale installers, and newest-progress-wins download
  draining.
- Documentation: `docs/RELEASE.md` now lists all five workflows (`ci`,
  `build`, `release`, `packaging-smoke`, `fuzz`) and describes the CI gate as
  it actually is (deny, zizmor, gitleaks, corpus checks and drift guards), not
  as "pure test".
- Updater: `update::sanitize_etag` is the single ETag sanitizer for both the
  network path and the persisted-value path in `src/app.rs`. The duplicate
  validator (with its own hardcoded 2048-byte cap) is gone, so the two cannot
  drift apart.
- Worker: drop the stale `dead_code` allowances on `cancel_expand` (the
  workspace has called it since Wave2) and delete the unused legacy `index`
  and `expand` wrappers; production only uses `index_with_limits` and
  `expand_with_seq`.
- Tests: cover the 512 MiB CLI capture gate end to end with a sparse file, and
  `Capture::from_reader`'s over-budget and exact-boundary paths.
- CI: the `test` matrix builds and tests with the newest stable Rust on all
  three OSes (`RUSTUP_TOOLCHAIN: stable` at job level), while the `msrv` job
  remains the 1.95 gate and now also runs `cargo +1.95 fmt --all --check`, so
  formatting stays tied to the toolchain pinned by `rust-toolchain.toml`.
- Dependencies: `zbus_xml` 5.1.0 → 5.2.1 (with `zbus_names` and `zvariant`),
  which replaces `quick-xml` with `winnow` and drops `quick-xml` 0.38.4 from
  the lock, clearing RUSTSEC-2026-0194 and RUSTSEC-2026-0195 outright instead
  of ignoring them.

## [0.9.0] - 2026-10-05

### Fixed

- CI: fuzz corpus gate runs without `--locked` (no committed fuzz lockfile).
- Tests: satisfy `map_unwrap_or` lint in the GUI probe.
- Worker: expansion cache is owned per capture, so an `Expand` queued before
  a new `Index` can no longer serve stale text under the new capture.
- Linux MIME: `application/x-mikrotik-rif` also matches `*.RIF` uppercase
  (Linux globs are case-sensitive).

## [0.8.2] - 2026-09-27

### Added

- `Capture::find_first_named` for exact first-match module lookup.
- CI guards: packaging file-map sync, license allow-list sync, fuzz corpus
  replay plus regen check on Linux.
- Tests: Fluent resources parse without errors, `SHIPPED` matches the
  `locales/` filesystem, GUI liveness probe with headless skip.

### Changed

- DMG background is a plain light gradient with distributed arcs and no
  positioned art: v0.8.1 white pills drifted off the labels in resized
  Finder windows, so nothing is load-bearing at the pixel level anymore.

### Fixed

- `--extract --stdout` streams header then body instead of duplicating the
  part text in memory.
- `/` shortcut no longer steals focus while typing in a text field.
- Global-search expansions populate the view cache, so opening a hit is
  instant; the scan skips already-cached modules.
- Gutter width derives from the line count instead of a fixed 8 columns.
- Build hash memoized instead of re-hashing per frame in the Updates tab.
- Local builds watch `.git/refs/heads` besides `.git/HEAD` for the embedded
  commit.

## [0.8.1] - 2026-09-27

### Fixed

- DMG Finder labels legible: white pills behind the app and Applications
  name zones, arrow repositioned between the icons (`assets/macos/`).
- Dependency bumps: `thiserror` 2.0.20->2.0.21, `ureq` 3.4.1->3.4.2
  (`ureq-proto` 0.6.2->0.6.4); notices regenerated.
- Release workflow: `actions/attest-build-provenance` 3.0.0->4.2.2
  (drop-in, `subject-path` unchanged).

## [0.8.0] - 2026-09-27

### Added

- Byte-granularity cancellation checkpoint (`CANCEL_CHECK_BYTES`, 1 MiB) in
  `src/parser/scanner.rs`, in addition to the per-line check.
- ASCII fast-path in `filter_parts` (`src/parser/capture.rs`) with unicode
  (Ä/ä) coverage.
- Accessible button roles (`WidgetInfo`) on icon buttons (`src/icons.rs`) and
  the workspace `file_chip`.
- Single owner of file-name sanitizing in `src/filenames.rs` (`sanitize`,
  `escape_label`); `cli` and the workspace reuse it.
- Retina DMG background: `assets/macos/dmg-background.svg` master plus
  1320x800 `@2x` PNG render, rings on the icon slots.
- Tests: byte-budget MRU eviction, cross-capture index isolation, CLI
  stemless-path and sanitised-collision edges, endonym coverage for every
  shipped locale, `TempDir` sequence, panic symlink refusal, stdout
  header-escape with a hostile label.

### Fixed

- CLI capture size gate: `load_capture` in `src/cli.rs` rejects files over
  512 MiB from metadata and from the post-read byte count.
- Finished stage fade no longer freezes the frame; repaint is gated on
  `FADE_SECONDS` in `src/app.rs`.
- Updates tab (`src/app/settings/updates.rs`) renders without cloning release
  state every frame.
- Panic log (`src/panic.rs`) renames a pre-existing symlink aside instead of
  writing through it.
- ETag sanitization trims surrounding whitespace in `src/app.rs`, matching
  the updater path.
- `extract_to_directory` refuses symlinks and uses exclusive creation with a
  numeric-suffix fallback instead of silently truncating; `--list` and
  `--extract --stdout` headers escape control/ANSI bytes in labels.

## [0.7.0] - 2026-09-19

### Added

- The capture reader is also a library now (`src/lib.rs` exposes `pub mod
  parser`); `src/main.rs` is a thin wrapper around it. Integration tests, fuzz
  targets, benchmarks and the headless CLI all build against the same surface.
- Cooperative cancellation for indexing and expansion: `Cancel` tokens,
  `Capture::from_bytes_cancellable`, `read_bytes`/`read_cached`,
  `deflate::expand_cancellable` and `scanner::locate_parts_cancellable`, with a
  new `RifError::Cancelled` that aborts the whole operation instead of being
  downgraded to a per-part fault.
- Raw decompressed bytes are reachable through `Capture::read_bytes`, so export
  and byte-oriented callers can skip UTF-8 decoding.
- Worker: preemptive cancellation of the in-flight index pass and expansion, a
  worker-owned `PartCache`, the additive `Event::ExpandProgress` and
  `Event::ExpandCancelled`, plus `Worker::cancel_expand` and
  `Worker::cache_stats`.
- A bounded least-recently-used expansion cache (`PartCache`, 8 entries or
  64 MiB of retained text by default), so re-selecting a module is served
  without a second inflation.
- Structural container notes (`Capture::notes`) are surfaced in a dismissible
  banner with a bounded detail list, and a search across every readable module
  of the open capture runs on the worker with progress and cancellation.
- Expanded modules are kept in a bounded view cache, so revisiting a module
  opened earlier in the session is a shared-reference clone rather than a second
  expansion.
- Headless CLI in the same binary: `--help`/`-h`, `--list` and `--extract`
  (`--module`/`--all`, `--out`/`--stdout`). A bare path still opens the viewer,
  and exit codes distinguish success, operational failure and a malformed
  command line.
- Parser integration, property and cancellation tests under `tests/`, an opt-in
  real-corpus test gated on `MIKROTIK_RIF_CORPUS`, a four-target `cargo-fuzz`
  harness under `fuzz/`, Criterion benchmarks under `benches/`, and a
  non-blocking scheduled fuzz workflow.
- Fluent identifiers for the notes banner and the global search were added to
  all seven locales.

### Changed

- Indexing transcodes each part body once into a single buffer and records the
  compressed payload as an offset into it, instead of retaining a second copy of
  every payload.
- `max_line_bytes` is raised to 128 MiB so it matches `max_span_bytes`: a
  single-line part body that fits the span budget can no longer be rejected by
  the narrower line budget.
- The pure view kernels `compute_view`, `next_match` and `filter_parts` are
  re-exported from `parser`, so they can be exercised without a UI toolkit.

### Fixed

- Removed the dead `PartUnreadable` error variant.

## [0.4.2] - 2026-09-16

### Fixed

- Gutter toggle back to the sidebar icon only; the wide-layout "Line numbers"
  text button is gone.
- Removed the raw release-notes excerpt from the Updates tab, which rendered
  unformatted markdown.

### Added

- Standalone "What's new" window (Settings → Updates) rendering the bundled
  changelog: resizable, independent of the settings modal, no network needed.

## [0.4.1] - 2026-09-16

### Fixed

- Release plumbing only, no product changes: the SBOM step invoked
  cargo-cyclonedx 0.5.5 with a nonexistent `--output` flag, which failed the
  v0.4.0 publish job after all installers had built. The step now uses
  `--override-filename` plus a move into `dist/`. Per the immutable-tag
  policy, v0.4.0 (no published release) is superseded by this patch.

## [0.4.0] - 2026-09-16

### Added

- Background worker with per-worker cancellation: truly preemptive `cancel()`,
  stale expansions dropped via sequence numbers (`src/worker.rs`).
- Keyboard-operable home drop-zone with an explicit Open button, a visible
  gutter label, and F3/Cmd+G gated on an open find bar.
- Localized validation errors (`error-open-*` keys) in all seven locales, and
  translations for the previously English-only `empty-no-readable` and
  `hint-find-keys` strings.
- CI gates: zizmor workflow audit (high severity, annotations), gitleaks
  secret scan, MSRV 1.95 check, and `cargo package --list` hygiene.

### Fixed

- Updater verification: minisign over `SHA256SUMS.txt` with streaming SHA-256
  and reverify at handoff, 512 MiB installer / 1 MiB metadata caps, ETag
  sanitization, path-traversal stripping, and symlink-safe destinations.
- Parser budgets: capped `from_reader`, accumulated payload totals, early
  `TooManyParts` abort, and zip-bomb containment in zlib expansion.
- Pinned Rust 1.95 toolchain; SHA-pinned audit and attestation actions;
  release workflow defaults to `contents: read`.

### Security

- Bump rustls 0.23.44 to 0.23.45 fixing RUSTSEC-2026-0285 (TLS 1.3 handshake
  messages accepted across encryption level boundaries), via the ureq
  dependency.

### Release integrity

- Releases ship **unsigned**: no minisign key pair is configured, so the
  updater verifies SHA-256 over TLS only. See `ROADMAP.md` (Release signing)
  for what enabling signatures requires.
