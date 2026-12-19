//! Launch diagnostics: the one-shot `--state-dump <path>` and
//! `--diagnostic-bundle`, the egui `consume_pending_dev_actions`
//! contract, the `--dev-protocol` file channel the shell
//! polls, the egui `poll_dev_protocol` contract, and the
//! debug banner, inspector, export dialog and
//! performance overlay the shell paints while
//! `--debug` stands, the egui `draw_debug_banner`,
//! `draw_debug_screen`, `draw_debug_export` and
//! `draw_debug_overlay` over the data this shell holds. All compile
//! into debug and test builds only; in a release build the
//! flags are inert, exactly as the egui stubs leave them, and
//! `--debug` writes structured logs alone.
//!
//! The dump is counts and mode only. Never names, titles, JIDs,
//! phone numbers or message bodies, so it is safe to attach to
//! a bug report or feed an agent. Beside the egui field set it
//! carries harness evidence counts (renders since launch and
//! the last one's age from `frame_probe`, dev-protocol polls
//! and answered polls and the last poll's age from here), so
//! two dumps taken seconds apart prove the idle repaint and
//! poll rates by their difference instead of an agent having
//! to take a quiet window on faith. The bundle is the shared
//! `core::debug::build_bundle` zip: redacted debug logs, the
//! in-app log ring as the timeline, the state summary, build
//! info and the latest crash report. Message bodies never ride
//! it: this shell keeps no trace ring with bodies to opt in.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::frame_probe;
use crate::i18n::{self, Locale};

/// Dev-protocol polls since launch, counted whether a
/// request stood or not: the state dump's idle poll
/// evidence. The shell polls on a 250 ms timer while
/// `--dev-protocol` stands, so a live channel reads about
/// four polls a second between two dumps and a dead timer
/// reads no movement at all.
static DEV_POLL_COUNT: AtomicU64 = AtomicU64::new(0);

/// Polls that produced a response, the answered subset.
static DEV_POLL_ANSWERED: AtomicU64 = AtomicU64::new(0);

/// Monotonic millisecond of the last poll, stored plus one
/// so zero reads as no poll yet.
static DEV_POLL_LAST_MS: AtomicU64 = AtomicU64::new(0);

/// Poll evidence for the state dump: polls, answered polls
/// and how long ago the last poll ran. `None` age means
/// the channel never polled, said plainly instead of a
/// zero that would read as a poll this instant.
fn dev_poll_evidence() -> (u64, u64, Option<u64>) {
    let last = DEV_POLL_LAST_MS.load(Ordering::Relaxed);
    let age = (last > 0).then(|| frame_probe::monotonic_ms().saturating_sub(last - 1));
    (
        DEV_POLL_COUNT.load(Ordering::Relaxed),
        DEV_POLL_ANSWERED.load(Ordering::Relaxed),
        age,
    )
}

/// The one-shot diagnostic flags a launch carried. Parsed in
/// `main` before the instance lock, consumed by the shell on
/// its first frame (the egui first-frame rule), then empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchDiagnostics {
    /// `--state-dump <path>`: write the JSON state dump here.
    pub state_dump: Option<PathBuf>,
    /// `--diagnostic-bundle`: export the bundle zip with no
    /// dialog and no bodies, ever.
    pub diagnostic_bundle: bool,
    /// `--debug` stood on the command line. The persisted
    /// Advanced choice turns logging on beside it but is not
    /// debug mode, the egui split.
    pub debug: bool,
    /// `--debug-overlay`: debug mode with the live
    /// performance overlay standing from the first frame,
    /// the egui QA hook. Implies debug, the egui rule.
    pub debug_overlay: bool,
    /// `--dev-protocol`: poll the local file channel in the
    /// data dir for JSON requests. Implies debug, the egui
    /// rule, so the log ring feeds the state answers.
    pub dev_protocol: bool,
}

/// Every name the dev protocol's `navigate` action accepts
/// and its `surfaces` action returns: the destinations this
/// shell paints, named as the state dump names them, plus
/// the search-family pages, the bug center overlay and
/// the debug inspector that stand on a destination of
/// their own. The app lock gate is not a navigate
/// target: the egui `locked` screen is the locked-chats
/// folder, a different surface, and no door here locks
/// the window for a file request.
pub const DEV_SURFACES: &[&str] = &[
    "chats",
    "calls",
    "status",
    "channels",
    "communities",
    "settings",
    "theme",
    "location",
    "media",
    "search",
    "archived",
    "starred",
    "labels",
    "about",
    "new-chat",
    "business",
    "connect",
    "bug-center",
    "debug",
];

impl LaunchDiagnostics {
    /// Parses the diagnostic flags out of a launch argv. Every
    /// other token is ignored here; the shell's other doors
    /// read their own flags. `--state-dump` takes the next
    /// token as its path, the egui rule, and a trailing flag
    /// with no token after it arms nothing.
    #[must_use]
    pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Self {
        let mut parsed = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--debug" => parsed.debug = true,
                "--debug-overlay" => {
                    parsed.debug = true;
                    parsed.debug_overlay = true;
                }
                "--dev-protocol" => {
                    parsed.dev_protocol = true;
                    parsed.debug = true;
                }
                "--diagnostic-bundle" => parsed.diagnostic_bundle = true,
                "--state-dump" => {
                    if let Some(path) = args.next() {
                        parsed.state_dump = Some(PathBuf::from(path));
                    }
                }
                _ => {}
            }
        }
        parsed
    }

    /// Whether a one-shot action still stands unconsumed.
    #[must_use]
    pub const fn pending(&self) -> bool {
        self.state_dump.is_some() || self.diagnostic_bundle
    }
}

