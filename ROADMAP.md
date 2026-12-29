# Roadmap

Known, non-committal list of work that is intentionally not done yet. Status
words are honest about this repository's current state:

- **done** — shipped and verified.
- **implemented, off by default** — the code and tests exist, but the feature is
  inert until configured; the product does not use it yet.
- **candidate** — worth considering, not scheduled.
- **not planned for now** — deliberately out of scope.

## 1.0.0

Released 2026-10-19. Version 1.0.0 is the first stability commitment for the
parts other software depends on:

- **CLI contract**: the `--list` / `--extract` flags, the tab-separated
  `--list` output and the exit codes (0 success, 1 operational failure,
  2 usage error) are stable across 1.x.
- **Library surface**: the `mikrotik_rif::parser` types and error variants
  follow Semantic Versioning; breaking changes require a major bump.
- **Release contract**: the updater's asset names
  (`mikrotik-rif_<version>_<arch>.<ext>`), `SHA256SUMS.txt` and the optional
  minisign signature keep their documented shape, so existing installs can
  keep updating themselves.

Everything below is post-1.0 work: none of it blocks the release, and the
"candidate" / "not planned" labels still say what is scheduled and what is not.

## Parser and tooling

- **Cooperative cancellation of indexing and expansion** — *done.* `Cancel`
  tokens are threaded through `from_bytes_cancellable`, `read_bytes` /
  `read_cached`, `expand_cancellable` and `locate_parts_cancellable`, and a
  raised token aborts with `RifError::Cancelled`. The worker trips the token of
  the in-flight index or expansion preemptively and reports `ExpandCancelled`.

- **Single-buffer indexing** — *done.* Each part body is transcoded once into
  one buffer and the compressed payload is recorded as an offset into it, so
  indexing no longer retains a second `to_vec` copy of every payload.

- **Bounded expansion cache** — *done.* `PartCache` is a least-recently-used
  cache bounded to 8 entries or 64 MiB of retained text by default, owned by the
  worker thread so a re-selected module is served without a second inflation.

- **Library surface, integration and property tests** — *done.* The parser is
  exposed as a library (`src/lib.rs`), with `tests/parser_integration.rs`,
  `tests/parser_properties.rs` and `tests/cancellation.rs`, plus an opt-in
  real-corpus test gated on `MIKROTIK_RIF_CORPUS`. CI additionally runs
  `cargo-semver-checks check-release --baseline-rev v1.0.0`, so an accidental
  break of the published 1.x surface fails the pull-request gate.

- **Fuzzing harness** — *done.* Four `cargo-fuzz` targets live under `fuzz/`
  with a committed seed corpus and a `verify_corpus` example; the scheduled
  non-blocking workflow (`.github/workflows/fuzz.yml`) runs the campaign
  weekly, and CI replays the seed corpus and checks it matches
  `gen_corpus.py`.

- **Criterion benchmarks** — *done.* `benches/parser.rs` measures the scanner,
  indexing, the codec, expansion and the cache, and is declared with
  `harness = false` so the standard command measures for real.

- **Headless CLI** — *done.* The same binary answers `--help`/`-h`,
  `--version`/`-V`, `--list` (also `--json` for a machine-readable listing) and
  `--extract` (with `--module`/`--all` and `--out`/`--stdout`); a bare path or
  no arguments still opens the desktop viewer.

- **CLI capture size gate (512 MiB)** — *done.* `load_capture` in `src/cli.rs`
  rejects oversize inputs twice: once from file metadata before reading, once
  from the byte count after reading. Prevents OOM on huge captures.

- **ASCII fast-path in `filter_parts`** — *done.* `src/parser/capture.rs`
  skips case-fold allocation for pure-ASCII queries; non-ASCII (e.g. Ä/ä)
  still folds correctly. Covered by a unicode filter test.

- **Byte-granularity cancellation checkpoint** — *done.*
  `CANCEL_CHECK_BYTES` (1 MiB) in `src/parser/scanner.rs` trips the `Cancel`
  token on byte budget in addition to the existing per-line check, so long
  lines abort promptly.

## Release engineering

- **GitHub build-provenance attestations** (`actions/attest-build-provenance`,
  Sigstore via OIDC, no key custody) — *done.* `release.yml` attests every file
  in `dist/` on each `v*` tag (`subject-path: dist/*`), so a download can be
  checked with `gh attestation verify <file> --repo balakar94/mikrotik-rif`.
  It complements, rather than replaces, `SHA256SUMS.txt` and the optional
  minisign signature; the in-app updater does not consume it.

