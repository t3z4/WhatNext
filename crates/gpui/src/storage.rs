//! Local storage accounting for the Storage and data
//! settings page: what this account slot and the shared
//! media folders actually hold on disk, measured from the
//! filesystem, never estimated.
//!
//! The buckets follow the files the app itself writes.
//! Chats is the slot's encrypted archive (`archive.db`
//! with its write-ahead sidecars). Downloads and cached
//! videos are the two folders the backend saves media
//! into under the data directory root (`downloads` and
//! `video-cache`, the stem contract in the backend's
//! downloads module); both are shared with the egui shell
//! and other account slots, which the page discloses.
//! Other is everything else inside this slot's own
//! directory (the session store, the settings document).
//! Nothing outside those places is counted, so the total
//! is this account's footprint, not the whole data
//! directory: the egui shell's feature state (stickers,
//! pasted temps, exports) is not this shell's to claim
//! or to clear.
//!
//! Clearing is deliberately narrow. Cached videos are a
//! bounded working set the backend already evicts, so
//! clearing them only costs a re-download on next play.
//! Downloads are files the user saved on purpose, so
//! they clear under their own confirm. The archive and
//! the session store are never touched here; chats leave
//! through the chat history rows, with the wire
//! confirmations those carry. Only regular files
//! directly inside a media folder are removed: symlinks
//! are neither followed nor deleted, and subdirectories
//! are left alone.
//!
//! Manage storage also reviews single large items, the
//! native Larger than 5 MB list: one saved or cached
//! file over the threshold stands on its own row,
//! largest first, and clears alone. The single-file
//! clear re-checks the file on disk first, so a stale
//! row never deletes a smaller file that took the name.
//! Every clear verifies its result the same way: bytes
//! are only claimed for a file measured before removal
//! and confirmed gone after it, and a large row only
//! clears the exact name and byte count it reviewed,
//! so odd names (a colon, bytes that are not UTF-8)
//! neither vanish from the list nor clear a neighbour.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};

/// The two roots the accounting reads: the data
/// directory (shared media folders) and this account
/// slot's own directory inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageRoots {
    /// Platform data directory root.
    pub data_dir: PathBuf,
    /// This slot's directory, `accounts/<id>` under the
    /// root.
    pub slot_dir: PathBuf,
}

/// One chat's saved and cached media, grouped by the
/// user part the download stem carries. The caller
/// resolves the part to a chat name where it can; an
/// unmatched part (a chat since deleted, another slot's
/// download) still counts and still clears by part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMediaUsage {
    /// Filename-safe user part of the chat address, the
    /// stem prefix every download of the chat carries.
    pub user_part: String,
    /// Bytes across downloads and cached videos.
    pub bytes: u64,
    /// Files across both folders.
    pub files: usize,
}

/// The native large-item threshold: a single media
/// file strictly over 5 MB earns its own review row.
/// Binary steps, the storage page's own arithmetic.
pub const LARGE_MEDIA_THRESHOLD_BYTES: u64 = 5 * 1024 * 1024;

/// One large saved or cached file, the review row a
/// single-item clear takes. The name is the plain file
/// name inside its folder, never a path: the clear
/// joins it back onto the folder it came from and
/// refuses anything else. It stays an `OsString` so a
/// name that is not UTF-8 reviews and clears as itself;
/// a lossy rendering is for painting only and must
/// never be joined back onto the folder, where it
/// would miss the file or hit a different one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LargeMediaFile {
    /// Plain file name inside the folder, exact bytes.
    pub name: OsString,
    /// Bytes the file held at measure time.
    pub bytes: u64,
    /// Chat user part from the stem, when the name
    /// follows the stem contract; a loose large file
    /// still reviews and clears, it just names no chat.
    pub user_part: Option<String>,
    /// In the video cache rather than downloads.
    pub in_video_cache: bool,
}

/// Measured storage, one frame of the settings page.
/// Every figure is a filesystem sum taken at measure
/// time; a folder that does not exist yet measures
/// zero, which is the truth before the first download.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StorageReport {
    /// Archive database and its sidecars in the slot.
    pub chats_bytes: u64,
    /// Saved media in the shared downloads folder.
    pub downloads_bytes: u64,
    /// Playback files in the shared video cache.
    pub video_cache_bytes: u64,
    /// Everything else in the slot directory.
    pub other_bytes: u64,
    /// Per-chat media, largest first.
    pub per_chat: Vec<ChatMediaUsage>,
    /// Single files over the large-item threshold,
    /// largest first, across both media folders.
    pub large_media: Vec<LargeMediaFile>,
}