/// The shell facts a state dump names, gathered by the shell
/// at consume time. Counts and mode only by construction:
/// there is no field a name, title or body could ride.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateSnapshot {
    /// The standing surface's stable egui screen name:
    /// the bug center overlay and the archived,
    /// starred and labels pages name themselves, never
    /// the destination standing under them.
    pub screen: &'static str,
    /// The standing theme choice's egui name (`Dark`,
    /// `Light` or `Auto` for follow-the-system), never
    /// the scheme it resolved to.
    pub theme: &'static str,
    /// List and conversation take turns full-width.
    pub single_pane: bool,
    /// The true 9:16 phone shape stands.
    pub portrait: bool,
    /// A conversation stands open in the pane.
    pub conversation_open: bool,
    /// The live shell, not the demo.
    pub live_mode: bool,
    /// The live shell runs a deterministic fake backend.
    /// Always false in the GPUI binary, which has no
    /// fake-backend door (batch 122, item 108); the field
    /// stands for the egui dump schema.
    pub fake_backend: bool,
    /// The egui `LinkStatus` variant name for the
    /// standing link (`Starting`, `WaitingQr`,
    /// `Linked`, `Lost` and the rest), payload-free:
    /// a ban code, a lost reason and a crash or
    /// failure message never ride the dump, because
    /// a reason can carry a server string. Demo
    /// reads `demo`, the egui no-session name.
    pub link_status: &'static str,
    /// A live session ended by logging out and no new
    /// session has started since, the egui `logged_out`
    /// latch the connect screen starts a fresh link from.
    pub logged_out: bool,
    /// `--debug` stood on the command line.
    pub debug_mode: bool,
    /// `--dev-protocol` stood on the command line.
    pub dev_protocol: bool,
    /// Chats in the standing snapshot.
    pub chats: usize,
    /// Unread total across those chats.
    pub unread_total: u64,
    /// The selected chat id, when one stands.
    pub selected_chat: Option<u64>,
    /// Messages loaded for the open chat, the egui
    /// count over its loaded messages: stream system
    /// rows carry none and an album carries its run.
    pub conversation_messages_loaded: usize,
    /// A toast stands.
    pub notice_present: bool,
    /// Entries in the in-app log ring.
    pub trace_entries: usize,
}

/// The machine-readable state dump, schema 1, the egui field
/// set over the facts this shell actually holds: no git or
/// target stamp, because this crate has no build script
/// minting them, rather than invented values. The harness
/// evidence counts stand beside the egui set, additive
/// only: an agent asserting the egui fields by name reads
/// them unchanged, and an agent proving idle behavior diffs
/// `frame_count` and `dev_poll_count` across two dumps and
/// reads the last-activity ages for how still the window
/// and the channel have been. A state answer over the dev
/// protocol counts its own poll and answer, so the numbers
/// include the request that asked.
#[must_use]
pub fn state_dump_json(snapshot: &StateSnapshot, version: &str) -> String {
    let (frame_count, last_frame_age_ms) = frame_probe::frame_evidence();
    let (dev_poll_count, dev_poll_answered, dev_poll_last_age_ms) = dev_poll_evidence();
    let dump = serde_json::json!({
        "schema": 1,
        "app": "WhatNext",
        "version": version,
        "screen": snapshot.screen,
        "theme": snapshot.theme,
        "single_pane": snapshot.single_pane,
        "portrait": snapshot.portrait,
        "conversation_open": snapshot.conversation_open,
        "live_mode": snapshot.live_mode,
        "fake_backend": snapshot.fake_backend,
        "link_status": snapshot.link_status,
        "logged_out": snapshot.logged_out,
        "debug_mode": snapshot.debug_mode,
        "dev_protocol": snapshot.dev_protocol,
        "chats": snapshot.chats,
        "unread_total": snapshot.unread_total,
        "selected_chat": snapshot.selected_chat,
        "conversation_messages_loaded": snapshot.conversation_messages_loaded,
        "notice_present": snapshot.notice_present,
        "trace_entries": snapshot.trace_entries,
        "frame_count": frame_count,
        "last_frame_age_ms": last_frame_age_ms,
        "dev_poll_count": dev_poll_count,
        "dev_poll_answered": dev_poll_answered,
        "dev_poll_last_age_ms": dev_poll_last_age_ms,
        "surfaces": DEV_SURFACES,
    });
    serde_json::to_string_pretty(&dump).unwrap_or_else(|_| "{}".to_owned())
}

/// One poll of the dev-protocol file channel under
/// `<data dir>/dev-protocol/`, the egui `poll_dev_protocol`
/// contract: the agent writes `request.json`
/// (`{"id": "...", "action": "...", ...}`), the handler
/// answers the action, and the response lands in
/// `response.json` through a renamed temp file, owner-only,
/// with the request consumed. An id that already answered
/// is left standing unanswered, the egui dedupe, so a
/// request the agent re-reads never runs twice; the next
/// request overwrites it. A request that is not JSON
/// answers the egui bad-request error under an empty id.
/// Returns whether a response was written, so the shell
/// notifies only when the channel actually moved. Every
/// call counts as a poll and every response-bound call as
/// answered, counted before the handler runs so a state
/// answer carries its own poll in the dump evidence; an
/// empty poll and a deduped id count as polls alone, which
/// is what makes the idle poll rate readable from outside.
pub fn poll_dev_protocol(
    dir: &Path,
    last_request: &mut Option<String>,
    mut handle: impl FnMut(&str, &serde_json::Value) -> Result<serde_json::Value, String>,
) -> bool {
    DEV_POLL_COUNT.fetch_add(1, Ordering::Relaxed);
    DEV_POLL_LAST_MS.store(frame_probe::monotonic_ms().saturating_add(1), Ordering::Relaxed);
    let request_path = dir.join("request").with_extension("json");
    let Ok(text) = std::fs::read_to_string(&request_path) else {
        return false;
    };
    let response = match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(request) => {
            let id = request["id"].as_str().unwrap_or("").to_owned();
            if !id.is_empty() && last_request.as_deref() == Some(&id) {
                return false;
            }
            *last_request = Some(id.clone());
            DEV_POLL_ANSWERED.fetch_add(1, Ordering::Relaxed);
            let action = request["action"].as_str().unwrap_or("");
            match handle(action, &request) {
                Ok(result) => serde_json::json!({"id": id, "ok": true, "result": result}),
                Err(message) => serde_json::json!({"id": id, "ok": false, "error": message}),
            }
        }
        Err(error) => {
            DEV_POLL_ANSWERED.fetch_add(1, Ordering::Relaxed);
            serde_json::json!({"id": "", "ok": false, "error": format!("bad request json: {error}")})
        }
    };
    let _ = std::fs::create_dir_all(dir);
    let response_path = dir.join("response").with_extension("json");
    let mut tmp = response_path.clone().into_os_string();
    tmp.push(".tmp");
    if write_private(Path::new(&tmp), response.to_string().as_bytes()).is_ok() {
        let _ = std::fs::rename(Path::new(&tmp), &response_path);
    }
    let _ = std::fs::remove_file(&request_path);
    true
}