- **Intel macOS (x86_64) `.dmg`** — *done.* `build.yml` has a
  `macos-15-intel` leg that publishes `mikrotik-rif_<version>_amd64.dmg`;
  v1.1.0 shipped both `_amd64.dmg` and `_arm64.dmg`, and `src/update.rs` picks
  the `.dmg` for the running macOS architecture. GitHub lists the runner label
  as available through 2027, not permanently, so the leg will need a newer
  label before then.

- **Draft-then-promote releases** — *done.* `release.yml` creates the GitHub
  Release as a draft, verifies the uploaded asset names against
  `SHA256SUMS.txt`, and only then promotes it with
  `gh release edit --draft=false --latest`; v1.1.0 was published with this
  flow. A failed name check leaves a draft instead of a public release.

- **Linux glibc 2.39 floor** — *candidate.* The `ubuntu-24.04` runners produce
  `.deb`, `.rpm` and AppImage artifacts that require glibc 2.39+ (Ubuntu 24.04+,
  Debian 13+, Fedora 40+, RHEL 10+); Debian 12, Ubuntu 22.04 and RHEL 9 have
  to build from source. That floor is documented in `README.md` and
  `docs/RELEASE.md`; building on an older baseline (a container image or an
  older runner) is not addressed yet.

## Release signing

- **Binary/release signing with minisign** — *implemented, off by default.*

  The updater already knows how to verify `SHA256SUMS.txt.minisig` when a public
  key is embedded at build time (`src/update.rs`, `verify_minisign`), and the
  release workflow signs the checksums with `minisign -S -W` when the
  `MINISIGN_SECRET_KEY` secret is present (`release.yml`,
  `Sign SHA256SUMS.txt (optional)`). **No key pair is configured**, so today
  releases ship unsigned and the updater verifies SHA-256 only; the signing path
  has never run on a real release. Enabling it requires:

  - a key pair generated with `minisign -G -W` (unencrypted, for CI),
  - the secret key stored as the `MINISIGN_SECRET_KEY` repository **secret**,
  - the public key stored as the `MIKROTIK_RIF_MINISIGN_PUBKEY` repository
    **variable**.

  Details and the exact commands live in [`docs/RELEASE.md`](docs/RELEASE.md).
  Note this is *release integrity*, not *code signing*: it does **not** remove
  the macOS Gatekeeper or Windows SmartScreen warnings.

- **OS code signing and notarization** (Apple Developer ID and notarization,
  Windows Authenticode) — *not planned for now.*

  Only this removes the unsigned-app warnings on first launch. It needs paid
  Apple and Microsoft certificates and, on macOS, a notarization step; the
  project currently ships unsigned on purpose and documents the manual
  open-anyway gesture in the README.

## Product and quality

- **Native review of the six non-English translations** (de, es, fr, lv, ru, zh)
  — *candidate.* A test guarantees every locale defines every identifier;
  wording quality has not had a native-speaker pass. (0.4.0 added the missing
  `error-open-*`, `empty-no-readable` and `hint-find-keys` identifiers with
  best-effort translations.)

- **Workflow audit gate** (zizmor, high severity, annotations) and **secret
  scan** (gitleaks) — *done since 0.4.0.* Lower severities are surfaced as
  annotations for triage but do not block CI; the tree carries known pedantic
  hygiene findings (matrix expansions in build scripts, artifact credential
  persistence). Dependabot was removed in 2026-10: dependency freshness is
  handled manually, with a scheduled weekly advisory check (below).

- **Scheduled advisory check** — *done.* `.github/workflows/advisories.yml`
  runs `cargo deny check advisories licenses sources` weekly (Mondays 05:23
  UTC) and on `workflow_dispatch`, with the same pinned cargo-deny 0.19.0,
  `deny.toml` policy, read-only deny job and source/lock checks as CI. A
  failure opens or comments on one tracking issue through a separate
  `issues: write` notify job.

- **Updater UI state-machine tests** — *done.* The check and download state,
  plus the `poll` transitions that decide what Settings shows, live in the
  standalone `Updater` struct (`src/app/update_ui.rs`), unit-tested without a
  window or network: offered and skipped releases, `304`, up-to-date, manual
  vs automatic failures, dropped channels, stale installers and
  newest-progress-wins draining. The network and verification logic remains
  covered through a fake transport (`src/update/tests.rs`).

