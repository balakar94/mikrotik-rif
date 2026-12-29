//! Headless command-line surface for the capture reader.
//!
//! The desktop viewer is the default entry point; this module only takes over
//! when the process is invoked with a recognised subcommand, so double-clicking
//! a `.rif` (which passes a bare path) still launches the GUI.
//!
//! The argument parser is deliberately a pure function over the arguments after
//! the program name, so it can be unit-tested without touching the filesystem,
//! stdout or a capture. [`dispatch`] is the only side-effecting entry point: it
//! reads `std::env::args_os()`, runs the requested command and returns the exit
//! code the caller (`crate::run`) must use.
//!
//! Owned by the CLI stream; the full implementation lives here.

use std::borrow::Cow;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::io::{self, IsTerminal as _, Write};
use std::path::{Path, PathBuf};

use crate::filenames::{escape_label, is_unsafe_display_char, sanitize};
use crate::parser::{CODE_NAME, Capture, CaptureLimits};
use crate::worker::MAX_CAPTURE_BYTES;

/// Successful completion.
const EXIT_OK: i32 = 0;
/// The command was recognised but the operation failed (missing file, not a
/// capture, unreadable module, IO error).
const EXIT_FAILURE: i32 = 1;
/// The command line itself was malformed.
const EXIT_USAGE: i32 = 2;

/// Hard ceiling on the total expanded text one `--extract` run may write.
///
/// Expansion is already capped per part by [`CaptureLimits::max_part_bytes`]
/// (256 MiB by default), but nothing bounded the sum across parts: a 512 MiB
/// capture of highly compressible modules could expand to hundreds of GiB and
/// fill `--out` or flood `--stdout`. This aggregate budget covers the whole
/// selection, `--all` included, and fails closed at the first part that would
/// cross it. Real supout captures are tens of MiB, so 1 GiB is far above any
/// legitimate export; the limit is deliberately compiled in, not configurable.
const MAX_EXTRACT_BYTES: usize = 1 << 30;

/// Hard ceiling on the number of files one `--extract` run may create.
///
/// The byte budget above cannot bound inode and block usage: a crafted capture
/// with [`CaptureLimits::max_parts`] empty modules expands to ~0 bytes but
/// would still create one file per module (up to 100 000, ~400 MB of metadata
/// and inodes on a 4 KiB-block filesystem) with no expansion cost to charge.
/// Real supout captures carry hundreds of modules, so 10 000 is far above any
/// legitimate `--all --out`. The count is checked before anything is written,
/// so a refused run leaves the destination untouched. Compiled in on purpose,
/// like the byte cap.
const MAX_EXTRACT_FILES: usize = 10_000;

/// Dispatch a headless command when one was requested.
///
/// Returns `Some(exit_code)` when the process must terminate without starting
/// the GUI, or `None` to fall through to the desktop shell. A bare path and any
/// other unrecognised first argument return `None`, so double-clicking a
/// capture keeps opening the viewer.
#[must_use]
pub(crate) fn dispatch() -> Option<i32> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match parse_args(&args) {
        Ok(None) => None,
        Ok(Some(command)) => Some(run(command)),
        Err(error) => {
            eprintln!("{CODE_NAME}: {error}");
            eprintln!("Try '{CODE_NAME} --help' for usage.");
            Some(EXIT_USAGE)
        }
    }
}

// ── Pure argument model ──────────────────────────────────────────────────────

/// A recognised headless command.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Command {
    /// Print usage and exit successfully.
    Help,
    /// Print the version and exit successfully.
    Version,
    /// List every indexed part.
    List {
        /// Capture file to open.
        capture: PathBuf,
        /// Emit a JSON document instead of the tab-separated listing.
        json: bool,
    },
    /// Expand one or more modules.
    Extract(ExtractRequest),
}

/// Everything `--extract` needs.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ExtractRequest {
    /// Capture file to open.
    capture: PathBuf,
    /// Which modules to expand.
    selection: Selection,
    /// Where expanded text goes.
    destination: Destination,
    /// Emit terminal control characters verbatim even when writing to a TTY.
    force_raw: bool,
}

/// Which parts `--extract` selects.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Selection {
    /// Every readable part.
    All,
    /// The first part whose label matches exactly.
    Module(String),
}

/// Where `--extract` writes expanded text.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Destination {
    /// `<capture-stem>.parts/` beside the capture.
    DefaultDirectory,
    /// The directory named by `--out`.
    Directory(PathBuf),
    /// Standard output.
    Stdout,
}

/// A malformed command line. Rendered to stderr and followed by an exit code of
/// [`EXIT_USAGE`].
#[derive(Debug)]
struct UsageError(String);

impl std::fmt::Display for UsageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Parse the arguments after the program name.
///
/// `Ok(None)` means the process was not invoked with a recognised subcommand
/// (a bare capture path, no arguments, a leading `--`, …): the caller must start
/// the GUI. `Err` means a recognised subcommand carried an invalid command line.
fn parse_args(args: &[OsString]) -> Result<Option<Command>, UsageError> {
    let Some(first) = args.first() else {
        return Ok(None);
    };
    // A leading `--` ends option processing at the top level; everything after
    // it is positional, so nothing recognises a subcommand and the GUI starts.
    if first.as_os_str() == OsStr::new("--") {
        return Ok(None);
    }
    let Some(token) = first.to_str() else {
        // A non-UTF-8 first argument can only be a path: let the GUI open it.
        return Ok(None);
    };
    match token {
        "-h" | "--help" => Ok(Some(Command::Help)),
        "-V" | "--version" => Ok(Some(Command::Version)),
        "--list" => parse_list(&args[1..]).map(Some),
        "--extract" => parse_extract(&args[1..]).map(Some),
        _ => Ok(None),
    }
}

/// Parse `--list [--json] [--] <capture>`.
fn parse_list(args: &[OsString]) -> Result<Command, UsageError> {
    let mut capture: Option<PathBuf> = None;
    let mut json = false;
    let mut options_ended = false;
    for arg in args {
        if !options_ended && arg.as_os_str() == OsStr::new("--") {
            options_ended = true;
            continue;
        }
        if !options_ended
            && let Some(token) = arg.to_str()
            && token.starts_with('-')
            && token != "-"
        {
            if token == "--json" {
                if json {
                    return Err(UsageError("--json may be given only once".to_owned()));
                }
                json = true;
                continue;
            }
            return Err(UsageError(format!("unknown option {token:?} for --list")));
        }
        if capture.is_some() {
            return Err(UsageError(
                "--list accepts exactly one capture path".to_owned(),
            ));
        }
        capture = Some(PathBuf::from(arg));
    }
    let Some(capture) = capture else {
        return Err(UsageError("--list requires a capture path".to_owned()));
    };
    Ok(Command::List { capture, json })
}