/// One severity choice the inspector's live log viewer
/// offers. The id is the choice's stable focus stop id,
/// the element id its chip paints, and it never moves
/// with the wording: the label resolves through the
/// catalog in the caller's locale, so translating a
/// choice cannot strand the ring or rename its stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogSeverity {
    /// Stable focus stop and element id.
    pub id: &'static str,
    /// Catalog key for the painted label.
    pub label_key: &'static str,
    /// Highest rank the choice admits (`None` admits
    /// every level).
    pub max_rank: Option<u8>,
}

impl LogSeverity {
    /// The painted label in `locale`, the egui
    /// selectable label whole in English.
    #[must_use]
    pub fn label(self, locale: Locale) -> &'static str {
        i18n::t(self.label_key, locale)
    }
}

/// The severity choices in painted order, the egui five
/// whole: stable id, label key and rank ceiling apart,
/// so no locale wording ever feeds identity.
pub const LOG_SEVERITIES: [LogSeverity; 5] = [
    LogSeverity {
        id: "debug-log-severity-all",
        label_key: "debug.log_severity_all",
        max_rank: None,
    },
    LogSeverity {
        id: "debug-log-severity-error",
        label_key: "debug.log_severity_error",
        max_rank: Some(0),
    },
    LogSeverity {
        id: "debug-log-severity-warn",
        label_key: "debug.log_severity_warn",
        max_rank: Some(1),
    },
    LogSeverity {
        id: "debug-log-severity-info",
        label_key: "debug.log_severity_info",
        max_rank: Some(2),
    },
    LogSeverity {
        id: "debug-log-severity-debug",
        label_key: "debug.log_severity_debug",
        max_rank: Some(3),
    },
];

/// A section heading with an honest count: a capped list
/// says how much of the whole it shows instead of looking
/// complete, the egui `count_heading`, the capped line
/// resolving through the catalog in the caller's locale.
#[must_use]
pub fn count_heading(title: &str, shown: usize, total: usize, locale: Locale) -> String {
    if shown < total {
        i18n::tf(
            "debug.count_showing",
            locale,
            &[
                ("title", title),
                ("shown", &shown.to_string()),
                ("total", &total.to_string()),
            ],
        )
    } else {
        format!("{title} ({total})")
    }
}

/// The inspector's live log section over the standing ring
/// entries, the egui `draw_log_viewer` read: every entry
/// the severity and the substring admit counts in the
/// heading, the newest hundred paint newest first in the
/// egui line shape, and an empty match says so instead of
/// painting nothing. The substring reads the module target
/// and the message case-insensitively, the ring's own
/// `filtered` rule, so the two filters compose exactly as
/// they do in the egui viewer. Entries were redacted at
/// push, so no line here can carry a secret the ring did
/// not already scrub.
#[must_use]
pub fn inspector_log_lines(
    entries: &[core::debug::LogEntry],
    max_rank: Option<u8>,
    needle: &str,
    locale: Locale,
) -> (String, Vec<String>) {
    let needle = needle.to_ascii_lowercase();
    let matching: Vec<&core::debug::LogEntry> = entries
        .iter()
        .filter(|entry| max_rank.is_none_or(|rank| core::debug::level_rank(&entry.level) <= rank))
        .filter(|entry| {
            needle.is_empty()
                || entry.target.to_ascii_lowercase().contains(&needle)
                || entry.message.to_ascii_lowercase().contains(&needle)
        })
        .collect();
    let shown = matching.len().min(100);
    let heading =
        count_heading(i18n::t("debug.live_logs", locale), shown, matching.len(), locale);
    if matching.is_empty() {
        return (heading, vec![i18n::t("debug.no_log_entries", locale).to_owned()]);
    }
    let lines = matching
        .iter()
        .rev()
        .take(shown)
        .map(|entry| {
            format!("#{} {:<5} {} {}", entry.seq, entry.level, entry.target, entry.message)
        })
        .collect();
    (heading, lines)
}