impl StorageReport {
    /// Total measured bytes.
    #[must_use]
    pub const fn total(&self) -> u64 {
        // Saturating: a hostile or corrupt measure
        // must never wrap the page total back to a
        // small figure or panic the settings page.
        self.chats_bytes
            .saturating_add(self.downloads_bytes)
            .saturating_add(self.video_cache_bytes)
            .saturating_add(self.other_bytes)
    }
}

/// Which shared media folder a clear empties.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageClear {
    /// The video cache: re-downloadable on next play.
    VideoCache,
    /// Saved downloads: the user's own files.
    Downloads,
}

/// What one clear actually removed. A file that would
/// not delete counts as failed and stays in the next
/// measure; nothing here claims bytes it did not free.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClearOutcome {
    /// Files removed.
    pub files: usize,
    /// Bytes those files held.
    pub bytes: u64,
    /// Files that refused removal.
    pub failed: usize,
}

impl StorageRoots {
    fn downloads_dir(&self) -> PathBuf {
        self.data_dir.join("downloads")
    }

    fn video_cache_dir(&self) -> PathBuf {
        self.data_dir.join("video-cache")
    }

    /// Measures every bucket from disk. Unreadable
    /// entries are skipped rather than failing the page:
    /// a partial sum of real files beats no page, and
    /// the clear paths report their own failures.
    #[must_use]
    pub fn measure(&self) -> StorageReport {
        let mut per_chat: BTreeMap<String, ChatMediaUsage> = BTreeMap::new();
        let mut large_media: Vec<LargeMediaFile> = Vec::new();
        let downloads_bytes =
            measure_media_dir(&self.downloads_dir(), false, &mut per_chat, &mut large_media);
        let video_cache_bytes =
            measure_media_dir(&self.video_cache_dir(), true, &mut per_chat, &mut large_media);
        let mut per_chat: Vec<ChatMediaUsage> = per_chat.into_values().collect();
        per_chat.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.user_part.cmp(&b.user_part)));
        large_media.sort_by(|a, b| {
            b.bytes
                .cmp(&a.bytes)
                .then_with(|| a.in_video_cache.cmp(&b.in_video_cache))
                .then_with(|| a.name.cmp(&b.name))
        });
        let (chats_bytes, other_bytes) = measure_slot(&self.slot_dir);
        StorageReport {
            chats_bytes,
            downloads_bytes,
            video_cache_bytes,
            other_bytes,
            per_chat,
            large_media,
        }
    }

    /// Empties one shared media folder of its regular
    /// files. The folder itself stays, so the next
    /// download lands where the backend expects.
    #[must_use]
    pub fn clear(&self, target: StorageClear) -> ClearOutcome {
        let dir = match target {
            StorageClear::VideoCache => self.video_cache_dir(),
            StorageClear::Downloads => self.downloads_dir(),
        };
        clear_media_dir(&dir)
    }

    /// Removes one chat's downloads and cached videos by
    /// stem user part, the same boundary rule the
    /// backend's chat sweep uses: `{user}-{message id}`
    /// with no further dash in the id segment, so a
    /// longer chat whose user part extends this one is
    /// never swept. Returns files removed.
    #[must_use]
    pub fn clear_chat_media(&self, user_part: &str) -> usize {
        clear_chat_in(&self.downloads_dir(), user_part)
            .saturating_add(clear_chat_in(&self.video_cache_dir(), user_part))
    }

    /// Removes one reviewed large file, and only that
    /// file. The row is a claim about a past measure,
    /// so the file on disk must still stand exactly as
    /// the row says: one plain name component directly
    /// inside its folder (a colon or a backslash inside
    /// that component is a legal name on Unix and clears
    /// like any other; on Windows a colon names an
    /// alternate data stream, not a plain file, and is
    /// refused), a regular file, still over the
    /// threshold, holding the reviewed byte count to
    /// the byte, and still carrying the same stem user
    /// part. Anything else
    /// (a name with a path in it, a symlink, a file of
    /// any other size that took the name, a file
    /// already gone) removes nothing and answers
    /// false; the next measure paints what stands. A
    /// true answer means the file was confirmed gone
    /// after removal, so the reviewed bytes are the
    /// bytes actually freed.
    #[must_use]
    pub fn clear_large_media(&self, file: &LargeMediaFile) -> bool {
        if !plain_large_media_name(&file.name, cfg!(windows)) {
            return false;
        }
        let dir = if file.in_video_cache { self.video_cache_dir() } else { self.downloads_dir() };
        let path = dir.join(&file.name);
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            return false;
        };
        let stem_user = file.name.to_str().and_then(stem_user_part).map(str::to_owned);
        if !meta.is_file()
            || meta.len() <= LARGE_MEDIA_THRESHOLD_BYTES
            || meta.len() != file.bytes
            || stem_user != file.user_part
        {
            return false;
        }
        matches!(remove_verified(&path), Removal::Removed)
    }
}

