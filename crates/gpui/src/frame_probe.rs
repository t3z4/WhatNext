//! Opt-in frame cadence and idle probe for a real window.
//!
//! Set `WHATNEXT_GPUI_FRAME_PROBE_SECS=<seconds>` and launch the
//! binary in a window: the shell render path calls [`tick`] once
//! per frame, the probe keeps requesting animation frames so the
//! window repaints continuously, and after the requested span it
//! prints `frame_probe_*` lines (frame count, presented cadence,
//! interval percentiles, viewport) and exits the process. The
//! exit is deliberate: this is a measurement harness, not an app
//! feature, and a deterministic stop keeps the numbers tied to
//! the span that was asked for.
//!
//! Add `WHATNEXT_GPUI_FRAME_PROBE_IDLE=1` for the idle measure
//! instead: the probe requests nothing, so the frames it counts
//! are the repaints the shell chose on its own while nobody
//! touched it, and a watchdog thread prints the same summary
//! and exits when the span ends even if no further frame ever
//! arrives. A window that truly idles reads few frames, an fps
//! near zero and one long max interval; a shell that keeps
//! repainting or polling itself awake reads a steady cadence
//! nobody asked for. The cadence mode alone could never show
//! that, because forcing animation frames manufactures the
//! very repaint rate it reports.
//!
//! What the interval measures: render-start to render-start on
//! the main thread, so it covers element build, layout, paint,
//! scene encoding, GPU submission and the wait for the next
//! display tick. It is a presented-cadence number, not a pure
//! GPU execution time, and it says nothing about which adapter
//! painted the window; the host probe (adapter name, `/dev/dri`,
//! driver) has to be recorded beside it before anyone calls a
//! run GPU proof. Without the env var the probe requests
//! nothing and exits nothing; [`tick`] still counts the frame
//! in two relaxed atomics, so the diagnostics state dump can
//! carry frame evidence (renders since launch, age of the
//! last one) for a run nobody armed the probe on. Two state
//! dumps taken seconds apart then prove the idle repaint rate
//! by their difference, counts only, like the rest of the dump.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use gpui::Window;

/// Env var that arms the probe, in whole or fractional seconds.
pub const PROBE_ENV: &str = "WHATNEXT_GPUI_FRAME_PROBE_SECS";

/// Env var that switches an armed probe to the idle measure:
/// no requested animation frames, natural repaints only.
pub const IDLE_ENV: &str = "WHATNEXT_GPUI_FRAME_PROBE_IDLE";

/// Intervals that start inside this span after the first frame
/// are warmup (first paint, atlas upload, font load) and stay
/// out of the percentiles.
const WARMUP: Duration = Duration::from_millis(500);

/// Renders since launch, counted whether the probe is armed
/// or not: the state dump's frame evidence.
static FRAME_COUNT: AtomicU64 = AtomicU64::new(0);

/// Monotonic millisecond of the last render, stored plus one
/// so zero reads as no frame yet.
static LAST_FRAME_MS: AtomicU64 = AtomicU64::new(0);

/// The monotonic clock the harness stamps share, started at
/// first use so ages are process-relative, never wall time.
pub(crate) fn monotonic_ms() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    let epoch = *EPOCH.get_or_init(Instant::now);
    u64::try_from(epoch.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Frame evidence for the state dump: renders since launch
/// and how long ago the last one started. `None` age means
/// no frame has rendered yet, said plainly instead of a
/// zero that would read as a frame this instant.
#[must_use]
pub fn frame_evidence() -> (u64, Option<u64>) {
    let frames = FRAME_COUNT.load(Ordering::Relaxed);
    let last = LAST_FRAME_MS.load(Ordering::Relaxed);
    let age = (last > 0).then(|| monotonic_ms().saturating_sub(last - 1));
    (frames, age)
}

struct Probe {
    span: Duration,
    idle: bool,
    started: Option<Instant>,
    last: Option<Instant>,
    frames: u64,
    intervals_ms: Vec<f64>,
    viewport: (f32, f32),
    reported: bool,
}

/// The idle switch reads `1` or `true`; anything else, an
/// unset var included, keeps the cadence measure, so a stray
/// value never silently changes what a run measured.
fn parse_idle(raw: Option<&str>) -> bool {
    matches!(raw, Some("1" | "true"))
}

fn probe() -> Option<&'static Mutex<Probe>> {
    static PROBE: OnceLock<Option<Mutex<Probe>>> = OnceLock::new();
    PROBE
        .get_or_init(|| {
            let raw = std::env::var(PROBE_ENV).ok()?;
            let secs: f64 = raw.parse().ok()?;
            if !secs.is_finite() || secs <= 0.0 {
                return None;
            }
            // A finite span past the duration range
            // refuses to arm instead of panicking.
            let span = Duration::try_from_secs_f64(secs).ok()?;
            Some(Mutex::new(Probe {
                span,
                idle: parse_idle(std::env::var(IDLE_ENV).ok().as_deref()),
                started: None,
                last: None,
                frames: 0,
                intervals_ms: Vec::new(),
                viewport: (0.0, 0.0),
                reported: false,
            }))
        })
        .as_ref()
}

