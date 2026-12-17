//! Self-update workers for the GPUI shell: the egui updater
//! (`crates/app/src/update.rs`) ported without its UI glue.
//!
//! The shell asks GitHub for the latest WhatNext release,
//! compares it with its own version, and, only when the user
//! clicks, downloads the asset for this platform, verifies it
//! against the release's signed checksums, and swaps it in
//! place of the running binary. Windows is the exception: its
//! only release asset is the per-user installer, so the
//! verified installer is launched instead of swapped in, and
//! the app exits so the installer can replace it. All
//! comparison, parsing, verification, and swap logic lives in
//! `core::update`; this module is the HTTP and file glue, and
//! every function here blocks, so the shell runs them on the
//! background executor.
//!
//! Copies installed by a system package manager (a `.deb` or
//! `.rpm` under a system prefix) are never overwritten: the
//! dialog points at the release page instead, and the download
//! worker re-checks the install kind itself so a system
//! package cannot be overwritten by accident.
//!
//! Failures stay typed end to end through the platform
//! [`UpdateFailure`], each sentence resolving in the
//! caller's locale through the catalog's
//! `about_page.failure_*` keys: a checksum mismatch, a signature
//! refusal, a network failure, and "no download for this
//! platform" stay distinguishable in the UI state instead of
//! collapsing into one another. Nothing here ever reports an
//! update installed before the swap (or the installer staging)
//! has actually happened, a refused staging leaves no
//! unverified download behind in the updates folder, and a
//! previously verified staged file keeps its name until its
//! replacement has passed verification.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use core::update::{InstallKind, ReleaseAsset, ReleaseInfo, UpdateError};

use crate::i18n::{self, Locale};
use crate::platform::{UpdateErrorKind, UpdateFailure};

/// GitHub API endpoint for the newest stable release, the
/// egui updater's endpoint over the shared repo constant.
fn latest_release_url() -> String {
    format!("https://api.github.com/repos/{}/releases/latest", core::crash::GITHUB_REPO)
}

/// Human-facing release page for manual downloads.
#[must_use]
pub fn release_page_url() -> String {
    format!("https://github.com/{}/releases/latest", core::crash::GITHUB_REPO)
}

/// Where this copy of the app lives, and whether the app may
/// replace it. An AppImage reports the image file through the
/// `APPIMAGE` variable (the running path itself is a read-only
/// mount); anything else uses the executable path.
///
/// The environment variable is only trusted when it names a
/// path that actually exists and is a file, and the named file
/// must also prove it is an AppImage of this app: an ELF
/// carrying the AppImage type-2 marker, or the very file the
/// OS says is running. A stale or hostile `APPIMAGE` must not
/// get to decide which file an update overwrites; anything
/// else falls back to the executable path.
#[must_use]
pub fn install_location() -> (PathBuf, InstallKind) {
    let path = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty() && p.is_file() && is_own_appimage(p))
        .or_else(|| std::env::current_exe().ok())
        .unwrap_or_else(|| PathBuf::from("whatnext"));
    let kind = core::update::classify_install_path(&path);
    (path, kind)
}

/// Whether `path` is plausibly this app's own AppImage: the
/// running executable itself, or an ELF file carrying the
/// AppImage type-2 marker (`AI\x02` at offset 8). Anything
/// else (another program's binary, a script, a random file)
/// is not a swap target this app may overwrite.
fn is_own_appimage(path: &Path) -> bool {
    if let Ok(exe) = std::env::current_exe() {
        if let (Ok(a), Ok(b)) = (std::fs::canonicalize(path), std::fs::canonicalize(&exe)) {
            if a == b {
                return true;
            }
        }
    }
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let mut head = [0u8; 16];
    if f.read_exact(&mut head).is_err() {
        return false;
    }
    head[0..4] == [0x7f, b'E', b'L', b'F'] && head[8..11] == [0x41, 0x49, 0x02]
}

/// Removes the `.old` backup a previous successful swap left
/// next to the binary. Called once at startup; failure is
/// silent because the backup doubles as a manual rollback
/// copy.
pub fn cleanup_stale_backup() {
    let (path, _) = install_location();
    let backup = core::update::backup_path_for(&path);
    if backup.exists() {
        let _ = std::fs::remove_file(backup);
    }
}

/// True when the staged update target is the Windows
/// installer, which the finish action launches (and then
/// exits) rather than a swapped-in binary to restart into.
/// Decided from the staged file name, the same name the
/// download was verified under.
#[must_use]
pub fn target_is_installer(target: Option<&Path>) -> bool {
    target
        .and_then(|path| path.file_name())
        .is_some_and(|name| core::update::is_installer_asset(&name.to_string_lossy()))
}