/// Parse `--extract [--] <capture> [--module <label>] [--out <dir>] [--stdout] [--all]`.
#[allow(
    clippy::too_many_lines,
    reason = "the flag grammar is easier to audit in one place than split across helpers"
)]
fn parse_extract(args: &[OsString]) -> Result<Command, UsageError> {
    let mut capture: Option<PathBuf> = None;
    let mut module: Option<String> = None;
    let mut out: Option<PathBuf> = None;
    let mut stdout = false;
    let mut all = false;
    let mut force_raw = false;
    let mut options_ended = false;
    let mut index = 0;

    while index < args.len() {
        let arg = &args[index];
        index += 1;
        if !options_ended {
            if arg.as_os_str() == OsStr::new("--") {
                options_ended = true;
                continue;
            }
            if let Some(token) = arg.to_str() {
                match token {
                    "--module" => {
                        if module.is_some() {
                            return Err(UsageError("--module may be given only once".to_owned()));
                        }
                        let value = take_value(args, &mut index, "--module")?;
                        let label = value.to_str().ok_or_else(|| {
                            UsageError("--module label must be valid UTF-8".to_owned())
                        })?;
                        module = Some(label.to_owned());
                        continue;
                    }
                    "--out" => {
                        if out.is_some() {
                            return Err(UsageError("--out may be given only once".to_owned()));
                        }
                        let value = take_value(args, &mut index, "--out")?;
                        out = Some(PathBuf::from(value));
                        continue;
                    }
                    "--stdout" => {
                        stdout = true;
                        continue;
                    }
                    "--force-raw" => {
                        force_raw = true;
                        continue;
                    }
                    "--all" => {
                        all = true;
                        continue;
                    }
                    _ => {}
                }
                if token.starts_with('-') && token != "-" {
                    return Err(UsageError(format!(
                        "unknown option {token:?} for --extract"
                    )));
                }
            }
        }
        if capture.is_some() {
            return Err(UsageError(
                "--extract accepts exactly one capture path".to_owned(),
            ));
        }
        capture = Some(PathBuf::from(arg));
    }

    let capture =
        capture.ok_or_else(|| UsageError("--extract requires a capture path".to_owned()))?;

    let selection = match (all, module) {
        (true, Some(_)) => {
            return Err(UsageError(
                "--all and --module cannot be combined".to_owned(),
            ));
        }
        (true, None) => Selection::All,
        (false, Some(label)) => Selection::Module(label),
        (false, None) => {
            return Err(UsageError(
                "--extract requires --module <label> or --all".to_owned(),
            ));
        }
    };

    let destination = match (stdout, out) {
        (true, Some(_)) => {
            return Err(UsageError(
                "--stdout and --out cannot be combined".to_owned(),
            ));
        }
        (true, None) => Destination::Stdout,
        (false, Some(dir)) => Destination::Directory(dir),
        (false, None) => Destination::DefaultDirectory,
    };
    if force_raw && !matches!(destination, Destination::Stdout) {
        return Err(UsageError(
            "--force-raw is only meaningful with --stdout".to_owned(),
        ));
    }

    Ok(Command::Extract(ExtractRequest {
        capture,
        selection,
        destination,
        force_raw,
    }))
}

/// Consume the value that follows a value-taking option.
fn take_value(args: &[OsString], index: &mut usize, option: &str) -> Result<OsString, UsageError> {
    let Some(value) = args.get(*index) else {
        return Err(UsageError(format!("{option} requires a value")));
    };
    *index += 1;
    Ok(value.clone())
}

// ── Command execution ────────────────────────────────────────────────────────

/// An operational failure: the command was well formed but could not complete.
#[derive(Debug)]
struct CliError(String);