- **Bounded line index in the viewer** — *done.* `LineIndex`
  (`src/parser/view.rs`) stores one byte offset per 1024 lines and scans
  forward on demand, so the pathological newline-only part keeps a ~2 MiB index
  instead of a multi-GiB `Vec<usize>`. It is built lazily, so the global search
  caches expanded text without indexing it, and its retained bytes are counted
  in the view-cache budget. Unit tests cover the pathological input, checkpoint
  boundaries and multibyte lines.

- **Aggregate budget for `--extract --all`** — *done.* `MAX_EXTRACT_BYTES` in
  `src/cli.rs` caps the total expanded text of one run at 1 GiB, on top of the
  256 MiB per-part `max_part_bytes` limit, so `--all` cannot turn a compressed
  capture into hundreds of GiB of output. The first part that would cross the
  cap is refused with an operational error (exit 1) before its output file is
  created; earlier files or stdout output stay in place. Covered by the
  `extract_budget_*` tests. A companion `MAX_EXTRACT_FILES` cap (10 000) bounds
  inode usage, which bytes cannot: empty modules cost no expansion and would
  otherwise create one file each up to `max_parts`. It is checked before the
  destination is touched, so a refused run writes nothing; `--stdout` is
  exempt. Covered by `extract_refuses_more_files_than_the_cap_without_writing_any`
  and `extract_file_cap_*`.

- **CI: pin Rust 1.101.0 everywhere** — *done.* `rust-toolchain.toml`,
  `Cargo.toml` (`rust-version`) and every CI/release job use 1.101.0, so the
  3-OS test matrix, the MSRV compile gate, formatting, packaging and local
  builds all exercise the same toolchain.

- **AppImage host integration** for double-click `.rif` — *not planned for
  now.* The portable image carries the desktop entry and MIME XML but does not
  install them; a host integrator (e.g. `appimage-launcher`) is required.

- **Third-party notices** — *done.* `THIRD-PARTY-NOTICES.md` is generated with
  `cargo-about`, shipped inside every package, and checked in CI against
  `Cargo.lock`. The file embeds the crate version, so it must be regenerated
  in the same commit as every version bump.

- **Stage-fade repaint driver** — *done.* `FADE_SECONDS` in `src/app.rs`
  gates repaint requests while the stage transition fades, so a finished fade
  no longer freezes the frame.

- **Accessible roles on icon buttons and file chip** — *done.* `src/icons.rs`
  and the workspace `file_chip` expose `WidgetInfo` button roles for
  assistive tooling.

- **Updates tab without per-frame clones** — *done.*
  `src/app/settings/updates.rs` renders without cloning release state every
  frame.

- **Panic-log symlink guard** — *done.* `src/panic.rs` renames a pre-existing
  symlink aside instead of writing through it. Covered by
  `log_never_writes_through_a_symlink`.

- **Unified ETag trim** — *done.* `update::sanitize_etag` (`src/update.rs`) is
  the single implementation: it trims surrounding whitespace before validation
  and both the network path and the persisted-value path in `src/app.rs` call
  it, so the 2048-byte cap and charset cannot drift apart.

- **Cache and path edge tests** — *done.* Byte-budget MRU eviction
  (`cache_evicts_by_bytes_preserving_mru`), cross-capture index isolation
  (`cached_index_no_reutiliza_entre_capturas`), stemless-path rejection
  (`default_parts_directory_rejects_stemless_path`), sanitised-stem
  collisions (`unique_stem_handles_sanitised_collisions`), endonym coverage
  for every shipped locale (`endonym_covers_every_shipped_locale`), plus a
  `TempDir` sequence test.

- **Crop-proof DMG background** — *done (0.8.2, supersedes the 0.8.1 pills).*
  Plain light gradient with distributed arcs and zero positioned art, after
  field evidence that resized Finder windows stretch the picture while icon
  slots stay fixed.

- **CLI/stdout and lookup perf** — *done (0.8.2).* Zero-copy
  `extract_to_stdout`, `Capture::find_first_named`, memoized build hash.

- **Workspace keyboard and cache** — *done (0.8.2).* Slash guard while
  typing, search populates the view cache, dynamic gutter width.

- **Locale and GUI-probe tests** — *done (0.8.2).*
  `fluent_resources_parse_without_errors`, `shipped_matches_filesystem`, and
  the deterministic `bare_path` GUI-branch probe (test-only env seam).

- **CI drift guards and corpus gate** — *done (0.8.2).* Packaging maps,
  license allow-lists, `verify_corpus` plus regen check; `build.rs` watches
  `.git/refs/heads`.