/// Percentile of an ascending-sorted slice, nearest-rank.
fn percentile(sorted_ms: &[f64], pct: f64) -> f64 {
    if sorted_ms.is_empty() {
        return 0.0;
    }
    let rank = (pct / 100.0 * sorted_ms.len() as f64).ceil() as usize;
    sorted_ms[rank.clamp(1, sorted_ms.len()) - 1]
}

/// Summary lines for one finished probe run. Pure so the math
/// is unit-tested without a window. The mode line stands
/// first, so a pasted report can never be read as the other
/// measure: cadence fps is the rate the probe forced, idle
/// fps is the repaint rate the shell chose on its own.
fn summary(
    idle: bool,
    frames: u64,
    elapsed: Duration,
    intervals_ms: &[f64],
    viewport: (f32, f32),
) -> String {
    // A stray non-finite interval would poison the
    // mean and every percentile past it; only real
    // frame gaps enter the summary.
    let mut sorted: Vec<f64> = intervals_ms
        .iter()
        .copied()
        .filter(|ms| ms.is_finite() && *ms >= 0.0)
        .collect();
    sorted.sort_by(f64::total_cmp);
    // Scaled sum: huge finite gaps must not overflow
    // the mean to infinity.
    let count = sorted.len() as f64;
    let mean = if sorted.is_empty() {
        0.0
    } else {
        sorted.iter().map(|ms| ms / count).sum::<f64>()
    };
    let fps = if elapsed.as_secs_f64() > 0.0 { frames as f64 / elapsed.as_secs_f64() } else { 0.0 };
    format!(
        "frame_probe_mode={}\n\
         frame_probe_frames={frames}\n\
         frame_probe_elapsed_s={:.3}\n\
         frame_probe_fps={fps:.2}\n\
         frame_probe_interval_mean_ms={mean:.3}\n\
         frame_probe_interval_median_ms={:.3}\n\
         frame_probe_interval_p95_ms={:.3}\n\
         frame_probe_interval_p99_ms={:.3}\n\
         frame_probe_interval_max_ms={:.3}\n\
         frame_probe_samples={}\n\
         frame_probe_viewport={}x{}",
        if idle { "idle" } else { "cadence" },
        elapsed.as_secs_f64(),
        percentile(&sorted, 50.0),
        percentile(&sorted, 95.0),
        percentile(&sorted, 99.0),
        sorted.last().copied().unwrap_or(0.0),
        sorted.len(),
        viewport.0,
        viewport.1,
    )
}

/// Claims the one report a probe run prints, so the idle
/// watchdog and a late frame past the span can never both
/// print and race the exit. The caller holds the lock; the
/// summary is built under it and printed after it drops.
fn claim_report(probe: &mut Probe, elapsed: Duration) -> Option<String> {
    if probe.reported {
        return None;
    }
    probe.reported = true;
    Some(summary(probe.idle, probe.frames, elapsed, &probe.intervals_ms, probe.viewport))
}

fn print_and_exit(report: &str) -> ! {
    println!("{report}");
    use std::io::Write;
    let _ = std::io::stdout().flush();
    std::process::exit(0);
}

/// The idle watchdog: a truly idle window renders no frame
/// at the span end for [`tick`] to report from, so a thread
/// sleeps the span out and reports whatever frames stood.
/// It starts on the first frame, the earliest the probe can
/// know a window exists; a launch that never paints its
/// first frame is a startup failure, not an idle reading,
/// and stays for the launch harness to catch.
fn spawn_idle_watchdog(probe: &'static Mutex<Probe>, span: Duration) {
    std::thread::spawn(move || {
        std::thread::sleep(span);
        let report = {
            let mut probe = probe.lock().expect("frame probe lock");
            let elapsed = probe.started.map_or(span, |started| started.elapsed());
            claim_report(&mut probe, elapsed)
        };
        if let Some(report) = report {
            print_and_exit(&report);
        }
    });
}