/// The sentence for a staged target that could not be started.
/// The two targets fail in opposite states: a swapped-in
/// binary is installed and only the restart failed, while an
/// installer that never spawned installed nothing and this
/// copy is still running, so Install now can simply be tried
/// again.
#[must_use]
pub fn launch_failure_message(target: &Path, locale: Locale) -> &'static str {
    if target_is_installer(Some(target)) {
        i18n::t("about_page.failure_installer_launch_failed", locale)
    } else {
        i18n::t("about_page.failure_restart_failed", locale)
    }
}

/// The offered version when `release` is newer than the
/// running build, else `None`. An unparseable own version
/// refuses the comparison: nothing is offered on a guess, the
/// egui rule.
#[must_use]
pub fn offered_version(release: &ReleaseInfo, current: &str) -> Option<String> {
    let current = core::update::Version::parse(current)?;
    release.version.is_newer_than(&current).then(|| release.version.to_string())
}

/// Live download progress, shared between the download worker
/// (which records each chunk) and the shell (which folds it
/// into the platform state on a timer). Byte counters only;
/// the fraction rule lives in the platform module.
#[derive(Debug, Default)]
pub struct UpdateProgress {
    received: AtomicU64,
}

impl UpdateProgress {
    /// Records the bytes received so far (the worker's running
    /// total, stored after each written chunk).
    fn record(&self, received: u64) {
        self.received.store(received, Ordering::Relaxed);
    }

    /// The bytes received so far.
    #[must_use]
    pub fn received(&self) -> u64 {
        self.received.load(Ordering::Relaxed)
    }
}

/// Turns a transport failure into a typed failure with a
/// sentence a person can act on.
fn network_failure(e: &ureq::Error, locale: Locale) -> UpdateFailure {
    let message = match e {
        ureq::Error::Timeout(_) => {
            i18n::t("about_page.failure_net_timeout", locale).to_owned()
        }
        ureq::Error::StatusCode(code) => i18n::tf(
            "about_page.failure_net_status",
            locale,
            &[("code", &code.to_string())],
        ),
        _ => i18n::t("about_page.failure_net_unreachable", locale).to_owned(),
    };
    UpdateFailure::new(UpdateErrorKind::Network, message)
}

/// A core update error as the platform failure the dialog
/// speaks, keeping the kind distinct per cause.
fn failure_from(e: UpdateError, locale: Locale) -> UpdateFailure {
    match e {
        UpdateError::BadReleaseData => UpdateFailure::new(
            UpdateErrorKind::BadReleaseData,
            i18n::t("about_page.failure_bad_release_data", locale),
        ),
        UpdateError::UntrustedAssetUrl => UpdateFailure::new(
            UpdateErrorKind::UntrustedAsset,
            i18n::t("about_page.failure_untrusted_asset", locale),
        ),
        UpdateError::ChecksumMismatch { .. } => UpdateFailure::new(
            UpdateErrorKind::Checksum,
            i18n::t("about_page.failure_checksum_mismatch", locale),
        ),
        UpdateError::BadChecksumFile => UpdateFailure::new(
            UpdateErrorKind::BadChecksumFile,
            i18n::t("about_page.failure_checksum_unreadable", locale),
        ),
        UpdateError::NoAssetForPlatform => UpdateFailure::new(
            UpdateErrorKind::NoAsset,
            i18n::t("about_page.failure_no_asset", locale),
        ),
        UpdateError::SizeMismatch { .. } => UpdateFailure::new(
            UpdateErrorKind::Size,
            i18n::t("about_page.failure_size_mismatch", locale),
        ),
        UpdateError::Io(_) => UpdateFailure::new(
            UpdateErrorKind::Io,
            i18n::t("about_page.failure_file_operation", locale),
        ),
    }
}

/// A short-lived HTTP agent with update-friendly timeouts.
/// HTTPS only, so a plaintext `http://` asset URL (or a
/// redirect down to one) is refused by the transport itself,
/// on top of the URL validation in `core::update`.
fn http_agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .https_only(true)
        .user_agent(concat!("WhatNext/", env!("CARGO_PKG_VERSION")))
        .build()
        .new_agent()
}

/// Largest `SHA256SUMS` body the updater will read. The real
/// file lists a handful of assets and is about a kilobyte;
/// 64 KiB is generous headroom, and anything larger is
/// refused instead of being buffered whole.
const MAX_SHA256SUMS_BYTES: u64 = 64 * 1024;
/// Cap for the latest-release answer. The release document is
/// a few tens of kilobytes; the cap keeps a broken or hostile
/// endpoint from making the check buffer an unbounded body,
/// matching the checksum fetch below.
const MAX_RELEASE_BYTES: u64 = 1024 * 1024;