/// FPS (from the mean) and p95 frame time in ms over the
/// ring, the egui `frame_stats`. An empty ring reads
/// (0, 0): no frames measured yet.
#[must_use]
pub fn frame_stats(frames: &[f32]) -> (f32, f32) {
    // Only measured frames count: a non-finite or
    // non-positive sample is no measurement, and one
    // stray value must not poison the mean or the p95.
    let mut sorted: Vec<f32> =
        frames.iter().copied().filter(|frame| frame.is_finite() && *frame > 0.0).collect();
    if sorted.is_empty() {
        return (0.0, 0.0);
    }
    // Scaled sum: huge finite samples must not
    // overflow the mean to infinity and read 0 fps.
    let count = sorted.len() as f32;
    let mean = sorted.iter().map(|frame| frame / count).sum::<f32>();
    let fps = if mean > 0.0 && (1000.0 / mean).is_finite() {
        (1000.0 / mean).min(1_000_000.0)
    } else {
        0.0
    };
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let idx = ((sorted.len() as f32 * 0.95).ceil() as usize).saturating_sub(1);
    (fps, sorted[idx.min(sorted.len() - 1)])
}

/// Human bytes for the overlay: B, KiB, MiB, GiB at one
/// decimal, the egui `format_bytes`.
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit = unit.saturating_add(1);
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Resident set size of this process. Linux reads VmRSS
/// from /proc; other platforms report `None` and the
/// overlay shows "n/a" instead of inventing a number, the
/// egui `resident_bytes`.
#[must_use]
pub fn resident_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        parse_vmrss(&status)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Parses the VmRSS line (kB) out of /proc/self/status
/// text, the egui `parse_vmrss`.
#[cfg(any(target_os = "linux", test))]
#[must_use]
pub fn parse_vmrss(status: &str) -> Option<u64> {
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return Some(kb.saturating_mul(1024));
        }
    }
    None
}

/// Size of a database file plus its `-wal`/`-shm`
/// sidecars, the egui `file_family_bytes`.
#[must_use]
pub fn file_family_bytes(path: &Path) -> u64 {
    let mut total = std::fs::metadata(path).map_or(0, |m| m.len());
    for suffix in ["-wal", "-shm"] {
        let side = path.with_file_name(format!(
            "{}{suffix}",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        total = total.saturating_add(std::fs::metadata(side).map_or(0, |m| m.len()));
    }
    total
}

/// The performance overlay's three stat lines under its
/// graph, the egui `draw_debug_overlay` wording whole:
/// frame p95 and fps over the measured ring against the
/// 16.7 ms budget (an empty ring says so), resident
/// memory and archive size with "n/a" where the platform
/// or the slot gives no number, and the backend event
/// rate beside the pending queue depth. Every number is
/// measured by the caller; nothing here invents one.
#[must_use]
pub fn overlay_lines(
    frames: &[f32],
    rss: Option<u64>,
    archive: Option<u64>,
    event_rate: f32,
    queued: usize,
    locale: Locale,
) -> [String; 3] {
    let (fps, p95) = frame_stats(frames);
    // The count names the measured frames the stats
    // stand on, never the raw ring length.
    let measured =
        frames.iter().filter(|frame| frame.is_finite() && **frame > 0.0).count();
    [
        if measured == 0 {
            i18n::t("debug.overlay_frame_none", locale).to_owned()
        } else {
            i18n::tf(
                "debug.overlay_frame",
                locale,
                &[
                    ("p95", &format!("{p95:.1}")),
                    ("fps", &format!("{fps:.0}")),
                    ("measured", &measured.to_string()),
                ],
            )
        },
        i18n::tf(
            "debug.overlay_memory",
            locale,
            &[
                ("rss", &rss.map_or_else(|| "n/a".to_owned(), format_bytes)),
                (
                    "archive",
                    &archive.map_or_else(|| "n/a".to_owned(), format_bytes),
                ),
            ],
        ),
        i18n::tf(
            "debug.overlay_backend",
            locale,
            &[
                ("rate", &format!("{event_rate:.1}")),
                ("queued", &queued.to_string()),
            ],
        ),
    ]
}

/// The export dialog's contents paragraph, the egui
/// `draw_debug_export` wording whole in the caller's
/// locale: every member it names is a member
/// `export_bundle` writes, and the no-upload rule is the
/// bundle's own.
#[must_use]
pub fn export_dialog_contents(locale: Locale) -> &'static str {
    i18n::t("debug.export_contents", locale)
}

/// The export dialog's timeline line over the timeline
/// this shell holds: the in-app log ring `export_bundle`
/// writes as the timeline, which carries no message body
/// to opt in, so the line says none stands instead of
/// offering the egui bodies checkbox over data nothing
/// records.
#[must_use]
pub fn export_timeline_line(entries: usize, locale: Locale) -> String {
    i18n::tf(
        "debug.export_timeline",
        locale,
        &[("entries", &entries.to_string())],
    )
}

/// Entries standing in the timeline the bundle writes,
/// the log ring's own count for the export dialog.
#[must_use]
pub fn timeline_entry_count() -> usize {
    core::debug::log_ring()
        .lock()
        .map(|ring| ring.filtered(None, "", usize::MAX).len())
        .unwrap_or_default()
}

/// Writes a file owner-only on Unix (state dumps and bundles
/// carry session shape), the egui `write_private`: 0600 from
/// creation, not a chmod after a default-permissions write,
/// so the bytes never sit readable while the write flies.
///
/// # Errors
/// The parent folder or the file itself could not be written.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    use std::io::Write as _;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    file.write_all(bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// The in-app log ring as timeline JSON. Entries were redacted
/// at push and the bundle builder scrubs again; no message
/// body exists in this ring to include or exclude.
fn timeline_json() -> String {
    let entries = core::debug::log_ring()
        .lock()
        .map(|ring| ring.filtered(None, "", usize::MAX))
        .unwrap_or_default();
    let rows: Vec<serde_json::Value> = entries
        .iter()
        .map(|entry| {
            serde_json::json!({
                "seq": entry.seq,
                "level": entry.level,
                "target": entry.target,
                "message": entry.message,
            })
        })
        .collect();
    serde_json::to_string_pretty(&rows).unwrap_or_else(|_| "[]".to_owned())
}

/// The latest crash report under `crashes/`, if any: the
/// newest `crash-<unix>-<pid>-<n>.json` file, whose name
/// sorts chronologically. The folder also holds the bug
/// center's `seen` dismissal marker (and its temp
/// sibling mid-write), which sorts after every report, so
/// taking the folder's last file whole would bundle the
/// marker's timestamp where the dialog promises the latest
/// crash report the moment a crash was ever dismissed.
/// The pick walks newest first to the first file that
/// still parses as a report, the core `latest_report`
/// rule the bug center reads by: the crash writer writes
/// its file in place, so a run that died mid-write (or a
/// full disk) leaves a torn newest file, and bundling
/// that torn text, or no crash member at all when it
/// cannot even be read, would hide the older report the
/// bug center still lists behind a dialog that promises
/// the latest one. The member is the parsed report
/// scrubbed and serialized again, never the file text
/// whole: a crash file is not trusted as already
/// redacted just because it stands on disk (an older
/// build, a panic hook that could not name the home
/// directory, a file placed by hand), the core
/// `read_from` rule, and the raw text would also carry
/// any field outside the report format into a bundle
/// the dialog offers for sharing. Every string field
/// takes the display scrub the bug center's copy and
/// report actions already run, so the home prefix,
/// secret shapes and phone-like runs leave here the
/// same way they leave there; the bundle builder's
/// secret scrub then runs over the result as before.
fn latest_crash_report(dir: &Path) -> Option<String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("crash-") && name.ends_with(".json"))
        })
        .collect();
    files.sort();
    files.iter().rev().find_map(|path| {
        let text = std::fs::read_to_string(path).ok()?;
        let mut report = serde_json::from_str::<core::crash::CrashReport>(&text).ok()?;
        let scrub = core::crash::scrub_for_display;
        report.app_version = scrub(&report.app_version);
        report.os = scrub(&report.os);
        report.arch = scrub(&report.arch);
        report.panic_message = scrub(&report.panic_message);
        report.location = report.location.as_deref().map(scrub);
        report.backtrace = scrub(&report.backtrace);
        report.thread = report.thread.as_deref().map(scrub);
        report.subsystem = report.subsystem.as_deref().map(scrub);
        serde_json::to_string_pretty(&report).ok()
    })
}