/// One render-path tick. Always counts the frame for the
/// state dump evidence; beyond that, no-op unless the probe
/// env var armed it. Armed cadence requests the next
/// animation frame; armed idle requests nothing and lets
/// the watchdog close the span. Either way the span end
/// prints the summary and exits.
pub fn tick(window: &mut Window) {
    FRAME_COUNT.fetch_add(1, Ordering::Relaxed);
    LAST_FRAME_MS.store(monotonic_ms().saturating_add(1), Ordering::Relaxed);
    let Some(probe) = probe() else { return };
    // The idle measure requests nothing: that absence is
    // the measurement, so the request stands outside the
    // lock and only on the cadence path.
    if !probe.lock().expect("frame probe lock").idle {
        window.request_animation_frame();
    }
    let now = Instant::now();
    let viewport = window.viewport_size();
    let viewport = (f32::from(viewport.width), f32::from(viewport.height));
    let (finished, watchdog) = {
        let mut probe = probe.lock().expect("frame probe lock");
        let first = probe.started.is_none();
        let started = *probe.started.get_or_insert(now);
        if let Some(last) = probe.last {
            // Warmup trims first-paint noise from the
            // cadence percentiles; idle keeps every gap,
            // because the still stretch after the first
            // frame is the evidence itself and trimming
            // it would report a quiet window as no data.
            if probe.idle || last.duration_since(started) >= WARMUP {
                probe.intervals_ms.push(now.duration_since(last).as_secs_f64() * 1000.0);
            }
        }
        probe.last = Some(now);
        probe.viewport = viewport;
        probe.frames = bump_frames(probe.frames);
        let elapsed = now.duration_since(started);
        let finished = if elapsed >= probe.span && probe.frames >= 2 {
            claim_report(&mut probe, elapsed)
        } else {
            None
        };
        let watchdog = (first && probe.idle).then_some(probe.span);
        (finished, watchdog)
    };
    if let Some(span) = watchdog {
        spawn_idle_watchdog(probe, span);
    }
    if let Some(report) = finished {
        print_and_exit(&report);
    }
}

fn bump_frames(frames: u64) -> u64 {
    frames.saturating_add(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_uses_nearest_rank() {
        let sorted: Vec<f64> = (1..=100).map(f64::from).collect();
        assert_eq!(percentile(&sorted, 50.0), 50.0);
        assert_eq!(percentile(&sorted, 95.0), 95.0);
        assert_eq!(percentile(&sorted, 99.0), 99.0);
        assert_eq!(percentile(&[], 95.0), 0.0);
    }

    #[test]
    fn summary_reports_cadence_and_percentiles() {
        let report =
            summary(false, 601, Duration::from_secs(10), &[16.0, 17.0, 33.0], (1280.0, 800.0));
        assert!(report.starts_with("frame_probe_mode=cadence\n"));
        assert!(report.contains("frame_probe_frames=601"));
        assert!(report.contains("frame_probe_fps=60.10"));
        assert!(report.contains("frame_probe_interval_median_ms=17.000"));
        assert!(report.contains("frame_probe_interval_max_ms=33.000"));
        assert!(report.contains("frame_probe_samples=3"));
        assert!(report.contains("frame_probe_viewport=1280x800"));
    }

    #[test]
    fn idle_summary_reads_as_natural_repaints_only() {
        // Three natural repaints across a ten second idle
        // span, one of them after a long still gap: the
        // fps reads near zero and the max interval carries
        // the still stretch, where a shell polling itself
        // awake would read a steady cadence instead.
        let report = summary(true, 3, Duration::from_secs(10), &[250.0, 9_000.0], (1280.0, 800.0));
        assert!(report.starts_with("frame_probe_mode=idle\n"));
        assert!(report.contains("frame_probe_frames=3"));
        assert!(report.contains("frame_probe_fps=0.30"));
        assert!(report.contains("frame_probe_interval_max_ms=9000.000"));
        assert!(report.contains("frame_probe_samples=2"));
        // No frame past the first: the watchdog report
        // still stands, with no samples invented.
        let still = summary(true, 1, Duration::from_secs(10), &[], (1280.0, 800.0));
        assert!(still.contains("frame_probe_fps=0.10"));
        assert!(still.contains("frame_probe_samples=0"));
        assert!(still.contains("frame_probe_interval_max_ms=0.000"));
        // Only the two named spellings arm the idle
        // measure; a stray value keeps cadence.
        assert!(parse_idle(Some("1")));
        assert!(parse_idle(Some("true")));
        assert!(!parse_idle(Some("0")));
        assert!(!parse_idle(Some("yes")));
        assert!(!parse_idle(None));
    }

    #[test]
    fn report_claims_once_between_watchdog_and_late_frame() {
        let mut probe = Probe {
            span: Duration::from_secs(10),
            idle: true,
            started: None,
            last: None,
            frames: 1,
            intervals_ms: Vec::new(),
            viewport: (1280.0, 800.0),
            reported: false,
        };
        let first = claim_report(&mut probe, Duration::from_secs(10));
        assert!(first.is_some_and(|report| report.contains("frame_probe_mode=idle")));
        assert_eq!(claim_report(&mut probe, Duration::from_secs(11)), None);
    }

    #[test]
    fn frame_count_saturates_at_the_ceiling() {
        assert_eq!(bump_frames(u64::MAX), u64::MAX);
        assert_eq!(bump_frames(41), 42);
    }
}