/// Whether a reviewed row names one plain file directly
/// inside its folder, never a path. The platform is a
/// parameter so the Windows rule stays testable on any
/// host: on Windows a colon inside the single component
/// names an alternate data stream (`foo:bar` is a stream
/// of `foo`, not a file of that name), and folder
/// enumeration never yields such a name, so only a
/// fabricated row could carry one and it is refused. On
/// Unix a colon (and a backslash) is an ordinary name
/// character and stays legal. The colon check reads the
/// lossy rendering only to spot the ASCII colon; the
/// name itself is still compared and joined exactly, so
/// a non-UTF-8 name keeps its exact bytes.
fn plain_large_media_name(name: &OsStr, windows: bool) -> bool {
    if windows && name.to_string_lossy().contains(':') {
        return false;
    }
    let mut components = Path::new(name).components();
    matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(component)), None) if component == name
    )
}

/// The archive files inside the slot: the database and
/// the sidecars SQLite keeps beside it.
fn is_archive_file(name: &str) -> bool {
    matches!(name, "archive.db" | "archive.db-wal" | "archive.db-shm" | "archive.db-journal")
}

/// Removes the ended session's archive from its slot
/// before a relink respawn opens a fresh one: logging
/// out ends the link and the local archive with it, so
/// the next account never searches the unlinked
/// account's history, the egui teardown. Only this
/// slot's archive files go; the session store (the
/// backend's own sign-in data, already deleted by the
/// backend on logout) and the settings document stand.
/// Best effort: a file already gone is success. The
/// caller gates on a real session, the way egui does:
/// a fake session never owned an archive and must not
/// delete one.
pub fn remove_archive_files(slot_dir: &Path) {
    for name in ["archive.db", "archive.db-wal", "archive.db-shm", "archive.db-journal"] {
        let _ = std::fs::remove_file(slot_dir.join(name));
    }
}

/// The session store files inside the slot: the
/// database and the sidecars SQLite keeps beside it.
const SESSION_STORE_FILES: [&str; 4] =
    ["session.db", "session.db-wal", "session.db-shm", "session.db-journal"];

/// Removes only the session store from its slot and
/// verifies every file of the family is gone. A log
/// out unlinks the device identity, so the store must
/// not survive into the fresh pairing; the archive
/// and the settings document are separate stores the
/// logout does not own and stand untouched here (the
/// host removes the archive on a relink under its own
/// rule). A file already gone is success. Any removal
/// failure, or a file still standing after removal,
/// is an error the caller surfaces instead of
/// spawning a fresh session over a stale identity.
pub fn remove_session_store_files(slot_dir: &Path) -> Result<(), String> {
    for name in SESSION_STORE_FILES {
        match std::fs::remove_file(slot_dir.join(name)) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!("the old session store could not be removed: {error}"));
            }
        }
    }
    for name in SESSION_STORE_FILES {
        if slot_dir.join(name).exists() {
            return Err("the old session store is still on disk".to_owned());
        }
    }
    Ok(())
}

/// Splits the slot directory into archive bytes and
/// everything else, walking subdirectories without
/// following symlinks.
fn measure_slot(slot_dir: &Path) -> (u64, u64) {
    fn walk(dir: &Path, top: bool, chats: &mut u64, other: &mut u64) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                walk(&entry.path(), false, chats, other);
            } else if kind.is_file() {
                let len = entry.metadata().map_or(0, |meta| meta.len());
                if top && is_archive_file(&entry.file_name().to_string_lossy()) {
                    *chats = chats.saturating_add(len);
                } else {
                    *other = other.saturating_add(len);
                }
            }
        }
    }
    let (mut chats, mut other) = (0, 0);
    walk(slot_dir, true, &mut chats, &mut other);
    (chats, other)
}