impl CliError {
    /// Build an operational failure from a human-readable message.
    fn operational(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Whether an output stream is still usable after a write.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stream {
    /// The stream accepted the bytes.
    Open,
    /// The reader closed the pipe; further writes are pointless but not errors.
    Closed,
}

/// Run a parsed command and return its exit code.
fn run(command: Command) -> i32 {
    let stdout = io::stdout();
    let stdout_is_terminal = stdout.is_terminal();
    let mut out = stdout.lock();
    let result = match command {
        Command::Help => write_help(&mut out),
        Command::Version => write_version(&mut out),
        Command::List { capture, json } => list(&capture, json, &mut out),
        Command::Extract(request) => extract_for_run(&request, &mut out, stdout_is_terminal),
    };
    match result {
        Ok(()) => EXIT_OK,
        Err(error) => report(&error),
    }
}

/// Write the version line to `out`.
fn write_version<W: Write>(out: &mut W) -> Result<(), CliError> {
    let version = format!("{CODE_NAME} {}\n", crate::build_info::VERSION);
    if write_bytes(out, version.as_bytes())? == Stream::Closed {
        return Ok(());
    }
    flush_output(out)?;
    Ok(())
}

/// Print an operational failure and return the matching exit code.
fn report(error: &CliError) -> i32 {
    eprintln!("{CODE_NAME}: {error}");
    EXIT_FAILURE
}

/// Write usage to `out`. A reader that closed the pipe is not an error.
fn write_help<W: Write>(out: &mut W) -> Result<(), CliError> {
    let help = format!(
        "{CODE_NAME} — headless capture reader\n\
         \n\
         Usage:\n\
         \x20 {CODE_NAME} --help | -h\n\
         \x20 {CODE_NAME} --version | -V\n\
         \x20 {CODE_NAME} --list [--json] <capture.rif>\n\
         \x20 {CODE_NAME} --extract <capture.rif> --module <label> [--out <dir> | --stdout]\n\
         \x20 {CODE_NAME} --extract <capture.rif> --all [--out <dir> | --stdout]\n\
         \n\
         Commands:\n\
         \x20 -h, --help            Print this help and exit.\n\
         \x20 -V, --version         Print the version and exit.\n\
         \x20     --list            List every part: ordinal, label, compressed bytes, status.\n\
         \x20     --json            With --list, emit a JSON document instead of TSV.\n\
         \x20     --extract         Expand module text.\n\
         \n\
         Extract options:\n\
         \x20     --module <label>  Expand the first part whose label matches exactly.\n\
         \x20     --all             Expand every readable part.\n\
         \x20     --out <dir>       Write expanded text as <dir>/<sanitised-label>.txt.\n\
         \x20     --stdout          Write expanded text to standard output.\n\
         \x20     --force-raw       With --stdout, keep control characters when stdout is a terminal.\n\
         \n\
         Other:\n\
         \x20     --                Treat the next argument as a path, even if it starts with '-'.\n\
         \n\
         Without --out or --stdout, text is written to '<capture-stem>.parts/' beside\n\
         the capture. A bare path starts the desktop viewer instead.\n"
    );
    if write_bytes(out, help.as_bytes())? == Stream::Closed {
        return Ok(());
    }
    flush_output(out)?;
    Ok(())
}

/// Read and index a capture, mapping every failure to an operational error.
///
/// Files larger than [`MAX_CAPTURE_BYTES`] are rejected up front from the file
/// metadata so an oversized capture never reaches the in-memory buffer; a file
/// that grows between the metadata check and the read is rejected again from
/// the buffered length. The reason mirrors the worker's `TOO_LARGE_REASON`.
fn load_capture(path: &Path) -> Result<Capture, CliError> {
    if let Ok(metadata) = std::fs::metadata(path) {
        // A directory, FIFO, or device is not a capture, and reading one can
        // block forever or grow without bound (`/dev/zero` never ends), so the
        // check covers the file type and not only the size. Symlinks are
        // followed deliberately: `metadata` reports the target's type, which is
        // what gets read.
        if !metadata.is_file() {
            return Err(CliError::operational(format!(
                "{} is not a capture (not a regular file)",
                path.display()
            )));
        }
        if metadata.len() > MAX_CAPTURE_BYTES {
            return Err(CliError::operational(format!(
                "{} is not a readable capture: file too large (>512 MiB)",
                path.display()
            )));
        }
    }
    let bytes = std::fs::read(path).map_err(|error| {
        CliError::operational(format!("cannot read {}: {error}", path.display()))
    })?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_CAPTURE_BYTES {
        return Err(CliError::operational(format!(
            "{} is not a readable capture: file too large (>512 MiB)",
            path.display()
        )));
    }
    let capture = Capture::from_bytes(&bytes, &CaptureLimits::default()).map_err(|error| {
        CliError::operational(format!(
            "{} is not a readable capture: {error}",
            path.display()
        ))
    })?;
    if capture.is_empty() {
        return Err(CliError::operational(format!(
            "{} is not a capture (no parts found)",
            path.display()
        )));
    }
    Ok(capture)
}

/// Print one tab-separated line per part, or a JSON document with `--json`.
///
/// Labels come from the capture file and are untrusted: the TSV listing
/// neutralises control, bidi and zero-width characters with [`escape_label`]
/// so a hostile label cannot inject lines or terminal sequences. The JSON
/// listing keeps the exact label instead — scripts can pass it back to
/// `--extract --module` — while encoding unsafe display characters as JSON
/// `\uXXXX` escapes, so the raw document still contains none of them. The
/// extracted content itself is never altered here.
///
/// The JSON shape is additive and versioned (`schema: 1`) so scripts can rely
/// on `index` (the part's position, not the duplicate ordinal), `label`,
/// `compressed_bytes`, `readable` and `fault` without parsing the TSV.
fn list<W: Write>(path: &Path, json: bool, out: &mut W) -> Result<(), CliError> {
    let capture = load_capture(path)?;
    if json {
        return list_json(&capture, out);
    }
    let mut listing = String::new();
    for part in capture.parts() {
        let status = match part.fault() {
            Some(fault) => format!("unreadable: {fault}"),
            None => "ok".to_owned(),
        };
        writeln!(
            listing,
            "{}\t{}\t{}\t{}",
            part.ordinal(),
            escape_label(part.label()),
            part.compressed_len(),
            status
        )
        .expect("writing into a String never fails");
    }
    if write_bytes(out, listing.as_bytes())? == Stream::Open {
        flush_output(out)?;
    }
    Ok(())
}

/// Serialize the index as `{ "schema": 1, "parts": [...] }`.
fn list_json<W: Write>(capture: &Capture, out: &mut W) -> Result<(), CliError> {
    let parts: Vec<serde_json::Value> = capture
        .parts()
        .iter()
        .enumerate()
        .map(|(index, part)| {
            serde_json::json!({
                "index": index,
                "label": part.label(),
                "ordinal": part.ordinal(),
                "compressed_bytes": part.compressed_len(),
                "readable": part.is_readable(),
                "fault": part.fault(),
            })
        })
        .collect();
    let document = serde_json::json!({
        "schema": 1,
        "parts": parts,
    });
    // Render first so a closed `| head` pipe is a clean stop, exactly like the
    // TSV path, instead of a serialization error surfaced as exit 1.
    let rendered = serde_json::to_string_pretty(&document)
        .map_err(|error| CliError::operational(format!("cannot write JSON: {error}")))?;
    let rendered = escape_json_unsafe(&rendered);
    if write_bytes(out, rendered.as_bytes())? == Stream::Closed {
        return Ok(());
    }
    write_bytes(out, b"\n")?;
    flush_output(out)?;
    Ok(())
}

/// Escape unsafe display characters that `serde_json` leaves raw.
///
/// JSON has no notion of terminal safety: `serde_json` escapes C0 controls,
/// quotes and backslashes, but emits DEL, C1 controls and Unicode bidi or
/// zero-width format characters verbatim. Escaping those as `\uXXXX` keeps
/// the document equivalent for a JSON parser (the label round-trips exactly)
/// while a `--list --json` run on a terminal still cannot emit them. JSON
/// structural characters are ASCII, so any matching character is necessarily
/// inside a string literal.
fn escape_json_unsafe(rendered: &str) -> Cow<'_, str> {
    let mut escaped: Option<String> = None;
    // Only string contents may be rewritten; the pretty-printer's own newlines
    // and spaces between tokens are part of the JSON grammar.
    let mut in_string = false;
    let mut after_backslash = false;
    for (offset, character) in rendered.char_indices() {
        let replace = if in_string {
            if after_backslash {
                after_backslash = false;
                false
            } else if character == '\\' {
                after_backslash = true;
                false
            } else if character == '"' {
                in_string = false;
                false
            } else {
                is_unsafe_display_char(character)
            }
        } else {
            if character == '"' {
                in_string = true;
            }
            false
        };
        if replace {
            let buffer = escaped.get_or_insert_with(|| String::with_capacity(rendered.len() + 16));
            if buffer.is_empty() {
                buffer.push_str(&rendered[..offset]);
            }
            let mut units = [0_u16; 2];
            for unit in character.encode_utf16(&mut units) {
                write!(buffer, "\\u{unit:04x}").expect("writing into a String never fails");
            }
        } else if let Some(buffer) = escaped.as_mut() {
            buffer.push(character);
        }
    }
    escaped.map_or(Cow::Borrowed(rendered), Cow::Owned)
}

/// Expand the selected modules into their destination, reporting written paths
/// to `out` for the directory destinations.
///
/// The total expanded output is bounded by [`MAX_EXTRACT_BYTES`] and the number
/// of files by [`MAX_EXTRACT_FILES`]. Test-only: production goes through
/// [`extract_for_run`], which adds the TTY guard.
#[cfg(test)]
fn extract<W: Write>(request: &ExtractRequest, out: &mut W) -> Result<(), CliError> {
    extract_with_budget(request, out, MAX_EXTRACT_BYTES)
}

/// Production entry point: like [`extract`], but neutralises terminal control
/// sequences when the destination is a live terminal.
///
/// A capture body is attacker-influenced and `--stdout` writes it verbatim, so
/// a part could emit OSC/CSI sequences (clipboard writes, fake prompts, screen
/// clears). Pipes and redirections stay byte-exact; a TTY gets the controls
/// replaced unless the caller passes `--force-raw`.
fn extract_for_run<W: Write>(
    request: &ExtractRequest,
    out: &mut W,
    stdout_is_terminal: bool,
) -> Result<(), CliError> {
    let sanitize = matches!(request.destination, Destination::Stdout)
        && stdout_is_terminal
        && !request.force_raw;
    extract_with_limits_and_sanitize(request, out, MAX_EXTRACT_BYTES, MAX_EXTRACT_FILES, sanitize)
}

/// Expand `request` into its destination while keeping the sum of the expanded
/// parts at or below `budget` bytes.
///
/// The budget is a parameter only so tests can exercise the limit with small
/// fixtures; [`extract`] always passes [`MAX_EXTRACT_BYTES`].
#[cfg(test)]
fn extract_with_budget<W: Write>(
    request: &ExtractRequest,
    out: &mut W,
    budget: usize,
) -> Result<(), CliError> {
    extract_with_limits(request, out, budget, MAX_EXTRACT_FILES)
}

/// [`extract_with_budget`] with an explicit file-count cap, so tests can
/// exercise the cap without a ten-thousand-part fixture.
#[cfg(test)]
fn extract_with_limits<W: Write>(
    request: &ExtractRequest,
    out: &mut W,
    budget: usize,
    max_files: usize,
) -> Result<(), CliError> {
    extract_with_limits_and_sanitize(request, out, budget, max_files, false)
}

/// The common implementation behind [`extract_with_limits`] and the
/// TTY-guarded production path.
fn extract_with_limits_and_sanitize<W: Write>(
    request: &ExtractRequest,
    out: &mut W,
    budget: usize,
    max_files: usize,
    sanitize_stdout: bool,
) -> Result<(), CliError> {
    let capture = load_capture(&request.capture)?;
    let limits = CaptureLimits::default();
    let indices = selected_indices(&capture, &request.selection)?;
    match &request.destination {
        Destination::Stdout => {
            extract_to_stdout(&capture, &indices, &limits, budget, sanitize_stdout, out)
        }
        Destination::Directory(directory) => {
            check_file_count(indices.len(), max_files)?;
            extract_to_directory(&capture, &indices, &limits, budget, directory, out)
        }
        Destination::DefaultDirectory => {
            let directory = default_parts_directory(&request.capture)?;
            check_file_count(indices.len(), max_files)?;
            extract_to_directory(&capture, &indices, &limits, budget, &directory, out)
        }
    }
}

/// Refuse a directory extraction that would create more than `max_files`.
///
/// Checked up front, before the destination is touched, so a refusal leaves no
/// partial files behind. `--stdout` is exempt: it creates no files.
fn check_file_count(count: usize, max_files: usize) -> Result<(), CliError> {
    if count <= max_files {
        return Ok(());
    }
    Err(CliError::operational(format!(
        "refusing to write {count} files: one --extract run may create at most \
         {max_files} files; nothing was written"
    )))
}

/// Whether `next` more expanded bytes still fit under `budget`.
///
/// `checked_add` keeps a crafted part from wrapping the running total around.
fn within_budget(total: usize, next: usize, budget: usize) -> bool {
    total.checked_add(next).is_some_and(|sum| sum <= budget)
}

/// Render a byte count as a short binary-unit label for error messages.
///
/// Production always uses [`MAX_EXTRACT_BYTES`] ("1 GiB"), but tests exercise
/// tiny budgets, so the message stays truthful instead of hard-coding the
/// production label.
fn describe_bytes(bytes: usize) -> String {
    const KIB: usize = 1 << 10;
    const MIB: usize = 1 << 20;
    const GIB: usize = 1 << 30;
    if bytes == 0 {
        return "0 bytes".to_owned();
    }
    if bytes.is_multiple_of(GIB) {
        format!("{} GiB", bytes / GIB)
    } else if bytes.is_multiple_of(MIB) {
        format!("{} MiB", bytes / MIB)
    } else if bytes.is_multiple_of(KIB) {
        format!("{} KiB", bytes / KIB)
    } else {
        format!("{bytes} bytes")
    }
}

/// Build the fail-closed error for a part that would exceed the aggregate cap.
///
/// `detail` says where the output already written by this run remains, so the
/// operator knows the run left partial results behind.
fn budget_exceeded(label: &str, budget: usize, detail: &str) -> CliError {
    let cap = describe_bytes(budget);
    CliError::operational(format!(
        "refusing to expand module {label:?}: the extracted output would exceed \
         the {cap} aggregate cap for one run; {detail}"
    ))
}

/// Resolve the selection to a non-empty list of readable part indices.
fn selected_indices(capture: &Capture, selection: &Selection) -> Result<Vec<usize>, CliError> {
    match selection {
        Selection::Module(label) => {
            let Some(index) = capture.find_first_named(label) else {
                return Err(CliError::operational(format!("no module named {label:?}")));
            };
            let part = &capture.parts()[index];
            if !part.is_readable() {
                return Err(CliError::operational(format!(
                    "module {label:?} is unreadable: {}",
                    part.fault().unwrap_or("unknown fault")
                )));
            }
            Ok(vec![index])
        }
        Selection::All => {
            let mut indices = Vec::new();
            for (index, part) in capture.parts().iter().enumerate() {
                if part.is_readable() {
                    indices.push(index);
                } else {
                    eprintln!(
                        "{CODE_NAME}: skipping unreadable module {:?}: {}",
                        part.label(),
                        part.fault().unwrap_or("unknown fault")
                    );
                }
            }
            if indices.is_empty() {
                return Err(CliError::operational(
                    "capture holds no readable modules".to_owned(),
                ));
            }
            Ok(indices)
        }
    }
}

/// Expand every selected module to `out`, separating multiple documents with a
/// header so the output stays unambiguous.
///
/// The label in the header is untrusted capture input, so it is passed through
/// [`escape_label`] to neutralise newlines and ANSI escapes that could forge
/// headers or drive the terminal. The body is written byte-for-byte unless
/// `sanitize_stdout` is set (the destination is a live terminal and
/// `--force-raw` was not passed), in which case control characters other than
/// tab, CR and LF are replaced with `?`.
///
/// Only expanded body bytes count against `budget`; headers are framing, not
/// module text. A part that would cross the budget is refused before its header
/// is written, so the stream never starts a document it will not finish.
fn extract_to_stdout<W: Write>(
    capture: &Capture,
    indices: &[usize],
    limits: &CaptureLimits,
    budget: usize,
    sanitize_stdout: bool,
    out: &mut W,
) -> Result<(), CliError> {
    let with_headers = indices.len() > 1;
    let mut total = 0_usize;
    for &index in indices {
        let part = &capture.parts()[index];
        let text = capture.read(index, limits).map_err(|error| {
            CliError::operational(format!("cannot expand module {:?}: {error}", part.label()))
        })?;
        let body = if sanitize_stdout {
            sanitize_terminal(&text.text)
        } else {
            Cow::Borrowed(text.text.as_str())
        };
        if !within_budget(total, body.len(), budget) {
            return Err(budget_exceeded(
                part.label(),
                budget,
                "earlier output was already written to stdout",
            ));
        }
        total = total.saturating_add(body.len());
        // Two sequential writes keep the byte stream identical to the old
        // single `chunk` write while avoiding a second copy of the expanded
        // text (up to 256 MiB per part) in an intermediate `String`.
        if with_headers {
            let header = format!(
                "\n===== {} [{}] =====\n",
                escape_label(part.label()),
                part.ordinal()
            );
            if write_bytes(out, header.as_bytes())? == Stream::Closed {
                return Ok(());
            }
        }
        if write_bytes(out, body.as_bytes())? == Stream::Closed {
            return Ok(());
        }
    }
    flush_output(out)?;
    Ok(())
}

/// Replace terminal-hazardous characters in expanded text.
///
/// Tab, CR and LF are kept because they are ordinary text formatting; every
/// other C0/C1 control (including ESC, BEL and DEL) becomes `?`, as do the
/// bidi and zero-width format characters shared with [`escape_label`]. The
/// result borrows the input when nothing was replaced, so clean modules cost
/// no copy.
fn sanitize_terminal(text: &str) -> Cow<'_, str> {
    let mut cleaned: Option<String> = None;
    for (offset, character) in text.char_indices() {
        if is_unsafe_terminal_char(character) {
            let buffer = cleaned.get_or_insert_with(|| String::with_capacity(text.len()));
            if buffer.is_empty() {
                buffer.push_str(&text[..offset]);
            }
            buffer.push('?');
        } else if let Some(buffer) = cleaned.as_mut() {
            buffer.push(character);
        }
    }
    cleaned.map_or(Cow::Borrowed(text), Cow::Owned)
}