/// One update check, blocking; the caller runs it off the UI
/// thread. The egui worker's shape: HTTPS only, a 30 second
/// budget, a capped answer, parsed by the shared
/// `core::update` release parser.
pub fn check_latest_release_blocking(locale: Locale) -> Result<ReleaseInfo, UpdateFailure> {
    let agent = http_agent(Duration::from_secs(30));
    let mut response = agent
        .get(&latest_release_url())
        .call()
        .map_err(|e| network_failure(&e, locale))?;
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_RELEASE_BYTES)
        .read_to_string()
        .map_err(|_| failure_from(UpdateError::BadReleaseData, locale))?;
    ReleaseInfo::parse(&body).map_err(|e| failure_from(e, locale))
}

/// Runs one blocking worker body behind a panic guard: a
/// worker panic reports as a typed stopped failure, never
/// strands the phase it was settling or takes the app down,
/// the egui worker rule for both the check and the download.
fn guard_worker<T>(
    work: impl FnOnce() -> Result<T, UpdateFailure>,
    stopped: &'static str,
) -> Result<T, UpdateFailure> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err(UpdateFailure::new(UpdateErrorKind::WorkerStopped, stopped)))
}

/// One update check, panic-guarded; the shell runs it on the
/// background executor.
pub fn check_latest_release(locale: Locale) -> Result<ReleaseInfo, UpdateFailure> {
    guard_worker(
        || check_latest_release_blocking(locale),
        i18n::t("about_page.failure_check_stopped", locale),
    )
}

/// The three assets a download needs, selected from a release
/// before any byte moves: this platform's binary (or the
/// Windows installer), the checksums, and their signature. A
/// release missing any of them is refused here with its own
/// kind, so the shell can fail the offer honestly instead of
/// starting a download that can never verify.
#[derive(Debug)]
pub struct DownloadPlan {
    /// The asset for this OS and architecture.
    pub asset: ReleaseAsset,
    /// The `SHA256SUMS` asset.
    pub sums_asset: ReleaseAsset,
    /// The `SHA256SUMS.sig` asset.
    pub sig_asset: ReleaseAsset,
}

/// The refusal for an asset with no declared size: without
/// one the download cannot be checked safely, the egui
/// `failure_size_unknown` wording.
fn size_unknown_failure(locale: Locale) -> UpdateFailure {
    UpdateFailure::new(
        UpdateErrorKind::Size,
        i18n::t("about_page.failure_size_unknown", locale),
    )
}

/// Selects the download plan for an OS/architecture pair from
/// a release, or the typed refusal when the release cannot
/// serve this platform verifiably. An asset with no declared
/// size is refused here too, after the checksums and their
/// signature in the egui preflight order, so the offer fails
/// typed instead of entering the downloading phase for a
/// download the worker would refuse before its first byte.
pub fn download_plan(
    release: &ReleaseInfo,
    os: &str,
    arch: &str,
    locale: Locale,
) -> Result<DownloadPlan, UpdateFailure> {
    let asset = release
        .asset_for(os, arch)
        .cloned()
        .ok_or_else(|| failure_from(UpdateError::NoAssetForPlatform, locale))?;
    let sums_asset = release.asset(core::update::SHA256SUMS_ASSET).cloned().ok_or_else(|| {
        UpdateFailure::new(
            UpdateErrorKind::BadChecksumFile,
            i18n::t("about_page.failure_no_checksum_file", locale),
        )
    })?;
    let sig_asset =
        release.asset(core::update::SHA256SUMS_SIG_ASSET).cloned().ok_or_else(|| {
            UpdateFailure::new(
                UpdateErrorKind::SignatureInvalid,
                i18n::t("about_page.failure_unsigned_release", locale),
            )
        })?;
    if asset.size == 0 {
        return Err(size_unknown_failure(locale));
    }
    Ok(DownloadPlan { asset, sums_asset, sig_asset })
}

/// Fetches one small release text asset (the checksums or
/// their signature). The two map their failures differently:
/// a signature that cannot be fetched or read is a signature
/// failure, not a checksum failure, so the user is told which
/// of the two artifacts actually went wrong. Verification
/// itself is unaffected either way (fail-closed).
fn fetch_small_text(
    agent: &ureq::Agent,
    asset: &ReleaseAsset,
    is_signature: bool,
    locale: Locale,
) -> Result<String, UpdateFailure> {
    let (read_failure, oversize_failure) = if is_signature {
        (
            UpdateFailure::new(
                UpdateErrorKind::SignatureInvalid,
                i18n::t("about_page.failure_signature_unreadable", locale),
            ),
            UpdateFailure::new(
                UpdateErrorKind::SignatureInvalid,
                i18n::t("about_page.failure_signature_too_large", locale),
            ),
        )
    } else {
        (
            failure_from(UpdateError::BadChecksumFile, locale),
            UpdateFailure::new(
                UpdateErrorKind::BadChecksumFile,
                i18n::t("about_page.failure_checksum_too_large", locale),
            ),
        )
    };
    let mut resp = agent
        .get(&asset.url)
        .call()
        .map_err(|e| network_failure(&e, locale))?;
    let mut bytes = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(MAX_SHA256SUMS_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| read_failure.clone())?;
    if bytes.len() as u64 > MAX_SHA256SUMS_BYTES {
        return Err(oversize_failure);
    }
    String::from_utf8(bytes).map_err(|_| read_failure)
}