/// The chat user part a media file name carries, under
/// the stem contract: `{user}-{message id}.{ext}` where
/// the id segment holds no dash, so the last dash of
/// the stem is the boundary. A name off the contract
/// (no dash, empty side) belongs to no chat row; it
/// still counts in its folder total.
fn stem_user_part(name: &str) -> Option<&str> {
    let stem = name.split('.').next().unwrap_or(name);
    let (user, id) = stem.rsplit_once('-')?;
    if user.is_empty() || id.is_empty() {
        return None;
    }
    Some(user)
}

/// Sums one media folder's regular files, folds each
/// into its chat row, and stands the ones over the
/// large-item threshold on the review list.
fn measure_media_dir(
    dir: &Path,
    in_video_cache: bool,
    per_chat: &mut BTreeMap<String, ChatMediaUsage>,
    large_media: &mut Vec<LargeMediaFile>,
) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut total: u64 = 0;
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        // A file whose size cannot be read is skipped
        // whole: counting it as zero bytes would fold a
        // phantom row into a chat and understate the
        // folder, and the next measure retries it.
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let len = meta.len();
        total = total.saturating_add(len);
        let name = entry.file_name();
        // Only a UTF-8 name can carry the stem contract
        // (an ASCII user part and message id), so a name
        // that is not UTF-8 is a loose file: it counts,
        // it reviews when large under its exact name,
        // and it is never folded into a chat by a lossy
        // rendering.
        let user = name.to_str().and_then(stem_user_part).map(str::to_owned);
        if let Some(user) = &user {
            let row = per_chat.entry(user.clone()).or_insert_with(|| ChatMediaUsage {
                user_part: user.clone(),
                bytes: 0,
                files: 0,
            });
            row.bytes = row.bytes.saturating_add(len);
            row.files = row.files.saturating_add(1);
        }
        if len > LARGE_MEDIA_THRESHOLD_BYTES {
            large_media.push(LargeMediaFile { name, bytes: len, user_part: user, in_video_cache });
        }
    }
    total
}

/// What one verified removal actually did.
enum Removal {
    /// The file was removed and confirmed gone.
    Removed,
    /// The file was already gone, whoever took it:
    /// no bytes are claimed and nothing failed.
    AlreadyGone,
    /// The file still stands after the attempt.
    Failed,
}

/// Removes `path` and verifies the result instead of
/// trusting the removal call: success only counts when
/// the name is confirmed absent afterwards, so a file
/// recreated under the same name in the same instant
/// is never reported as freed bytes while the next
/// measure still shows it standing.
fn remove_verified(path: &Path) -> Removal {
    let gone = || {
        matches!(
            std::fs::symlink_metadata(path),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound
        )
    };
    match std::fs::remove_file(path) {
        Ok(()) if gone() => Removal::Removed,
        Ok(()) => Removal::Failed,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound || gone() => {
            Removal::AlreadyGone
        }
        Err(_) => Removal::Failed,
    }
}

/// Removes every regular file directly inside `dir`.
/// Bytes are claimed only for a file sized before its
/// removal and confirmed gone after it; a file that
/// vanished on its own claims nothing and fails
/// nothing, and a file whose size cannot be read is a
/// failure, never a zero-byte success.
fn clear_media_dir(dir: &Path) -> ClearOutcome {
    let mut outcome = ClearOutcome::default();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return outcome;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                outcome.failed = outcome.failed.saturating_add(1);
                continue;
            }
        };
        if !meta.is_file() {
            continue;
        }
        match remove_verified(&path) {
            Removal::Removed => {
                outcome.files = outcome.files.saturating_add(1);
                outcome.bytes = outcome.bytes.saturating_add(meta.len());
            }
            Removal::AlreadyGone => {}
            Removal::Failed => outcome.failed = outcome.failed.saturating_add(1),
        }
    }
    outcome
}