/// Whether a character can drive or spoof a terminal rather than being
/// ordinary text.
fn is_unsafe_terminal_char(character: char) -> bool {
    is_unsafe_display_char(character) && !matches!(character, '\n' | '\r' | '\t')
}

/// Expand every selected module into `directory`, one sanitised file per part,
/// printing the path of each file that was written to `out`.
///
/// Hardening: each file is created with `create_new`, so a pre-existing
/// regular file is never truncated — the writer falls through to the next
/// `unique_stem` suffix (`<stem>-2.txt`, …). A final path that already exists
/// as a symlink is refused with an operational error instead of being
/// followed. Only the final file path is checked: parent components of
/// `directory` are created with `create_dir_all` and are not inspected for
/// symlinks, so callers must pass a trustworthy destination.
///
/// A part that would cross `budget` is refused before its output file is
/// created, so a failed run leaves no empty placeholder behind; files written
/// for earlier parts remain.
fn extract_to_directory<W: Write>(
    capture: &Capture,
    indices: &[usize],
    limits: &CaptureLimits,
    budget: usize,
    directory: &Path,
    out: &mut W,
) -> Result<(), CliError> {
    std::fs::create_dir_all(directory).map_err(|error| {
        CliError::operational(format!(
            "cannot create directory {}: {error}",
            directory.display()
        ))
    })?;

    let mut used = HashSet::new();
    let mut stream = Stream::Open;
    let mut total = 0_usize;

    for &index in indices {
        let part = &capture.parts()[index];
        let text = capture.read(index, limits).map_err(|error| {
            CliError::operational(format!("cannot expand module {:?}: {error}", part.label()))
        })?;
        if !within_budget(total, text.text.len(), budget) {
            return Err(budget_exceeded(
                part.label(),
                budget,
                "earlier files remain in the destination directory",
            ));
        }
        total += text.text.len();
        let mut stem = unique_stem(part.label(), &mut used);
        let path = loop {
            let candidate = directory.join(format!("{stem}.txt"));
            if let Ok(metadata) = std::fs::symlink_metadata(&candidate)
                && metadata.file_type().is_symlink()
            {
                return Err(CliError::operational(format!(
                    "refusing to overwrite symlink {}",
                    candidate.display()
                )));
            }
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(mut file) => {
                    file.write_all(text.text.as_bytes()).map_err(|error| {
                        CliError::operational(format!(
                            "cannot write {}: {error}",
                            candidate.display()
                        ))
                    })?;
                    break candidate;
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    stem = unique_stem(part.label(), &mut used);
                }
                Err(error) => {
                    return Err(CliError::operational(format!(
                        "cannot write {}: {error}",
                        candidate.display()
                    )));
                }
            }
        };
        if stream == Stream::Open {
            let line = format!("{}\n", path.display());
            stream = write_bytes(out, line.as_bytes())?;
        }
    }

    if stream == Stream::Open {
        flush_output(out)?;
    }
    Ok(())
}