/// Creates the `.part` file a download streams into, fresh:
/// any entry already standing at the path (a crashed
/// download's remainder, or a planted symlink) is removed
/// first and the file is then created exclusively, so the
/// download can never be written through a symlink onto
/// some other file, and the owner-only mode below never
/// lands on a symlink's target. The staged binary stays
/// owner-only on Unix while it waits for its checksum
/// verdict (the swap sets the executable bit on the
/// installed copy itself).
fn create_part_file(part_path: &Path) -> std::io::Result<std::fs::File> {
    match std::fs::symlink_metadata(part_path) {
        Ok(_) => std::fs::remove_file(part_path)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(part_path)
}

/// Streams the binary asset to `part_path`, enforcing the
/// size the release declared for it: the copy aborts the
/// moment more bytes arrive than declared, and afterwards
/// the total must match the declared size exactly. Each
/// written chunk is recorded on `progress`.
fn download_asset(
    agent: &ureq::Agent,
    asset: &ReleaseAsset,
    part_path: &Path,
    progress: &UpdateProgress,
    locale: Locale,
) -> Result<(), UpdateFailure> {
    if asset.size == 0 {
        return Err(size_unknown_failure(locale));
    }
    let mut resp = agent
        .get(&asset.url)
        .call()
        .map_err(|e| network_failure(&e, locale))?;
    let mut file = create_part_file(part_path).map_err(|_| {
        UpdateFailure::new(
            UpdateErrorKind::Io,
            i18n::t("about_page.failure_download_save", locale),
        )
    })?;
    let mut reader = resp.body_mut().as_reader();
    let mut buf = [0u8; 64 * 1024];
    let mut received: u64 = 0;
    loop {
        let n = reader.read(&mut buf).map_err(|_| {
            UpdateFailure::new(
                UpdateErrorKind::Network,
                i18n::t("about_page.failure_download_interrupted", locale),
            )
        })?;
        if n == 0 {
            break;
        }
        received = received.saturating_add(n as u64);
        if received > asset.size {
            return Err(failure_from(
                UpdateError::SizeMismatch {
                    expected: asset.size,
                    actual: received,
                },
                locale,
            ));
        }
        file.write_all(&buf[..n]).map_err(|_| {
            UpdateFailure::new(
                UpdateErrorKind::Io,
                i18n::t("about_page.failure_download_save", locale),
            )
        })?;
        progress.record(received);
    }
    if received != asset.size {
        return Err(failure_from(
            UpdateError::SizeMismatch {
                expected: asset.size,
                actual: received,
            },
            locale,
        ));
    }
    Ok(())
}

/// The sibling a previously verified staged file is moved
/// aside to while its verified replacement takes the staged
/// name (`whatnext-Setup.exe` becomes
/// `whatnext-Setup.exe.prev`).
fn prev_path_for(staged_path: &Path) -> PathBuf {
    let mut name = staged_path
        .file_name()
        .map_or_else(|| "whatnext".to_owned(), |n| n.to_string_lossy().into_owned());
    name.push_str(".prev");
    staged_path.with_file_name(name)
}

/// Removes a staging entry: a file, a symlink, or an empty
/// directory. A directory with anything in it is refused
/// by `remove_dir` itself: the updates folder staging
/// names hold files, and a populated directory standing at
/// one is a corrupt or planted state, never a tree to
/// delete.
fn remove_staging_entry(path: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(path)?.file_type().is_dir() {
        std::fs::remove_dir(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// True when a real directory with anything in it stands
/// at `path`, the state [`promote_verified`] refuses
/// before moving anything.
fn is_populated_dir(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return false };
    if !meta.file_type().is_dir() {
        return false;
    }
    match std::fs::read_dir(path) {
        Ok(mut entries) => entries.next().is_some(),
        Err(_) => true,
    }
}

/// The refusal for a verified download that could not take
/// the staged name.
fn promote_failure(locale: Locale) -> UpdateFailure {
    UpdateFailure::new(
        UpdateErrorKind::Io,
        i18n::t("about_page.failure_download_save", locale),
    )
}

/// Moves a verified `.part` file onto the staged name,
/// replacing a previously verified file already standing
/// there. No rename here ever lands on an existing entry,
/// which Windows refuses: the old staged file is first
/// renamed aside to its `.prev` sibling (a stale `.prev`
/// from an interrupted promote is removed before that), the
/// part file is renamed onto the now-free staged name, and
/// the set-aside copy is removed. When the part rename
/// fails, the set-aside copy is renamed back, so the old
/// verified file stands again and the part remainder is
/// deleted with the refusal. A staged name with nothing
/// standing at it (the first download, or a crash between
/// the two renames of an earlier promote) takes the part
/// file directly, and a `.prev` left by that crash is
/// cleaned up after, or restored if the part rename fails.
fn promote_verified(
    part_path: &Path,
    staged_path: &Path,
    locale: Locale,
) -> Result<(), UpdateFailure> {
    if part_path == staged_path {
        return Ok(());
    }
    let prev_path = prev_path_for(staged_path);
    if is_populated_dir(staged_path) || is_populated_dir(&prev_path) {
        let _ = std::fs::remove_file(part_path);
        return Err(promote_failure(locale));
    }
    let had_staged = match std::fs::symlink_metadata(staged_path) {
        Ok(_) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => {
            let _ = std::fs::remove_file(part_path);
            return Err(promote_failure(locale));
        }
    };
    if had_staged {
        // Free the .prev name, then move the old verified
        // file aside. Either failure leaves it standing at
        // the staged name, untouched.
        let cleared = match std::fs::symlink_metadata(&prev_path) {
            Ok(_) => remove_staging_entry(&prev_path).is_ok(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
            Err(_) => false,
        };
        if !cleared || std::fs::rename(staged_path, &prev_path).is_err() {
            let _ = std::fs::remove_file(part_path);
            return Err(promote_failure(locale));
        }
    }
    if std::fs::rename(part_path, staged_path).is_err() {
        // Put the old verified file back where it stood,
        // only onto a still-free staged name (a no-op when
        // there was no old file), and delete the part
        // remainder with the refusal.
        if matches!(
            std::fs::symlink_metadata(staged_path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound
        ) {
            let _ = std::fs::rename(&prev_path, staged_path);
        }
        let _ = std::fs::remove_file(part_path);
        return Err(promote_failure(locale));
    }
    let _ = remove_staging_entry(&prev_path);
    Ok(())
}

/// Verifies a downloaded `.part` file against its expected
/// hash, promotes it onto the staged name, and stages it.
/// The verdict comes before the promote, so a previously
/// verified file at the staged name is never replaced by
/// an unverified download: a mismatch deletes the part
/// file and keeps its own typed kind (possible tampering),
/// distinct from a read failure (broken local file), and
/// the part file is deleted on either refusal while the
/// old staged file stands. Only a verified file reaches
/// [`stage_verified`], so nothing unverified ever touches
/// the running binary.
fn verify_and_stage(
    asset_name: &str,
    part_path: PathBuf,
    staged_path: PathBuf,
    expected: &str,
    target: PathBuf,
    locale: Locale,
) -> Result<PathBuf, UpdateFailure> {
    let actual = match core::update::sha256_file(&part_path) {
        Ok(actual) => actual,
        Err(e) => {
            // Unverified either way: a part file that
            // cannot even be read for its verdict is
            // deleted like a mismatched one, never left
            // standing in the updates folder.
            let _ = std::fs::remove_file(&part_path);
            return Err(failure_from(e, locale));
        }
    };
    if actual != expected {
        let _ = std::fs::remove_file(&part_path);
        return Err(failure_from(
            UpdateError::ChecksumMismatch {
                expected: expected.to_owned(),
                actual,
            },
            locale,
        ));
    }
    promote_verified(&part_path, &staged_path, locale)?;
    stage_verified(asset_name, staged_path, target, |target, staged| {
        core::update::swap_binary(target, staged).map_err(|e| match e {
            UpdateError::Io(_) => UpdateFailure::new(
                UpdateErrorKind::Io,
                i18n::t("about_page.failure_swap_failed", locale),
            ),
            other => failure_from(other, locale),
        })?;
        Ok(target.to_path_buf())
    })
}

/// Stages a verified download. The Windows installer stays
/// where it was verified and is returned as the launch
/// target; it is never swapped in, which would replace the
/// app with its own installer. A raw binary swaps into place
/// through `swap` (the core swap, which restores the old
/// binary if it fails) and the installed path is the launch
/// target. The swap is a parameter so the no-swap rule for
/// the installer is pinned by a test, not by reading this
/// branch.
fn stage_verified(
    asset_name: &str,
    staged_path: PathBuf,
    target: PathBuf,
    swap: impl FnOnce(&Path, &Path) -> Result<PathBuf, UpdateFailure>,
) -> Result<PathBuf, UpdateFailure> {
    if core::update::is_installer_asset(asset_name) {
        return Ok(staged_path);
    }
    swap(&target, &staged_path)
}

/// The download worker body, blocking: download the
/// checksums, verify their signature, download the asset,
/// verify it, then stage it. A raw binary is swapped into
/// place; the Windows installer is never swapped in, it is
/// returned staged so the finish action can launch it. Every
/// failure returns a typed [`UpdateFailure`] and leaves the
/// running binary untouched. Only ever runs after the user
/// clicks Update now on a portable install; the install kind
/// is re-checked here so a system package can never be
/// overwritten by accident.
pub fn download_verify_stage(
    plan: &DownloadPlan,
    progress: &UpdateProgress,
    locale: Locale,
) -> Result<PathBuf, UpdateFailure> {
    let (target, kind) = install_location();
    if kind == InstallKind::SystemPackage {
        return Err(UpdateFailure::new(
            UpdateErrorKind::SystemPackage,
            i18n::t("about_page.failure_system_package_update", locale),
        ));
    }
    let agent = http_agent(Duration::from_secs(600));
    // 1. The checksums for this exact release, and their
    // signature. The signature is verified against the
    // embedded release key before the checksums are trusted
    // with anything: checksums fetched from the same origin
    // as the binary only prove the download was not
    // corrupted, never who published it.
    let sums_text = fetch_small_text(&agent, &plan.sums_asset, false, locale)?;
    let sig_text = fetch_small_text(&agent, &plan.sig_asset, true, locale)?;
    if !core::update::verify_sums_signature(sums_text.as_bytes(), &sig_text) {
        return Err(UpdateFailure::new(
            UpdateErrorKind::SignatureInvalid,
            i18n::t("about_page.failure_signature_mismatch", locale),
        ));
    }
    let sums = core::update::parse_sha256sums(&sums_text);
    let expected = core::update::expected_hash(&sums, &plan.asset.name)
        .ok_or_else(|| {
            UpdateFailure::new(
                UpdateErrorKind::BadChecksumFile,
                i18n::t("about_page.failure_checksum_missing_entry", locale),
            )
        })?
        .to_owned();
    // 2. The binary itself, into the updates folder in the
    // data dir, the same folder the egui updater stages in.
    let dir = backend::data_dir().join("updates");
    std::fs::create_dir_all(&dir).map_err(|_| {
        UpdateFailure::new(
            UpdateErrorKind::Io,
            i18n::t("about_page.failure_updates_folder", locale),
        )
    })?;
    let part_path = dir.join(format!("{}.part", plan.asset.name));
    let staged_path = dir.join(&plan.asset.name);
    if let Err(e) = download_asset(&agent, &plan.asset, &part_path, progress, locale) {
        let _ = std::fs::remove_file(&part_path);
        return Err(e);
    }
    // 3. Verify the part file before it takes the staged
    // name, so a previously verified staged file stands
    // until its replacement has verified, then promote and
    // stage (see verify_and_stage).
    verify_and_stage(&plan.asset.name, part_path, staged_path, &expected, target, locale)
}

/// The download worker, panic-guarded like the check; the
/// shell runs it on the background executor.
pub fn download_verify_stage_guarded(
    plan: &DownloadPlan,
    progress: &UpdateProgress,
    locale: Locale,
) -> Result<PathBuf, UpdateFailure> {
    guard_worker(
        || download_verify_stage(plan, progress, locale),
        i18n::t("about_page.failure_download_stopped", locale),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release_with_assets(names: &[&str]) -> ReleaseInfo {
        let assets: Vec<String> = names
            .iter()
            .map(|name| {
                format!(
                    r#"{{"name":"{name}","browser_download_url":"https://github.com/t3z4/WhatNext/releases/download/v9.9.9/{name}","size":123}}"#
                )
            })
            .collect();
        let json = format!(
            r#"{{"tag_name":"v9.9.9","name":"WhatNext 9.9.9","body":"notes","assets":[{}]}}"#,
            assets.join(",")
        );
        ReleaseInfo::parse(&json).expect("fixture release parses")
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir()
            .join(format!("whatnext-gpui-update-{tag}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn plan_selects_the_platform_asset_and_refuses_unverifiable_releases() {
        let full = release_with_assets(&[
            "whatnext-linux-x86_64",
            "whatnext-linux-arm64",
            "whatnext-macos-arm64",
            "whatnext-Setup.exe",
            "SHA256SUMS",
            "SHA256SUMS.sig",
        ]);
        for (os, arch, want) in [
            ("linux", "x86_64", "whatnext-linux-x86_64"),
            ("linux", "aarch64", "whatnext-linux-arm64"),
            ("macos", "aarch64", "whatnext-macos-arm64"),
            ("windows", "x86_64", "whatnext-Setup.exe"),
        ] {
            let plan = download_plan(&full, os, arch, Locale::En).expect("plan");
            assert_eq!(plan.asset.name, want, "{os}/{arch}");
            assert_eq!(plan.sums_asset.name, "SHA256SUMS");
            assert_eq!(plan.sig_asset.name, "SHA256SUMS.sig");
        }
        // Platforms with no published download refuse typed.
        for (os, arch) in [("macos", "x86_64"), ("windows", "aarch64"), ("freebsd", "x86_64")] {
            let err = download_plan(&full, os, arch, Locale::En).unwrap_err();
            assert_eq!(err.kind, UpdateErrorKind::NoAsset, "{os}/{arch}");
        }
        // No checksums, or no signature: refused before any
        // download, each with its own kind.
        let no_sums = release_with_assets(&["whatnext-linux-x86_64", "SHA256SUMS.sig"]);
        assert_eq!(
            download_plan(&no_sums, "linux", "x86_64", Locale::En).unwrap_err().kind,
            UpdateErrorKind::BadChecksumFile
        );
        let unsigned = release_with_assets(&["whatnext-linux-x86_64", "SHA256SUMS"]);
        assert_eq!(
            download_plan(&unsigned, "linux", "x86_64", Locale::En).unwrap_err().kind,
            UpdateErrorKind::SignatureInvalid
        );
        // An asset with no declared size cannot be checked
        // safely, so the plan refuses it typed before the
        // downloading phase instead of letting the worker
        // refuse it after the checksums are fetched.
        let mut sizeless =
            release_with_assets(&["whatnext-linux-x86_64", "SHA256SUMS", "SHA256SUMS.sig"]);
        sizeless.assets[0].size = 0;
        let err = download_plan(&sizeless, "linux", "x86_64", Locale::En).unwrap_err();
        assert_eq!(err.kind, UpdateErrorKind::Size);
        assert!(err.message.contains("does not say how large"), "{}", err.message);
        // The preflight order stands: an unsigned release
        // still refuses as unsigned, sized or not.
        let mut unsigned_sizeless = release_with_assets(&["whatnext-linux-x86_64", "SHA256SUMS"]);
        unsigned_sizeless.assets[0].size = 0;
        assert_eq!(
            download_plan(&unsigned_sizeless, "linux", "x86_64", Locale::En).unwrap_err().kind,
            UpdateErrorKind::SignatureInvalid
        );
    }

    #[test]
    fn verify_and_stage_swaps_only_a_matching_binary() {
        let dir = temp_dir("swap");
        let target = dir.join("whatnext");
        std::fs::write(&target, b"old binary").expect("target");
        let part = dir.join("whatnext-linux-x86_64.part");
        std::fs::write(&part, b"new binary").expect("part");
        let staged = dir.join("whatnext-linux-x86_64");
        let expected = core::update::sha256_hex(b"new binary");
        let launched =
            verify_and_stage(
                "whatnext-linux-x86_64",
                part,
                staged,
                &expected,
                target.clone(),
                Locale::En,
            )
                .expect("verified swap");
        assert_eq!(launched, target);
        assert_eq!(std::fs::read(&target).expect("read"), b"new binary");
        assert_eq!(
            std::fs::read(core::update::backup_path_for(&target)).expect("backup"),
            b"old binary"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn checksum_mismatch_deletes_the_part_and_keeps_the_old_staged_file() {
        let dir = temp_dir("mismatch");
        let target = dir.join("whatnext");
        std::fs::write(&target, b"old binary").expect("target");
        // A previously verified download still standing at
        // the staged name: the unverified replacement must
        // not take its place before the verdict.
        let staged = dir.join("whatnext-linux-x86_64");
        std::fs::write(&staged, b"old verified download").expect("staged");
        let part = dir.join("whatnext-linux-x86_64.part");
        std::fs::write(&part, b"tampered").expect("part");
        let err = verify_and_stage(
            "whatnext-linux-x86_64",
            part.clone(),
            staged.clone(),
            &core::update::sha256_hex(b"the real release"),
            target.clone(),
            Locale::En,
        )
        .expect_err("mismatch refused");
        assert_eq!(err.kind, UpdateErrorKind::Checksum);
        assert!(!part.exists(), "mismatched download is deleted");
        assert_eq!(
            std::fs::read(&staged).expect("staged read"),
            b"old verified download",
            "the old verified staged file stands"
        );
        assert_eq!(std::fs::read(&target).expect("read"), b"old binary");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn part_file_creation_never_writes_through_a_planted_symlink() {
        let dir = temp_dir("part-symlink");
        let victim = dir.join("victim");
        std::fs::write(&victim, b"keep me").expect("victim");
        let part = dir.join("download-part");
        std::os::unix::fs::symlink(&victim, &part).expect("planted symlink");
        let mut file = create_part_file(&part).expect("part file");
        file.write_all(b"new binary").expect("write part");
        drop(file);
        assert_eq!(std::fs::read(&victim).expect("victim read"), b"keep me");
        assert!(!part.is_symlink(), "the part path is a fresh file, not the symlink");
        assert_eq!(std::fs::read(&part).expect("part read"), b"new binary");
        // A crashed download's remainder is replaced, not
        // appended to or refused.
        let mut file = create_part_file(&part).expect("part file again");
        file.write_all(b"retry").expect("write retry");
        drop(file);
        assert_eq!(std::fs::read(&part).expect("part reread"), b"retry");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_part_symlink_is_deleted_and_the_old_staged_file_stands() {
        // The evidence here is a part path that cannot be
        // opened at all (a symlink to a missing file), not
        // a permission refusal.
        let dir = temp_dir("dangling-part");
        let target = dir.join("whatnext");
        std::fs::write(&target, b"old binary").expect("target");
        let staged = dir.join("whatnext-linux-x86_64");
        std::fs::write(&staged, b"old verified download").expect("staged");
        let part = dir.join("whatnext-linux-x86_64.part");
        std::os::unix::fs::symlink(dir.join("missing"), &part).expect("dangling part");
        let err = verify_and_stage(
            "whatnext-linux-x86_64",
            part.clone(),
            staged.clone(),
            &core::update::sha256_hex(b"the real release"),
            target.clone(),
            Locale::En,
        )
        .expect_err("dangling part refused");
        assert_eq!(err.kind, UpdateErrorKind::Io);
        assert!(
            std::fs::symlink_metadata(&part).is_err(),
            "the unverified part entry is deleted"
        );
        assert_eq!(
            std::fs::read(&staged).expect("staged read"),
            b"old verified download",
            "the old verified staged file stands"
        );
        assert_eq!(std::fs::read(&target).expect("read"), b"old binary");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_promote_restores_the_old_staged_file() {
        // A missing part file stands in for the part rename
        // failing after the old staged file was moved aside.
        let dir = temp_dir("promote-restore");
        let staged = dir.join("whatnext-Setup.exe");
        std::fs::write(&staged, b"old verified installer").expect("staged");
        let part = dir.join("whatnext-Setup.exe.part");
        let err = promote_verified(&part, &staged, Locale::En).expect_err("promote refused");
        assert_eq!(err.kind, UpdateErrorKind::Io);
        assert_eq!(
            std::fs::read(&staged).expect("staged read"),
            b"old verified installer",
            "the old verified staged file is back at its name"
        );
        assert!(
            std::fs::symlink_metadata(prev_path_for(&staged)).is_err(),
            "no set-aside copy is left behind"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn installer_replaces_a_staged_installer_and_is_never_swapped() {
        let dir = temp_dir("installer");
        let target = dir.join("whatnext.exe");
        std::fs::write(&target, b"running app").expect("target");
        // The retry state: a previously verified installer
        // already standing at the staged name, plus a stale
        // set-aside copy from an interrupted promote. The
        // verified replacement takes the name without any
        // rename landing on an existing entry.
        let staged = dir.join("whatnext-Setup.exe");
        std::fs::write(&staged, b"old verified installer").expect("staged");
        std::fs::write(prev_path_for(&staged), b"stale set-aside copy").expect("prev");
        let part = dir.join("whatnext-Setup.exe.part");
        std::fs::write(&part, b"installer bytes").expect("part");
        let expected = core::update::sha256_hex(b"installer bytes");
        let launched = verify_and_stage(
            "whatnext-Setup.exe",
            part,
            staged.clone(),
            &expected,
            target.clone(),
            Locale::En,
        )
        .expect("installer staged");
        assert_eq!(launched, staged);
        assert_eq!(
            std::fs::read(&staged).expect("staged read"),
            b"installer bytes",
            "the verified replacement stands at the staged name"
        );
        assert!(
            std::fs::symlink_metadata(prev_path_for(&staged)).is_err(),
            "the set-aside copy is cleaned up"
        );
        assert_eq!(std::fs::read(&target).expect("read"), b"running app");
        assert!(target_is_installer(Some(&launched)));
        assert!(!target_is_installer(Some(&target)));
        assert!(launch_failure_message(&launched, Locale::En).contains("nothing was installed"));
        assert!(launch_failure_message(&target, Locale::En).contains("update is installed"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_worker_panic_reports_as_stopped_not_a_stranded_phase() {
        let err = guard_worker::<()>(|| panic!("worker died"), "stopped").unwrap_err();
        assert_eq!(err.kind, UpdateErrorKind::WorkerStopped);
        assert_eq!(err.message, "stopped");
        assert_eq!(guard_worker(|| Ok(7), "stopped").expect("passthrough"), 7);
    }

    #[test]
    fn offered_version_refuses_an_unparseable_own_version() {
        let release = release_with_assets(&[]);
        assert_eq!(offered_version(&release, "0.2.0").as_deref(), Some("9.9.9"));
        assert_eq!(offered_version(&release, "9.9.9"), None);
        assert_eq!(offered_version(&release, "not-a-version"), None);
    }
}