/// The chat-scoped sweep inside one media folder.
fn clear_chat_in(dir: &Path, user_part: &str) -> usize {
    let prefix = format!("{user_part}-");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut removed: usize = 0;
    for entry in entries.flatten() {
        // The stem contract is ASCII, so a name that is
        // not UTF-8 cannot be this chat's download; a
        // lossy rendering must never sweep it by
        // resemblance.
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Some(rest) = name.strip_prefix(&prefix) else {
            continue;
        };
        let id_segment = rest.split('.').next().unwrap_or(rest);
        if id_segment.is_empty() || id_segment.contains('-') {
            continue;
        }
        if entry.file_type().is_ok_and(|kind| kind.is_file())
            && matches!(remove_verified(&entry.path()), Removal::Removed)
        {
            removed = removed.saturating_add(1);
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roots(tag: &str) -> (PathBuf, StorageRoots) {
        let root = std::env::temp_dir()
            .join(format!("whatnext-gpui-storage-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let slot = root.join("accounts").join("gpui");
        std::fs::create_dir_all(&slot).unwrap();
        std::fs::create_dir_all(root.join("downloads")).unwrap();
        std::fs::create_dir_all(root.join("video-cache")).unwrap();
        let roots = StorageRoots { data_dir: root.clone(), slot_dir: slot };
        (root, roots)
    }

    #[test]
    fn removing_the_archive_takes_only_the_archive_files() {
        let (root, roots) = roots("relink");
        for name in ["archive.db", "archive.db-wal", "archive.db-shm", "archive.db-journal"] {
            std::fs::write(roots.slot_dir.join(name), b"x").unwrap();
        }
        std::fs::write(roots.slot_dir.join("session.db"), b"x").unwrap();
        std::fs::write(roots.slot_dir.join("settings.json"), b"x").unwrap();
        remove_archive_files(&roots.slot_dir);
        for name in ["archive.db", "archive.db-wal", "archive.db-shm", "archive.db-journal"] {
            assert!(!roots.slot_dir.join(name).exists(), "{name} removed");
        }
        assert!(roots.slot_dir.join("session.db").exists());
        assert!(roots.slot_dir.join("settings.json").exists());
        // Already gone is success, not an error path.
        remove_archive_files(&roots.slot_dir);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn removing_the_session_store_takes_only_the_store_files() {
        let (root, roots) = roots("logout");
        for name in ["session.db", "session.db-wal", "session.db-shm", "session.db-journal"] {
            std::fs::write(roots.slot_dir.join(name), b"x").unwrap();
        }
        std::fs::write(roots.slot_dir.join("archive.db"), b"x").unwrap();
        std::fs::write(roots.slot_dir.join("settings.json"), b"x").unwrap();
        remove_session_store_files(&roots.slot_dir).expect("store removed and verified gone");
        for name in ["session.db", "session.db-wal", "session.db-shm", "session.db-journal"] {
            assert!(!roots.slot_dir.join(name).exists(), "{name} removed");
        }
        assert!(roots.slot_dir.join("archive.db").exists(), "archive stands");
        assert!(roots.slot_dir.join("settings.json").exists(), "settings stand");
        // Already gone is success, not an error path.
        remove_session_store_files(&roots.slot_dir).expect("second removal succeeds");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_session_store_that_cannot_leave_is_an_error() {
        let (root, roots) = roots("logout-stuck");
        // A directory wearing the store's name cannot be
        // removed as a file: the failure must surface
        // instead of a fresh spawn over a stale store.
        std::fs::create_dir_all(roots.slot_dir.join("session.db")).unwrap();
        assert!(remove_session_store_files(&roots.slot_dir).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn measure_splits_archive_slot_and_media_folders() {
        let (root, roots) = roots("measure");
        std::fs::write(roots.slot_dir.join("archive.db"), vec![0u8; 100]).unwrap();
        std::fs::write(roots.slot_dir.join("archive.db-wal"), vec![0u8; 10]).unwrap();
        std::fs::write(roots.slot_dir.join("session.db"), vec![0u8; 40]).unwrap();
        std::fs::write(roots.slot_dir.join("settings.json"), vec![0u8; 5]).unwrap();
        std::fs::write(root.join("downloads/62812-AAA.jpg"), vec![0u8; 30]).unwrap();
        std::fs::write(root.join("downloads/62812-BBB.mp4"), vec![0u8; 20]).unwrap();
        std::fs::write(root.join("downloads/12025550123-998877-GRP1.jpg"), vec![0u8; 7]).unwrap();
        std::fs::write(root.join("video-cache/62812-CCC.mp4"), vec![0u8; 50]).unwrap();
        std::fs::write(root.join("video-cache/loose.bin"), vec![0u8; 3]).unwrap();
        let report = roots.measure();
        assert_eq!(report.chats_bytes, 110);
        assert_eq!(report.other_bytes, 45);
        assert_eq!(report.downloads_bytes, 57);
        assert_eq!(report.video_cache_bytes, 53);
        assert_eq!(report.total(), 265);
        assert_eq!(
            report.per_chat,
            vec![
                ChatMediaUsage { user_part: "62812".to_owned(), bytes: 100, files: 3 },
                ChatMediaUsage { user_part: "12025550123-998877".to_owned(), bytes: 7, files: 1 },
            ],
            "largest chat first, group user parts keep their dash"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_folders_measure_zero() {
        let root = std::env::temp_dir()
            .join(format!("whatnext-gpui-storage-test-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let roots = StorageRoots { data_dir: root.clone(), slot_dir: root.join("accounts/gpui") };
        assert_eq!(roots.measure(), StorageReport::default());
        let huge =
            StorageReport { chats_bytes: u64::MAX, downloads_bytes: 1, ..Default::default() };
        assert_eq!(huge.total(), u64::MAX, "the total saturates, never wraps");
        assert_eq!(roots.clear(StorageClear::Downloads), ClearOutcome::default());
        assert_eq!(roots.clear_chat_media("62812"), 0);
    }

    #[test]
    fn clear_empties_only_its_folder_and_chat_sweep_keeps_boundary() {
        let (root, roots) = roots("clear");
        std::fs::write(root.join("downloads/62812-AAA.jpg"), vec![0u8; 30]).unwrap();
        std::fs::write(root.join("downloads/628123-BBB.jpg"), vec![0u8; 20]).unwrap();
        std::fs::write(root.join("downloads/62812-998877-GRP1.jpg"), vec![0u8; 7]).unwrap();
        std::fs::write(root.join("video-cache/62812-CCC.mp4"), vec![0u8; 50]).unwrap();
        std::fs::create_dir_all(root.join("video-cache/nested")).unwrap();
        std::fs::write(root.join("video-cache/nested/keep.bin"), vec![0u8; 9]).unwrap();

        assert_eq!(roots.clear_chat_media("62812"), 2, "download and cache file of the chat");
        assert!(!root.join("downloads/62812-AAA.jpg").exists());
        assert!(root.join("downloads/628123-BBB.jpg").exists(), "longer chat untouched");
        assert!(
            root.join("downloads/62812-998877-GRP1.jpg").exists(),
            "group files are not swept by the shorter user part"
        );

        let outcome = roots.clear(StorageClear::VideoCache);
        assert_eq!(outcome, ClearOutcome { files: 0, bytes: 0, failed: 0 });
        assert!(root.join("video-cache/nested/keep.bin").exists(), "subdirectories stay");

        let outcome = roots.clear(StorageClear::Downloads);
        assert_eq!(outcome, ClearOutcome { files: 2, bytes: 27, failed: 0 });
        assert_eq!(roots.measure().downloads_bytes, 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn sparse(path: &Path, len: u64) {
        let file = std::fs::File::create(path).unwrap();
        file.set_len(len).unwrap();
    }

    #[test]
    fn large_media_reviews_single_files_over_five_mb_and_clears_one_alone() {
        let (root, roots) = roots("large");
        let over = LARGE_MEDIA_THRESHOLD_BYTES;
        sparse(&root.join("downloads/62812-BIG1.mp4"), over + 30);
        sparse(&root.join("downloads/62812-EDGE1.mp4"), over);
        std::fs::write(root.join("downloads/62812-SMALL1.jpg"), vec![0u8; 10]).unwrap();
        sparse(&root.join("downloads/62814-BIG3.mp4"), over + 20);
        sparse(&root.join("video-cache/62813-BIG2.mp4"), over + 50);
        sparse(&root.join("video-cache/Holiday.mp4"), over + 10);
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            root.join("video-cache/62813-BIG2.mp4"),
            root.join("downloads/62815-LINK1.mp4"),
        )
        .unwrap();

        let row = |name: &str, bytes: u64, user: Option<&str>, cached: bool| LargeMediaFile {
            name: OsString::from(name),
            bytes,
            user_part: user.map(str::to_owned),
            in_video_cache: cached,
        };
        let report = roots.measure();
        assert_eq!(
            report.large_media,
            vec![
                row("62813-BIG2.mp4", over + 50, Some("62813"), true),
                row("62812-BIG1.mp4", over + 30, Some("62812"), false),
                row("62814-BIG3.mp4", over + 20, Some("62814"), false),
                row("Holiday.mp4", over + 10, None, true),
            ],
            "largest first across both folders; exactly 5 MB, small files and symlinks stay off"
        );

        let big1 = report.large_media[1].clone();
        assert!(roots.clear_large_media(&big1), "the reviewed file clears alone");
        assert!(!root.join("downloads/62812-BIG1.mp4").exists());
        assert!(root.join("downloads/62812-EDGE1.mp4").exists(), "the edge file stands");
        assert!(root.join("downloads/62812-SMALL1.jpg").exists(), "the chat keeps its rest");
        assert!(root.join("video-cache/62813-BIG2.mp4").exists(), "the other folder stands");
        assert!(!roots.clear_large_media(&big1), "already gone removes nothing");

        let big3 = report.large_media[2].clone();
        let traversal =
            LargeMediaFile { name: OsString::from("../downloads/62814-BIG3.mp4"), ..big3.clone() };
        assert!(!roots.clear_large_media(&traversal), "a path in the name removes nothing");
        assert!(root.join("downloads/62814-BIG3.mp4").exists());

        #[cfg(unix)]
        {
            let link = row("62815-LINK1.mp4", over + 50, Some("62815"), false);
            assert!(!roots.clear_large_media(&link), "a symlink is never the reviewed file");
            assert!(root.join("video-cache/62813-BIG2.mp4").exists(), "the target stands");
        }

        sparse(&root.join("downloads/62814-BIG3.mp4"), 10);
        assert!(!roots.clear_large_media(&big3), "a shrunk file is not the reviewed file");
        assert!(root.join("downloads/62814-BIG3.mp4").exists(), "the smaller file stands");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn large_threshold_is_exactly_five_mib_and_one_byte_over_clears() {
        assert_eq!(LARGE_MEDIA_THRESHOLD_BYTES, 5_242_880, "5 MiB, not 5,000,000 bytes");
        let (root, roots) = roots("threshold");
        sparse(&root.join("downloads/62812-ONE1.mp4"), LARGE_MEDIA_THRESHOLD_BYTES + 1);
        sparse(&root.join("downloads/62812-EXACT1.mp4"), LARGE_MEDIA_THRESHOLD_BYTES);
        let report = roots.measure();
        assert_eq!(report.large_media.len(), 1, "one byte over reviews, exactly 5 MiB does not");
        let one_over = report.large_media[0].clone();
        assert_eq!(one_over.bytes, LARGE_MEDIA_THRESHOLD_BYTES + 1);
        assert!(roots.clear_large_media(&one_over), "one byte over clears");
        assert!(!root.join("downloads/62812-ONE1.mp4").exists());
        let exact = LargeMediaFile {
            name: OsString::from("62812-EXACT1.mp4"),
            bytes: LARGE_MEDIA_THRESHOLD_BYTES,
            user_part: Some("62812".to_owned()),
            in_video_cache: false,
        };
        assert!(!roots.clear_large_media(&exact), "exactly 5 MiB never clears as large");
        assert!(root.join("downloads/62812-EXACT1.mp4").exists(), "the exact file stands");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn large_clear_refuses_any_size_but_the_reviewed_bytes() {
        let (root, roots) = roots("bytes");
        let path = root.join("downloads/62812-SIZED1.mp4");
        sparse(&path, LARGE_MEDIA_THRESHOLD_BYTES + 100);
        let row = roots.measure().large_media[0].clone();
        sparse(&path, LARGE_MEDIA_THRESHOLD_BYTES + 999);
        assert!(!roots.clear_large_media(&row), "a grown file is not the reviewed file");
        assert!(path.exists(), "the grown file stands");
        sparse(&path, LARGE_MEDIA_THRESHOLD_BYTES + 1);
        assert!(
            !roots.clear_large_media(&row),
            "a shrunk file still over the threshold is not the reviewed file either"
        );
        assert!(path.exists(), "the shrunk file stands");
        sparse(&path, LARGE_MEDIA_THRESHOLD_BYTES + 100);
        assert!(roots.clear_large_media(&row), "the reviewed byte count clears");
        assert!(!path.exists(), "confirmed gone, so the reviewed bytes are freed");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn windows_ads_names_are_not_plain_large_names() {
        // On Windows `foo:bar` is one Normal component yet
        // names an alternate data stream, not a plain file.
        assert!(!plain_large_media_name(OsStr::new("foo:bar"), true));
        assert!(!plain_large_media_name(OsStr::new("62812-BIG:1.mp4"), true));
        assert!(!plain_large_media_name(OsStr::new(":stream"), true));
        assert!(!plain_large_media_name(OsStr::new("foo:"), true));
        // The same names stay legal plain names on Unix.
        assert!(plain_large_media_name(OsStr::new("foo:bar"), false));
        assert!(plain_large_media_name(OsStr::new("62812-BIG:1.mp4"), false));
        // Ordinary names pass on both, paths on neither.
        assert!(plain_large_media_name(OsStr::new("62812-BIG1.mp4"), true));
        assert!(plain_large_media_name(OsStr::new("62812-BIG1.mp4"), false));
        assert!(!plain_large_media_name(OsStr::new("../downloads/62812-BIG1.mp4"), true));
        assert!(!plain_large_media_name(OsStr::new("../downloads/62812-BIG1.mp4"), false));
        assert!(!plain_large_media_name(OsStr::new(""), true));
        assert!(!plain_large_media_name(OsStr::new(""), false));
    }

    #[cfg(unix)]
    #[test]
    fn large_names_with_colon_backslash_and_non_utf8_clear_exactly() {
        use std::os::unix::ffi::OsStrExt;
        let (root, roots) = roots("odd-names");
        let over = LARGE_MEDIA_THRESHOLD_BYTES;
        sparse(&root.join("downloads/62812-BIG:1.mp4"), over + 30);
        sparse(&root.join("downloads/62812-BIG\\2.mp4"), over + 20);
        let non_utf8 = std::ffi::OsStr::from_bytes(b"62812-BIG\xff.mp4");
        sparse(&root.join("downloads").join(non_utf8), over + 10);
        // The file a lossy rendering of the non-UTF-8
        // name would point at: it must never be the one
        // a clear removes.
        std::fs::write(root.join("downloads/62812-BIG\u{fffd}.mp4"), vec![0u8; 7]).unwrap();

        let report = roots.measure();
        assert_eq!(report.large_media.len(), 3, "every odd name reviews: {:?}", report.large_media);
        assert_eq!(
            report.per_chat,
            vec![ChatMediaUsage { user_part: "62812".to_owned(), bytes: 2 * over + 57, files: 3 }],
            "colon, backslash and lookalike fold in; the non-UTF-8 file folds into no chat row"
        );
        for row in &report.large_media {
            assert!(roots.clear_large_media(row), "odd name clears: {:?}", row.name);
            assert!(!root.join("downloads").join(&row.name).exists(), "gone: {:?}", row.name);
        }
        assert!(
            root.join("downloads/62812-BIG\u{fffd}.mp4").exists(),
            "the lossy lookalike stands untouched"
        );
        assert_eq!(roots.measure().downloads_bytes, 7, "only the lookalike remains");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn folder_and_chat_clears_verify_bytes_and_skip_odd_neighbours() {
        use std::os::unix::ffi::OsStrExt;
        let (root, roots) = roots("verify");
        std::fs::write(root.join("downloads/62812-AAA.jpg"), vec![0u8; 30]).unwrap();
        let non_utf8 = std::ffi::OsStr::from_bytes(b"62812-\xff.jpg");
        std::fs::write(root.join("downloads").join(non_utf8), vec![0u8; 11]).unwrap();
        std::fs::write(root.join("downloads/62812-BIG:1.mp4"), vec![0u8; 13]).unwrap();
        std::os::unix::fs::symlink(
            root.join("downloads/62812-AAA.jpg"),
            root.join("downloads/62812-LINK1.jpg"),
        )
        .unwrap();

        assert_eq!(roots.clear_chat_media("62812"), 2, "the chat sweep takes its contract files");
        assert!(
            root.join("downloads").join(non_utf8).exists(),
            "a non-UTF-8 name is not swept by resemblance"
        );
        // The link dangles once its target clears, so
        // existence is the link itself, not its target.
        let link_stands = || {
            root.join("downloads/62812-LINK1.jpg")
                .symlink_metadata()
                .is_ok_and(|meta| meta.file_type().is_symlink())
        };
        assert!(link_stands(), "the symlink stands");

        let outcome = roots.clear(StorageClear::Downloads);
        assert_eq!(
            outcome,
            ClearOutcome { files: 1, bytes: 11, failed: 0 },
            "only the verified removal claims its bytes"
        );
        assert_eq!(roots.measure().downloads_bytes, 0, "the folder measures empty after");
        assert!(link_stands(), "the symlink still stands");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn stem_user_part_follows_the_boundary_rule() {
        assert_eq!(stem_user_part("62812-AAA.jpg"), Some("62812"));
        assert_eq!(stem_user_part("1202-998877-GRP1.jpg"), Some("1202-998877"));
        assert_eq!(stem_user_part("loose.bin"), None);
        assert_eq!(stem_user_part("-AAA.jpg"), None);
        assert_eq!(stem_user_part("62812-.jpg"), None);
    }
}