/// Derive the default `<capture-stem>.parts/` directory beside the capture.
fn default_parts_directory(capture: &Path) -> Result<PathBuf, CliError> {
    let Some(stem) = capture.file_stem() else {
        return Err(CliError::operational(format!(
            "cannot derive a parts directory from {}",
            capture.display()
        )));
    };
    let mut name = stem.to_os_string();
    name.push(".parts");
    Ok(capture.with_file_name(name))
}

/// Pick a file-name stem for `label` that has not been used yet.
///
/// The first part with a given sanitised label keeps the plain stem; later
/// collisions get a numeric suffix so `--all` never silently overwrites a file.
fn unique_stem(label: &str, used: &mut HashSet<String>) -> String {
    let base = sanitize(label);
    if used.insert(base.clone()) {
        return base;
    }
    // `u64` rather than `u32`: saturating at `u32::MAX` would regenerate the
    // same candidate forever once every suffix collided. At `u64` scale the
    // counter cannot realistically wrap before the directory runs out of
    // inodes.
    let mut counter = 2_u64;
    loop {
        let candidate = format!("{base}-{counter}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        counter += 1;
    }
}

/// Write to an output stream, treating a closed reader as a clean stop.
fn write_bytes<W: Write>(out: &mut W, bytes: &[u8]) -> Result<Stream, CliError> {
    match out.write_all(bytes) {
        Ok(()) => Ok(Stream::Open),
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(Stream::Closed),
        Err(error) => Err(CliError::operational(format!(
            "cannot write output: {error}"
        ))),
    }
}

/// Flush an output stream, treating a closed reader as a clean stop.
fn flush_output<W: Write>(out: &mut W) -> Result<Stream, CliError> {
    match out.flush() {
        Ok(()) => Ok(Stream::Open),
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(Stream::Closed),
        Err(error) => Err(CliError::operational(format!(
            "cannot flush output: {error}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::atomic::{AtomicU64, Ordering};

    use flate2::Compression;
    use flate2::write::ZlibEncoder;

    use crate::parser::codec;
    use crate::parser::scanner::{CLOSE_MARKER, OPEN_MARKER};

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn no_arguments_falls_through_to_the_gui() {
        assert_eq!(parse_args(&args(&[])).unwrap(), None);
    }

    #[test]
    fn bare_path_falls_through_to_the_gui() {
        assert_eq!(parse_args(&args(&["capture.rif"])).unwrap(), None);
        assert_eq!(parse_args(&args(&["/tmp/capture.rif"])).unwrap(), None);
    }

    #[test]
    fn leading_separator_falls_through_to_the_gui() {
        assert_eq!(parse_args(&args(&["--", "--list", "a.rif"])).unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_bare_path_falls_through_to_the_gui() {
        use std::os::unix::ffi::OsStringExt as _;
        let path = OsString::from_vec(vec![b'c', 0xff, b'.', b'r', b'i', b'f']);
        assert_eq!(parse_args(&[path]).unwrap(), None);
    }

    #[test]
    fn help_flags_are_recognised() {
        assert_eq!(parse_args(&args(&["--help"])).unwrap(), Some(Command::Help));
        assert_eq!(parse_args(&args(&["-h"])).unwrap(), Some(Command::Help));
    }

    #[test]
    fn version_flags_are_recognised() {
        assert_eq!(
            parse_args(&args(&["--version"])).unwrap(),
            Some(Command::Version)
        );
        assert_eq!(parse_args(&args(&["-V"])).unwrap(), Some(Command::Version));
    }

    #[test]
    fn list_parses_one_capture() {
        assert_eq!(
            parse_args(&args(&["--list", "a.rif"])).unwrap(),
            Some(Command::List {
                capture: PathBuf::from("a.rif"),
                json: false,
            })
        );
    }

    #[test]
    fn list_accepts_json() {
        assert_eq!(
            parse_args(&args(&["--list", "--json", "a.rif"])).unwrap(),
            Some(Command::List {
                capture: PathBuf::from("a.rif"),
                json: true,
            })
        );
        assert!(parse_args(&args(&["--list", "--json", "--json", "a.rif"])).is_err());
    }

    #[test]
    fn list_accepts_a_double_dash_before_a_dashed_path() {
        assert_eq!(
            parse_args(&args(&["--list", "--", "-dash.rif"])).unwrap(),
            Some(Command::List {
                capture: PathBuf::from("-dash.rif"),
                json: false,
            })
        );
    }

    #[test]
    fn list_rejects_missing_extra_and_unknown_arguments() {
        assert!(parse_args(&args(&["--list"])).is_err());
        assert!(parse_args(&args(&["--list", "a.rif", "b.rif"])).is_err());
        assert!(parse_args(&args(&["--list", "--bogus"])).is_err());
    }

    #[test]
    fn extract_module_parses_all_options() {
        assert_eq!(
            parse_args(&args(&[
                "--extract",
                "cap.rif",
                "--module",
                "ip/firewall",
                "--out",
                "parts",
            ]))
            .unwrap(),
            Some(Command::Extract(ExtractRequest {
                capture: PathBuf::from("cap.rif"),
                selection: Selection::Module("ip/firewall".to_owned()),
                destination: Destination::Directory(PathBuf::from("parts")),
                force_raw: false,
            }))
        );
    }

    #[test]
    fn extract_all_defaults_to_the_sibling_parts_directory() {
        assert_eq!(
            parse_args(&args(&["--extract", "cap.rif", "--all"])).unwrap(),
            Some(Command::Extract(ExtractRequest {
                capture: PathBuf::from("cap.rif"),
                selection: Selection::All,
                destination: Destination::DefaultDirectory,
                force_raw: false,
            }))
        );
    }

    #[test]
    fn extract_stdout_is_recognised() {
        assert_eq!(
            parse_args(&args(&[
                "--extract",
                "cap.rif",
                "--module",
                "log",
                "--stdout"
            ]))
            .unwrap(),
            Some(Command::Extract(ExtractRequest {
                capture: PathBuf::from("cap.rif"),
                selection: Selection::Module("log".to_owned()),
                destination: Destination::Stdout,
                force_raw: false,
            }))
        );
    }

    #[test]
    fn force_raw_requires_stdout() {
        assert_eq!(
            parse_args(&args(&[
                "--extract",
                "cap.rif",
                "--module",
                "log",
                "--stdout",
                "--force-raw"
            ]))
            .unwrap(),
            Some(Command::Extract(ExtractRequest {
                capture: PathBuf::from("cap.rif"),
                selection: Selection::Module("log".to_owned()),
                destination: Destination::Stdout,
                force_raw: true,
            }))
        );
        assert!(
            parse_args(&args(&["--extract", "cap.rif", "--all", "--force-raw"])).is_err(),
            "raw output only makes sense for --stdout"
        );
    }

    #[test]
    fn terminal_sanitizer_keeps_layout_controls_and_replaces_hazards() {
        let text = "line\u{1b}]52;c;clipboard\u{7}\nnext\tfield\r\u{202E}spoof\u{200B}word";
        let cleaned = sanitize_terminal(text);
        assert!(!cleaned.contains('\u{1b}'));
        assert!(!cleaned.contains('\u{7}'));
        assert!(!cleaned.contains('\u{202E}'));
        assert!(!cleaned.contains('\u{200B}'));
        assert!(cleaned.contains('\n'));
        assert!(cleaned.contains('\t'));
        assert!(cleaned.contains('\r'));
        assert_eq!(cleaned.matches('?').count(), 4);

        let clean = "plain\nlines\ttoo\r\n";
        assert!(matches!(sanitize_terminal(clean), Cow::Borrowed(_)));
    }

    #[test]
    fn extract_requires_a_selector() {
        assert!(parse_args(&args(&["--extract", "cap.rif"])).is_err());
    }

    #[test]
    fn extract_rejects_conflicting_and_duplicate_options() {
        assert!(parse_args(&args(&["--extract", "cap.rif", "--all", "--module", "log"])).is_err());
        assert!(
            parse_args(&args(&[
                "--extract",
                "cap.rif",
                "--all",
                "--stdout",
                "--out",
                "."
            ]))
            .is_err()
        );
        assert!(
            parse_args(&args(&[
                "--extract",
                "cap.rif",
                "--all",
                "--module",
                "a",
                "--module",
                "b"
            ]))
            .is_err()
        );
        assert!(
            parse_args(&args(&[
                "--extract",
                "cap.rif",
                "--out",
                "a",
                "--out",
                "b",
                "--all"
            ]))
            .is_err()
        );
    }

    #[test]
    fn extract_rejects_missing_values_and_unknown_options() {
        assert!(parse_args(&args(&["--extract", "cap.rif", "--all", "--out"])).is_err());
        assert!(parse_args(&args(&["--extract", "cap.rif", "--all", "--module"])).is_err());
        assert!(parse_args(&args(&["--extract", "cap.rif", "--all", "--bogus"])).is_err());
        assert!(parse_args(&args(&["--extract", "--all"])).is_err());
        // `--` ends option processing: `--all` after it is a second path.
        assert!(parse_args(&args(&["--extract", "--", "-cap.rif", "--all"])).is_err());
    }

    #[test]
    fn extract_accepts_a_double_dash_before_a_dashed_path() {
        assert_eq!(
            parse_args(&args(&["--extract", "--all", "--", "-cap.rif"])).unwrap(),
            Some(Command::Extract(ExtractRequest {
                capture: PathBuf::from("-cap.rif"),
                selection: Selection::All,
                destination: Destination::DefaultDirectory,
                force_raw: false,
            }))
        );
    }

    #[test]
    fn unknown_first_argument_is_not_a_command() {
        for value in ["--frobnicate", "-x", "--", "-"] {
            assert_eq!(parse_args(&args(&[value])).unwrap(), None, "{value}");
        }
    }

    #[test]
    fn sanitize_matches_the_workspace_rules() {
        assert_eq!(sanitize("/ip/firewall/filter"), "ip_firewall_filter");
        assert_eq!(sanitize("log"), "log");
        assert_eq!(sanitize("a\x00b\x1Fc"), "abc");
        assert_eq!(sanitize("name...   "), "name");
        assert_eq!(sanitize("  ___  "), "module");
        assert_eq!(sanitize("/"), "module");
        let long = "x".repeat(100);
        assert_eq!(sanitize(&long).chars().count(), 64);
        for reserved in ["CON", "con", "PRN", "AUX", "NUL", "COM1", "com9", "LPT1"] {
            assert_eq!(sanitize(reserved), "module", "{reserved}");
        }
        assert_eq!(sanitize("CON.txt"), "module");
        assert_ne!(sanitize("console"), "module");
    }

    #[test]
    fn unique_stem_disambiguates_collisions() {
        let mut used = HashSet::new();
        assert_eq!(unique_stem("log", &mut used), "log");
        assert_eq!(unique_stem("log", &mut used), "log-2");
        assert_eq!(unique_stem("log", &mut used), "log-3");
        // Two distinct labels can sanitise to the same stem.
        assert_eq!(unique_stem("/x", &mut used), "x");
        assert_eq!(unique_stem("\\x", &mut used), "x-2");
    }

    #[test]
    fn default_parts_directory_rejects_stemless_path() {
        assert!(default_parts_directory(Path::new("..")).is_err());
        assert!(default_parts_directory(Path::new("/")).is_err());
    }

    #[test]
    fn unique_stem_handles_sanitised_collisions() {
        let mut used = HashSet::new();
        let stems: Vec<String> = ["a/b", "a\\b", "a:b", "a*b"]
            .iter()
            .map(|label| unique_stem(label, &mut used))
            .collect();
        assert_eq!(stems, ["a_b", "a_b-2", "a_b-3", "a_b-4"]);
    }

    // ── End-to-end IO ────────────────────────────────────────────────────────

    /// A unique, self-cleaning directory under the system temp root.
    struct TempDir(PathBuf);

    /// Monotonic counter keeping temp names unique across parallel tests.
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);

    impl TempDir {
        fn new(name: &str) -> Self {
            let sequence = SEQUENCE.fetch_add(1, Ordering::SeqCst);
            let path = std::env::temp_dir().join(format!(
                "mikrotik-rif-cli-{}-{sequence}-{name}",
                std::process::id()
            ));
            let _previous = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("create temp directory");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _cleanup = std::fs::remove_dir_all(&self.0);
        }
    }

    fn deflate(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(bytes).expect("deflate the part body");
        encoder.finish().expect("finish the zlib stream")
    }

    fn encode_part(label: &[u8], body: &[u8]) -> Vec<u8> {
        let mut plain = label.to_vec();
        plain.push(0);
        plain.extend_from_slice(&deflate(body));
        codec::pack(&plain)
    }

    fn wrap(parts: &[Vec<u8>]) -> Vec<u8> {
        let mut source = Vec::new();
        for part in parts {
            source.extend_from_slice(OPEN_MARKER);
            source.push(b'\n');
            source.extend_from_slice(part);
            source.push(b'\n');
            source.extend_from_slice(CLOSE_MARKER);
            source.push(b'\n');
        }
        source
    }

    /// Write a capture with `parts` and return `(temp dir, capture path)`.
    fn capture_file(name: &str, parts: &[Vec<u8>]) -> (TempDir, PathBuf) {
        let dir = TempDir::new(name);
        let path = dir.path().join("capture.rif");
        std::fs::write(&path, wrap(parts)).expect("write capture");
        (dir, path)
    }

    #[test]
    fn list_reports_every_part_with_its_status() {
        let (_dir, path) = capture_file(
            "list",
            &[
                encode_part(b"alpha", b"hello\n"),
                // No NUL separator: indexed as an unreadable placeholder.
                codec::pack(b"no-separator"),
                encode_part(b"beta", b"bye\n"),
            ],
        );
        let mut output = Vec::new();
        list(&path, false, &mut output).expect("listing must succeed");
        let listing = String::from_utf8(output).expect("utf-8");
        let lines: Vec<&str> = listing.lines().collect();
        assert_eq!(lines.len(), 3, "{listing:?}");
        assert!(lines[0].starts_with("0\talpha\t"), "{listing:?}");
        assert!(lines[0].ends_with("\tok"), "{listing:?}");
        assert!(lines[1].contains("unreadable:"), "{listing:?}");
        assert!(lines[2].starts_with("0\tbeta\t"), "{listing:?}");
    }

    #[test]
    fn list_json_uses_the_part_index_not_the_duplicate_ordinal() {
        let (_dir, path) = capture_file(
            "list-json",
            &[
                encode_part(b"log", b"first\n"),
                encode_part(b"log", b"second\n"),
                encode_part(b"other", b"third\n"),
            ],
        );
        let mut output = Vec::new();
        list(&path, true, &mut output).expect("json listing must succeed");
        let document: serde_json::Value =
            serde_json::from_slice(&output).expect("output must be valid JSON");

        assert_eq!(document["schema"], 1);
        let parts = document["parts"].as_array().expect("parts array");
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0]["index"], 0);
        assert_eq!(parts[0]["ordinal"], 0);
        assert_eq!(parts[0]["label"], "log");
        assert_eq!(parts[0]["readable"], true);
        assert_eq!(parts[1]["index"], 1);
        assert_eq!(parts[1]["ordinal"], 1);
        assert_eq!(parts[2]["label"], "other");
        assert_eq!(parts[2]["ordinal"], 0);
        assert!(parts[0]["compressed_bytes"].as_u64().is_some());
        assert!(parts[0]["fault"].is_null());
    }

    #[test]
    fn list_rejects_a_file_without_parts() {
        let dir = TempDir::new("not-a-capture");
        let path = dir.path().join("random.bin");
        std::fs::write(&path, b"not a capture").expect("write");
        let mut output = Vec::new();
        assert!(list(&path, false, &mut output).is_err());
    }

    #[test]
    fn extract_module_by_label_writes_one_file() {
        let (dir, path) = capture_file(
            "extract-module",
            &[
                encode_part(b"alpha", b"hello\n"),
                encode_part(b"../evil", b"rules\n"),
            ],
        );
        let out_dir = dir.path().join("parts");
        let request = ExtractRequest {
            capture: path,
            selection: Selection::Module("../evil".to_owned()),
            destination: Destination::Directory(out_dir.clone()),
            force_raw: false,
        };
        let mut report = Vec::new();
        extract(&request, &mut report).expect("extract must succeed");
        // The path-traversal label is sanitised to `.._evil`.
        assert_eq!(
            std::fs::read_to_string(out_dir.join(".._evil.txt")).expect("file"),
            "rules\n"
        );
        assert!(String::from_utf8(report).unwrap().contains(".._evil.txt"));
    }

    #[test]
    fn extract_all_writes_each_readable_module_and_disambiguates_names() {
        let (dir, path) = capture_file(
            "extract-all",
            &[
                encode_part(b"dup", b"one\n"),
                encode_part(b"dup", b"two\n"),
                codec::pack(b"broken"),
            ],
        );
        let out_dir = dir.path().join("out");
        let request = ExtractRequest {
            capture: path,
            selection: Selection::All,
            destination: Destination::Directory(out_dir.clone()),
            force_raw: false,
        };
        let mut report = Vec::new();
        extract(&request, &mut report).expect("extract must succeed");
        assert_eq!(
            std::fs::read_to_string(out_dir.join("dup.txt")).unwrap(),
            "one\n"
        );
        assert_eq!(
            std::fs::read_to_string(out_dir.join("dup-2.txt")).unwrap(),
            "two\n"
        );
    }

    #[test]
    fn extract_stdout_writes_the_module_and_separates_multiple() {
        let (_dir, path) = capture_file(
            "extract-stdout",
            &[
                encode_part(b"alpha", b"hello\n"),
                encode_part(b"beta", b"bye\n"),
            ],
        );

        let single = ExtractRequest {
            capture: path.clone(),
            selection: Selection::Module("alpha".to_owned()),
            destination: Destination::Stdout,
            force_raw: false,
        };
        let mut output = Vec::new();
        extract(&single, &mut output).expect("stdout extract");
        assert_eq!(String::from_utf8(output).unwrap(), "hello\n");

        let all = ExtractRequest {
            capture: path,
            selection: Selection::All,
            destination: Destination::Stdout,
            force_raw: false,
        };
        let mut output = Vec::new();
        extract(&all, &mut output).expect("stdout extract all");
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("===== alpha [0] ====="), "{text:?}");
        assert!(text.contains("hello\n"), "{text:?}");
        assert!(text.contains("===== beta [0] ====="), "{text:?}");
        assert!(text.contains("bye\n"), "{text:?}");
    }

    // ── Aggregate extract budget ─────────────────────────────────────────────

    /// Two parts whose expanded bodies total exactly 16 bytes.
    fn exact_budget_capture() -> (TempDir, PathBuf) {
        capture_file(
            "budget-exact",
            &[
                encode_part(b"alpha", b"aaaaaaaa"),
                encode_part(b"beta", b"bbbbbbbb"),
            ],
        )
    }

    /// Three parts: the first two fill a 16-byte budget and the third would
    /// cross it.
    fn over_budget_capture() -> (TempDir, PathBuf) {
        capture_file(
            "budget-over",
            &[
                encode_part(b"alpha", b"aaaaaaaa"),
                encode_part(b"beta", b"bbbbbbbb"),
                encode_part(b"gamma", b"refused!"),
            ],
        )
    }

    #[test]
    fn extract_budget_allows_a_selection_that_fits_exactly() {
        let (dir, path) = exact_budget_capture();
        let out_dir = dir.path().join("parts");
        let request = ExtractRequest {
            capture: path,
            selection: Selection::All,
            destination: Destination::Directory(out_dir.clone()),
            force_raw: false,
        };
        let mut report = Vec::new();
        extract_with_budget(&request, &mut report, 16).expect("a total of exactly 16 bytes fits");
        assert_eq!(
            std::fs::read_to_string(out_dir.join("alpha.txt")).unwrap(),
            "aaaaaaaa"
        );
        assert_eq!(
            std::fs::read_to_string(out_dir.join("beta.txt")).unwrap(),
            "bbbbbbbb"
        );
    }

    #[test]
    fn extract_budget_refuses_the_part_that_would_exceed_it() {
        let (_dir, path) = over_budget_capture();
        let request = ExtractRequest {
            capture: path,
            selection: Selection::All,
            destination: Destination::Stdout,
            force_raw: false,
        };
        let mut output = Vec::new();
        let error = extract_with_budget(&request, &mut output, 16)
            .expect_err("the third part must be refused");
        let message = error.to_string();
        assert!(message.contains("16 bytes"), "{message}");
        assert!(message.contains("aggregate cap"), "{message}");
        assert!(message.contains("already written to stdout"), "{message}");
        // The refused part was never expanded into the stream.
        assert!(!String::from_utf8(output).unwrap().contains("refused!"));
    }

    #[test]
    fn extract_budget_stops_before_creating_the_refused_file() {
        let (dir, path) = over_budget_capture();
        let out_dir = dir.path().join("parts");
        let request = ExtractRequest {
            capture: path,
            selection: Selection::All,
            destination: Destination::Directory(out_dir.clone()),
            force_raw: false,
        };
        let mut report = Vec::new();
        let error = extract_with_budget(&request, &mut report, 16)
            .expect_err("the third part must be refused");
        assert!(
            error.to_string().contains("earlier files remain"),
            "{error}"
        );
        // Earlier files stay; the refused part leaves no empty placeholder.
        assert_eq!(
            std::fs::read_to_string(out_dir.join("alpha.txt")).unwrap(),
            "aaaaaaaa"
        );
        assert_eq!(
            std::fs::read_to_string(out_dir.join("beta.txt")).unwrap(),
            "bbbbbbbb"
        );
        assert!(
            !out_dir.join("gamma.txt").exists(),
            "the refused part must not create a file"
        );
    }

    #[test]
    fn extract_budget_stops_stdout_at_the_cap() {
        let (_dir, path) = over_budget_capture();
        let request = ExtractRequest {
            capture: path,
            selection: Selection::All,
            destination: Destination::Stdout,
            force_raw: false,
        };
        let mut output = Vec::new();
        let _error = extract_with_budget(&request, &mut output, 16).expect_err("budget exceeded");
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("aaaaaaaa"), "{text:?}");
        assert!(text.contains("bbbbbbbb"), "{text:?}");
        assert!(!text.contains("refused!"), "{text:?}");
        // The refused part must not even get a header.
        assert!(!text.contains("===== gamma"), "{text:?}");
    }

    #[test]
    fn extract_budget_message_names_the_production_cap() {
        let error = budget_exceeded(
            "log",
            MAX_EXTRACT_BYTES,
            "earlier output was already written to stdout",
        );
        let message = error.to_string();
        assert!(message.contains("1 GiB"), "{message}");
        assert!(message.contains("\"log\""), "{message}");
    }

    #[test]
    fn extract_refuses_more_files_than_the_cap_without_writing_any() {
        let (dir, path) = over_budget_capture();
        let out_dir = dir.path().join("parts");
        let request = ExtractRequest {
            capture: path,
            selection: Selection::All,
            destination: Destination::Directory(out_dir.clone()),
            force_raw: false,
        };
        let mut report = Vec::new();
        let error = extract_with_limits(&request, &mut report, 1 << 20, 2)
            .expect_err("three files exceed a two-file cap");
        let message = error.to_string();
        assert!(message.contains("at most 2 files"), "{message}");
        assert!(
            !out_dir.exists(),
            "the cap is checked before the destination is touched"
        );
        assert!(report.is_empty(), "no path was reported");
    }

    #[test]
    fn extract_file_cap_does_not_apply_to_stdout() {
        let (_dir, path) = over_budget_capture();
        let request = ExtractRequest {
            capture: path,
            selection: Selection::All,
            destination: Destination::Stdout,
            force_raw: false,
        };
        let mut output = Vec::new();
        extract_with_limits(&request, &mut output, 1 << 20, 2).expect("stdout writes no files");
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("refused!"), "{text:?}");
    }

    #[test]
    fn extract_file_cap_allows_exactly_the_limit() {
        let (dir, path) = over_budget_capture();
        let out_dir = dir.path().join("parts");
        let request = ExtractRequest {
            capture: path,
            selection: Selection::All,
            destination: Destination::Directory(out_dir.clone()),
            force_raw: false,
        };
        extract_with_limits(&request, &mut Vec::new(), 1 << 20, 3)
            .expect("three files fit a three-file cap");
        assert_eq!(
            std::fs::read_dir(&out_dir).unwrap().count(),
            3,
            "one file per module"
        );
    }

    #[test]
    fn extract_defaults_to_a_sibling_parts_directory() {
        let (dir, path) = capture_file("extract-default", &[encode_part(b"log", b"line\n")]);
        assert_eq!(
            default_parts_directory(&path).unwrap(),
            dir.path().join("capture.parts")
        );
        let request = ExtractRequest {
            capture: path,
            selection: Selection::Module("log".to_owned()),
            destination: Destination::DefaultDirectory,
            force_raw: false,
        };
        let mut report = Vec::new();
        extract(&request, &mut report).expect("extract");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("capture.parts").join("log.txt")).unwrap(),
            "line\n"
        );
    }

    #[test]
    fn missing_module_is_an_operational_error() {
        let (_dir, path) = capture_file("missing", &[encode_part(b"log", b"line\n")]);
        let request = ExtractRequest {
            capture: path,
            selection: Selection::Module("nope".to_owned()),
            destination: Destination::Stdout,
            force_raw: false,
        };
        let mut output = Vec::new();
        assert!(extract(&request, &mut output).is_err());
    }

    #[test]
    fn extract_never_truncates_a_preexisting_regular_file() {
        let (dir, path) = capture_file("no-truncate", &[encode_part(b"log", b"new\n")]);
        let out_dir = dir.path().join("out");
        std::fs::create_dir_all(&out_dir).expect("out dir");
        std::fs::write(out_dir.join("log.txt"), b"old\n").expect("sentinel");
        let request = ExtractRequest {
            capture: path,
            selection: Selection::Module("log".to_owned()),
            destination: Destination::Directory(out_dir.clone()),
            force_raw: false,
        };
        let mut report = Vec::new();
        extract(&request, &mut report).expect("extract must succeed");
        assert_eq!(
            std::fs::read_to_string(out_dir.join("log.txt")).unwrap(),
            "old\n",
            "pre-existing file must be preserved"
        );
        assert_eq!(
            std::fs::read_to_string(out_dir.join("log-2.txt")).unwrap(),
            "new\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn extract_refuses_to_follow_a_preplanted_symlink() {
        let (dir, path) = capture_file("no-symlink", &[encode_part(b"log", b"new\n")]);
        let out_dir = dir.path().join("out");
        std::fs::create_dir_all(&out_dir).expect("out dir");
        let victim = dir.path().join("victim.txt");
        std::fs::write(&victim, b"victim\n").expect("victim");
        std::os::unix::fs::symlink(&victim, out_dir.join("log.txt")).expect("symlink");
        let request = ExtractRequest {
            capture: path,
            selection: Selection::Module("log".to_owned()),
            destination: Destination::Directory(out_dir),
            force_raw: false,
        };
        let mut report = Vec::new();
        let error = extract(&request, &mut report).expect_err("symlink must be refused");
        assert!(error.to_string().contains("symlink"), "{error}");
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "victim\n");
    }

    #[test]
    fn hostile_labels_are_neutralised_on_stdout_paths() {
        let hostile = "alpha\n===== beta\x1b[2J";
        let (_dir, path) = capture_file(
            "hostile-label",
            &[
                encode_part(hostile.as_bytes(), b"evil\n"),
                encode_part(b"other", b"plain\n"),
            ],
        );
        let escaped = escape_label(hostile);
        assert!(!escaped.contains('\n'));
        assert!(!escaped.contains('\x1b'));

        let mut listing = Vec::new();
        list(&path, false, &mut listing).expect("listing must succeed");
        let listing = String::from_utf8(listing).expect("utf-8");
        assert_eq!(listing.lines().count(), 2, "{listing:?}");
        assert!(listing.contains(&escaped), "{listing:?}");
        assert!(!listing.contains('\x1b'), "{listing:?}");

        let request = ExtractRequest {
            capture: path,
            selection: Selection::All,
            destination: Destination::Stdout,
            force_raw: false,
        };
        let mut output = Vec::new();
        extract(&request, &mut output).expect("stdout extract");
        let text = String::from_utf8(output).expect("utf-8");
        assert!(text.contains(&escaped), "{text:?}");
        assert!(!text.contains('\x1b'), "{text:?}");
        // The escaped label keeps its inline `=====` run, but it sits
        // mid-line: only the two genuine headers start a line, so the
        // injected run cannot forge a header of its own.
        let header_lines = text
            .lines()
            .filter(|line| line.starts_with("====="))
            .count();
        assert_eq!(header_lines, 2, "{text:?}");
        assert!(text.contains("evil\n"), "body stays verbatim");
    }

    #[test]
    fn json_labels_round_trip_and_escape_terminal_hazards() {
        let hostile = "alpha\n===== beta\x1b[2J\u{202E}omega\u{200B}spoof";
        let (_dir, path) = capture_file(
            "hostile-json-label",
            &[encode_part(hostile.as_bytes(), b"evil\n")],
        );
        let mut output = Vec::new();
        list(&path, true, &mut output).expect("json listing");
        let rendered = String::from_utf8(output.clone()).expect("utf-8");
        assert!(!rendered.contains('\x1b'), "{rendered:?}");
        assert!(!rendered.contains('\u{202E}'), "{rendered:?}");
        assert!(!rendered.contains('\u{200B}'), "{rendered:?}");
        let document: serde_json::Value = serde_json::from_slice(&output).expect("JSON must parse");
        assert_eq!(document["parts"][0]["label"], hostile);
    }
}