/// Exports the diagnostic bundle zip under
/// `<data dir>/debug/whatnext-debug-bundle.zip`, the egui
/// path, and returns where it landed. Debug logs are the
/// daily appender files (`whatnext-debug.log.<date>`), the
/// name the prune rule already corrected to; an extension
/// check would select none of them. The write lands through
/// a sibling temp file renamed over the target, owner-only
/// on Unix, so a reader never sees a half-written bundle.
///
/// # Errors
/// The bundle could not be built or written; the message is
/// the egui toast wording's tail.
pub fn export_bundle(
    data_dir: &Path,
    state_summary_json: String,
    version: &str,
) -> Result<PathBuf, String> {
    let dir = data_dir.join("debug");
    let _ = std::fs::create_dir_all(&dir);
    let mut logs: Vec<(String, String)> = Vec::new();
    if let Ok(read) = std::fs::read_dir(&dir) {
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("whatnext-debug.log") {
                if let Ok(text) = std::fs::read_to_string(entry.path()) {
                    logs.push((name, text));
                }
            }
        }
    }
    logs.sort();
    let crash = latest_crash_report(&data_dir.join("crashes"));
    let inputs = core::debug::BundleInputs {
        timeline_json: timeline_json(),
        logs,
        build_info: format!("WhatNext {version}\ndebug mode bundle"),
        crash_report: crash,
        state_summary_json,
    };
    let bytes = core::debug::build_bundle(&inputs).map_err(|error| error.to_string())?;
    let path = dir.join("whatnext-debug-bundle.zip");
    let tmp = dir.join("whatnext-debug-bundle.zip.tmp");
    write_private(&tmp, &bytes).map_err(|error| error.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|error| error.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> StateSnapshot {
        StateSnapshot {
            screen: "chats",
            theme: "Dark",
            single_pane: false,
            portrait: false,
            conversation_open: true,
            live_mode: false,
            fake_backend: false,
            link_status: "demo",
            logged_out: true,
            debug_mode: true,
            dev_protocol: true,
            chats: 3,
            unread_total: 7,
            selected_chat: Some(2),
            conversation_messages_loaded: 11,
            notice_present: false,
            trace_entries: 5,
        }
    }

    #[test]
    fn launch_flags_parse_the_egui_spellings() {
        let parsed = LaunchDiagnostics::parse(
            ["--demo", "--state-dump", "/tmp/dump.json", "--diagnostic-bundle", "--dev-protocol"]
                .map(str::to_owned),
        );
        // The dev protocol implies debug, the egui rule.
        assert!(
            parsed.debug && parsed.dev_protocol && parsed.diagnostic_bundle && parsed.pending()
        );
        assert_eq!(parsed.state_dump.as_deref(), Some(Path::new("/tmp/dump.json")));
        // A trailing --state-dump with no path arms nothing,
        // and a plain launch stands empty.
        assert!(!LaunchDiagnostics::parse(["--state-dump".to_owned()]).pending());
        assert_eq!(LaunchDiagnostics::parse(Vec::<String>::new()), LaunchDiagnostics::default());
        // The overlay hook implies debug and arms no
        // one-shot, the egui rule.
        let overlay = LaunchDiagnostics::parse(["--debug-overlay".to_owned()]);
        assert!(overlay.debug && overlay.debug_overlay && !overlay.pending());
    }

    #[test]
    fn overlay_lines_measure_and_say_na_honestly() {
        // An empty ring and no platform numbers say so
        // instead of painting placeholders.
        assert_eq!(
            overlay_lines(&[], None, None, 0.0, 0, Locale::En),
            [
                "frame: no frames measured yet",
                "memory n/a \u{b7} archive n/a",
                "backend events 0.0/s \u{b7} queued 0",
            ]
        );
        // Ninety-four 10 ms frames and six 50 ms spikes:
        // the p95 lands on a spike, fps reads the mean.
        let mut frames = vec![10.0; 94];
        frames.extend([50.0; 6]);
        let lines =
            overlay_lines(&frames, Some(1536), Some(2 * 1024 * 1024), 2.5, 3, Locale::En);
        assert_eq!(
            lines[0],
            "frame p95 50.0 ms \u{b7} 81 fps over 100 frames \u{b7} budget 16.7 ms"
        );
        assert_eq!(lines[1], "memory 1.5 KiB \u{b7} archive 2.0 MiB");
        assert_eq!(lines[2], "backend events 2.5/s \u{b7} queued 3");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(frame_stats(&[]), (0.0, 0.0));
        assert_eq!(frame_stats(&[f32::NAN, f32::INFINITY, -1.0, 0.0]), (0.0, 0.0));
        assert_eq!(frame_stats(&[10.0, f32::NAN]), (100.0, 10.0));
        assert_eq!(
            overlay_lines(&[f32::NAN], None, None, 0.0, 0, Locale::En)[0],
            "frame: no frames measured yet"
        );
        // The VmRSS parse reads kB into bytes and refuses
        // a status text without the line.
        assert_eq!(parse_vmrss("Name:\tx\nVmRSS:\t  2048 kB\n"), Some(2048 * 1024));
        assert_eq!(parse_vmrss("Name:\tx\n"), None);
        // The archive family counts the database and its
        // sidecars, a missing file counting nothing.
        let dir =
            std::env::temp_dir().join(format!("whatnext-gpui-overlay-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("archive");
        std::fs::write(&db, [0u8; 100]).unwrap();
        std::fs::write(dir.join("archive-wal"), [0u8; 10]).unwrap();
        assert_eq!(file_family_bytes(&db), 110);
        assert_eq!(file_family_bytes(&dir.join("missing")), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn state_dump_carries_counts_not_content() {
        let dump: serde_json::Value =
            serde_json::from_str(&state_dump_json(&snapshot(), "0.2.0")).unwrap();
        assert_eq!(dump["schema"], 1);
        assert_eq!(dump["app"], "WhatNext");
        assert_eq!(dump["screen"], "chats");
        assert_eq!(dump["chats"], 3);
        assert_eq!(dump["unread_total"], 7);
        assert_eq!(dump["selected_chat"], 2);
        assert_eq!(dump["conversation_messages_loaded"], 11);
        assert_eq!(dump["trace_entries"], 5);
        assert!(dump["surfaces"].as_array().is_some_and(|rows| !rows.is_empty()));
        assert_eq!(dump["dev_protocol"], true);
        assert_eq!(dump["logged_out"], true);
        // The harness evidence stands as counts and ages
        // alone: numbers, or null where nothing has
        // happened yet, never a name or a body.
        for count in ["frame_count", "dev_poll_count", "dev_poll_answered"] {
            assert!(dump[count].is_u64(), "{count} stands as a count");
        }
        for age in ["last_frame_age_ms", "dev_poll_last_age_ms"] {
            assert!(dump[age].is_u64() || dump[age].is_null(), "{age} stands as an age");
        }
        assert!(
            dump["dev_poll_answered"].as_u64() <= dump["dev_poll_count"].as_u64(),
            "answered polls never outnumber polls"
        );
        // No field a name, title, JID or body could ride, and
        // no invented git or target stamp.
        for absent in ["git", "target", "name", "title", "jid", "body"] {
            assert!(dump.get(absent).is_none(), "{absent} must not stand in the dump");
        }
    }

    #[test]
    fn state_dump_key_set_is_the_egui_schema_minus_the_stamps() {
        // The documented schema 1 contract: the egui
        // field set whole minus the git and target
        // stamps this crate does not mint, plus the
        // harness evidence counts. A field the egui dump
        // carries and this one drops (the `logged_out`
        // latch stood missing) breaks every agent
        // asserting it by name, so the key set is locked
        // exact, additions included.
        let dump: serde_json::Value =
            serde_json::from_str(&state_dump_json(&snapshot(), "0.2.0")).unwrap();
        let mut keys: Vec<&str> = dump.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "app",
                "chats",
                "conversation_messages_loaded",
                "conversation_open",
                "debug_mode",
                "dev_poll_answered",
                "dev_poll_count",
                "dev_poll_last_age_ms",
                "dev_protocol",
                "fake_backend",
                "frame_count",
                "last_frame_age_ms",
                "link_status",
                "live_mode",
                "logged_out",
                "notice_present",
                "portrait",
                "schema",
                "screen",
                "selected_chat",
                "single_pane",
                "surfaces",
                "theme",
                "trace_entries",
                "unread_total",
                "version",
            ]
        );
    }

    #[test]
    fn dev_protocol_channel_answers_dedupes_and_consumes() {
        let dir =
            std::env::temp_dir().join(format!("whatnext-gpui-dev-protocol-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let request = dir.join("request").with_extension("json");
        let response = dir.join("response").with_extension("json");
        let mut last = None;
        // The poll evidence counts this test's five polls
        // and three answers below; read as deltas with a
        // floor, because the counters are process-wide and
        // a parallel test may poll beside this one.
        let (polls_before, answered_before, _) = dev_poll_evidence();
        // No request standing: the poll moves nothing.
        assert!(!poll_dev_protocol(&dir, &mut last, |_, _| {
            panic!("no request, no handler call")
        }));
        std::fs::write(&request, r#"{"id": "1", "action": "state"}"#).unwrap();
        assert!(poll_dev_protocol(&dir, &mut last, |action, _| {
            assert_eq!(action, "state");
            Ok(serde_json::json!({"screen": "chats"}))
        }));
        assert!(!request.exists(), "the request is consumed");
        let answered: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&response).unwrap()).unwrap();
        assert_eq!(answered["id"], "1");
        assert_eq!(answered["ok"], true);
        assert_eq!(answered["result"]["screen"], "chats");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&response).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // The same id again stands unanswered, the egui
        // dedupe, until a new id overwrites it.
        std::fs::write(&request, r#"{"id": "1", "action": "state"}"#).unwrap();
        assert!(!poll_dev_protocol(&dir, &mut last, |_, _| {
            panic!("a duplicate id never runs twice")
        }));
        assert!(request.exists());
        // A handler error and a bad request both answer
        // ok false with the named error, and consume.
        std::fs::write(&request, r#"{"id": "2", "action": "bogus"}"#).unwrap();
        assert!(poll_dev_protocol(&dir, &mut last, |action, _| {
            Err(format!("unknown action {action}"))
        }));
        let refused: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&response).unwrap()).unwrap();
        assert_eq!(refused["ok"], false);
        assert_eq!(refused["error"], "unknown action bogus");
        std::fs::write(&request, "not json").unwrap();
        assert!(poll_dev_protocol(&dir, &mut last, |_, _| {
            panic!("bad json never reaches the handler")
        }));
        let bad: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&response).unwrap()).unwrap();
        assert_eq!(bad["id"], "");
        assert_eq!(bad["ok"], false);
        assert!(bad["error"].as_str().is_some_and(|e| e.starts_with("bad request json")));
        assert!(!request.exists());
        // Every surface the channel names is unique, the
        // inspector stands listed now that it paints, and
        // the gate stays unlisted.
        let mut seen = std::collections::HashSet::new();
        for name in DEV_SURFACES {
            assert!(seen.insert(*name), "duplicate surface {name}");
        }
        assert!(!DEV_SURFACES.contains(&"lock") && DEV_SURFACES.contains(&"debug"));
        // Five polls stood (empty, answered, deduped,
        // refused, bad json) and three of them answered:
        // the empty and deduped polls count as polls
        // alone, which is the idle rate an agent diffs.
        let (polls_after, answered_after, last_age) = dev_poll_evidence();
        assert!(polls_after - polls_before >= 5);
        assert!(answered_after - answered_before >= 3);
        assert!(last_age.is_some(), "the last poll stamps its age");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn inspector_log_lines_filter_cap_and_count_honestly() {
        let entry = |seq: u64, level: &str| core::debug::LogEntry {
            seq,
            level: level.to_owned(),
            target: "shell".to_owned(),
            message: format!("line {seq}"),
        };
        let entries: Vec<_> =
            (1..=105).map(|seq| entry(seq, if seq % 5 == 0 { "error" } else { "info" })).collect();
        // All admits every entry; the newest hundred paint
        // newest first and the heading says what it caps.
        let (heading, lines) = inspector_log_lines(&entries, None, "", Locale::En);
        assert_eq!(heading, "Live logs (showing 100 of 105)");
        assert_eq!(lines.len(), 100);
        assert_eq!(lines[0], "#105 error shell line 105");
        assert_eq!(lines[99], "#6 info  shell line 6");
        // Error admits the severe rank alone.
        let (heading, lines) = inspector_log_lines(&entries, Some(0), "", Locale::En);
        assert_eq!(heading, "Live logs (21)");
        assert!(lines.iter().all(|line| line.contains(" error ")));
        // The substring reads target and message
        // case-insensitively and composes with the
        // severity: "LINE 10" admits the entries whose
        // message carries it (10 and 100 to 105), and
        // Error narrows those to the three severe ones.
        let (heading, lines) = inspector_log_lines(&entries, None, "LINE 10", Locale::En);
        assert_eq!(heading, "Live logs (7)");
        assert_eq!(lines[0], "#105 error shell line 105");
        let (heading, lines) = inspector_log_lines(&entries, Some(0), "line 10", Locale::En);
        assert_eq!(heading, "Live logs (3)");
        assert!(lines.iter().all(|line| line.contains(" error ")));
        let (heading, _) = inspector_log_lines(&entries, None, "SHELL", Locale::En);
        assert_eq!(heading, "Live logs (showing 100 of 105)");
        let (heading, lines) = inspector_log_lines(&entries, None, "no such text", Locale::En);
        assert_eq!(heading, "Live logs (0)");
        assert_eq!(lines, ["(no log entries match)"]);
        // An empty match says so under a zero heading.
        let (heading, lines) = inspector_log_lines(&[], None, "", Locale::En);
        assert_eq!(heading, "Live logs (0)");
        assert_eq!(lines, ["(no log entries match)"]);
        // The severity choices are the egui five, in
        // order, with identity apart from wording: the
        // ids and rank ceilings stand in both locales,
        // only the labels resolve per locale.
        assert_eq!(
            LOG_SEVERITIES.map(|severity| severity.id),
            [
                "debug-log-severity-all",
                "debug-log-severity-error",
                "debug-log-severity-warn",
                "debug-log-severity-info",
                "debug-log-severity-debug",
            ]
        );
        assert_eq!(
            LOG_SEVERITIES.map(|severity| severity.max_rank),
            [None, Some(0), Some(1), Some(2), Some(3)]
        );
        assert_eq!(
            LOG_SEVERITIES.map(|severity| severity.label(Locale::En)),
            ["All", "Error", "Warn+", "Info+", "Debug+"]
        );
        assert_eq!(
            LOG_SEVERITIES.map(|severity| severity.label(Locale::Id)),
            ["Semua", "Error", "Peringatan+", "Info+", "Debug+"]
        );
    }

    #[test]
    fn export_dialog_wording_names_the_bundle_members() {
        // The contents paragraph is the egui wording
        // whole, and every member it names is one the
        // bundle test below finds in the zip.
        for member in [
            "redacted debug logs",
            "event timeline (JSON)",
            "state summary (counts and mode only, no names or bodies)",
            "app/build info",
            "latest crash report",
            "nothing is uploaded anywhere",
        ] {
            assert!(
                export_dialog_contents(Locale::En).contains(member),
                "{member} stands named"
            );
        }
        assert_eq!(
            export_timeline_line(7, Locale::En),
            "Timeline right now: 7 entries, none carrying a message body."
        );
        assert_eq!(
            export_timeline_line(0, Locale::En),
            "Timeline right now: 0 entries, none carrying a message body."
        );
    }

    fn crash_json(message: &str, timestamp_unix: i64) -> String {
        serde_json::json!({
            "app_version": "test",
            "os": "linux",
            "arch": "x86_64",
            "timestamp_unix": timestamp_unix,
            "panic_message": message,
            "location": null,
            "backtrace": "frame one",
        })
        .to_string()
    }

    #[test]
    fn bundle_exports_daily_logs_state_and_crash_owner_only() {
        let dir =
            std::env::temp_dir().join(format!("whatnext-gpui-diagnostics-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let debug = dir.join("debug");
        std::fs::create_dir_all(&debug).unwrap();
        std::fs::create_dir_all(dir.join("crashes")).unwrap();
        std::fs::write(debug.join("whatnext-debug.log.2026-12-12"), "daily log line").unwrap();
        std::fs::write(debug.join("unrelated.txt"), "not a log").unwrap();
        std::fs::write(
            dir.join("crashes").join("crash-100-1-0.json"),
            crash_json("bundle crash", 100),
        )
        .unwrap();
        // The dismissal marker sorts after every report;
        // it must never stand in for the crash itself.
        std::fs::write(dir.join("crashes").join("seen"), "100").unwrap();
        let path = export_bundle(&dir, state_dump_json(&snapshot(), "0.2.0"), "0.2.0").unwrap();
        assert_eq!(path, debug.join("whatnext-debug-bundle.zip"));
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..2], b"PK", "the bundle is a zip");
        let text = String::from_utf8_lossy(&bytes);
        for member in [
            "timeline.json",
            "state-summary.json",
            "build-info.txt",
            "logs/whatnext-debug.log.2026-12-12",
            "crash-report.txt",
        ] {
            assert!(text.contains(member), "{member} stands in the bundle");
        }
        assert!(!text.contains("unrelated.txt"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // The dump write itself is owner-only and creates parents.
        let dump_path = dir.join("nested").join("dump.json");
        write_private(&dump_path, b"{}").unwrap();
        assert_eq!(std::fs::read_to_string(&dump_path).unwrap(), "{}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&dump_path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn latest_crash_report_skips_marker_and_torn_files() {
        let dir =
            std::env::temp_dir().join(format!("whatnext-gpui-crash-pick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // No report yet: the marker alone bundles nothing.
        std::fs::write(dir.join("seen"), "200").unwrap();
        std::fs::write(dir.join("seen").with_extension("tmp"), "200").unwrap();
        assert_eq!(latest_crash_report(&dir), None);
        // The newest report wins over the older one and
        // over both marker spellings, which sort after it.
        // The pick is the parsed report serialized again,
        // so the checks read its fields, not the file text.
        let picked = |dir: &Path| {
            serde_json::from_str::<core::crash::CrashReport>(
                &latest_crash_report(dir).expect("a report stands"),
            )
            .unwrap()
        };
        let older = crash_json("older crash", 100);
        let newest = crash_json("newest crash", 200);
        std::fs::write(dir.join("crash-100-1-0.json"), &older).unwrap();
        std::fs::write(dir.join("crash-200-1-0.json"), &newest).unwrap();
        assert_eq!(picked(&dir).panic_message, "newest crash");
        assert_eq!(picked(&dir).timestamp_unix, 200);
        // A torn newest file, the crash writer dying
        // mid-write, and an unreadable one after it both
        // fall back to the newest report that still
        // parses, the bug center rule, instead of
        // bundling torn text or no crash at all.
        std::fs::write(dir.join("crash-300-1-0.json"), "{\"app_version\":").unwrap();
        assert_eq!(picked(&dir).panic_message, "newest crash");
        std::fs::write(dir.join("crash-400-1-0.json"), [0xff, 0xfe]).unwrap();
        assert_eq!(picked(&dir).panic_message, "newest crash");
        // A report file is not trusted as already
        // redacted: a secret shape in a known field is
        // scrubbed on the way into the bundle and a field
        // outside the report format never rides it, where
        // the raw file text would have carried both into
        // a bundle offered for sharing.
        let planted = serde_json::json!({
            "app_version": "test",
            "os": "linux",
            "arch": "x86_64",
            "timestamp_unix": 500,
            "panic_message": "boom sk-plantedsecret42",
            "location": null,
            "backtrace": "frame one",
            "chat_body": "private words",
        })
        .to_string();
        std::fs::write(dir.join("crash-500-1-0.json"), &planted).unwrap();
        let bundled = latest_crash_report(&dir).expect("a report stands");
        assert!(!bundled.contains("plantedsecret42"), "the secret is scrubbed");
        assert!(bundled.contains("sk-***"), "the scrub leaves its marker");
        assert!(!bundled.contains("private words"), "no unknown field rides");
        assert!(!bundled.contains("chat_body"), "no unknown field rides");
        assert_eq!(picked(&dir).timestamp_unix, 500);
        // A missing folder reads as no report, never an error.
        assert_eq!(latest_crash_report(&dir.join("missing")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
