//! Floating-surface primitives for the GPUI rewrite: menu, context
//! menu, dialog, combobox, slider, popover, tooltip and toast.
//!
//! Discipline, following GPUI's entity model: every primitive is
//! split into a pure state struct the caller entity owns
//! ([`MenuState`], [`DialogState`], and friends: keyboard logic,
//! highlight movement, expiry, all testable without a window) and
//! a render helper that builds a fresh `Div` tree from that state
//! each frame. Render helpers never own state and never spawn
//! entities; the one callback each takes is a plain function
//! pointer into the caller entity, wired through
//! `Context::listener`, so ownership stays in one place.
//!
//! Metrics and behaviour port the settled egui widgets, not new
//! inventions: menu rows 32 pt (context rows 41 pt, label at
//! 52 pt), menu width clamped 168..=256, dialog radius 32 with
//! 24 pt padding and a 400 pt card class, slider track 4 pt with
//! a 20 pt thumb, tooltip delay 500 ms with a 200 ms grace
//! window, toast TTLs 5 s info / 10 s error / busy never expires
//! (the WA Web snackbar rhythm the egui notice already keeps).
//! Placement is the caller's job: helpers render the surface,
//! the caller anchors it (absolute positioning today,
//! `anchored`/`deferred` when the shell lands) and clamps with
//! [`clamp_origin`].
//!
//! Known approximations, stated plainly: font weights are not
//! applied yet
//! (the WDS medium/semibold steps need the bundled font families
//! registered first); the toast surface wears the popup fill,
//! UNVERIFIED against a native snackbar capture.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    canvas, div, point, prelude::*, px, AnyElement, Bounds, Context, Div, MouseButton, PathBuilder,
    Pixels, ScrollHandle, Stateful,
};

use crate::a11y::{self, A11y, Axis, NumericValue};
use crate::icons::{self, Icon};
use crate::theme::{box_shadows, Color, Shadow, Theme};

/// The standing count under which a focus collection
/// answers its one-id rule on the lengths and end
/// samples standing beside its seats alone,
/// hashing nothing and carrying no table: a tray,
/// a menu and a short page register a handful of
/// stops, and the walk over at most this many
/// standing lengths and samples, each answering
/// before any standing id reads, costs less than
/// hashing every id whole or initializing a table
/// the collection may never fill. The first fresh
/// id past it opens the table and drains the
/// standing seats into it in steps,
/// hashing a few standing ids per admission behind
/// it instead of every standing id on that one call.
const FOCUS_ID_SHORT_BELOW: usize = 16;

/// The table's first slot count, twice the short
/// seats, doubling from there whenever a fresh id
/// would stand past three quarters full. Growth
/// opens the doubled table beside the standing one
/// and drains the old slots into it in steps behind
/// the admissions that follow, reinserting the
/// standing hashes the old table already carries,
/// so no standing id hashes again and no admission
/// pays the doubling whole: the fresh id at a
/// growth line pays the grown allocation and one
/// drain step, and the old table leaves whole once
/// its last slot drains. Probing folds the hash
/// halves for its home slot and its stride alike,
/// the stride odd so the sequence walks every
/// slot, so hashes crafted onto one home and
/// stride of the raw hash scatter by the bits the
/// fold brings in instead of gathering onto the
/// one sequence; hashes sharing the folded home
/// and stride alike, a full hash shared included,
/// still probe that one sequence.
const FOCUS_ID_TABLE_FIRST_SLOTS: usize = FOCUS_ID_SHORT_BELOW * 2;

/// The standing short seats one admission drains
/// into the table behind the short line, hashing
/// each as it drains: the first fresh id past the
/// seats hashes this many standing ids beside its
/// own instead of every standing id whole, and the
/// seats drain whole within a few admissions,
/// well ahead of the first growth line.
const FOCUS_ID_MIGRATE_SHORT_PER_ADMIT: usize = 4;

/// The old slots one admission drains into the
/// grown table behind a growth line, occupied or
/// empty: the fresh id at the line reinserts at
/// most this many standing hashes instead of every
/// standing hash whole, and the old table drains
/// whole within an eighth of its slot count in
/// admissions, well ahead of the next growth line.
const FOCUS_ID_MIGRATE_SLOTS_PER_ADMIT: usize = 8;

/// The one-id index a focus collection carries beside
/// its stops, in two shapes by standing count.
/// While the collection stands short it holds only
/// the seat, length and end sample of every
/// standing id and answers on those alone, hashing
/// nothing, allocating nothing and carrying no
/// table whole.
/// Past that the hash and seat of every standing id
/// stand in one open-addressing table opened behind
/// the first fresh id that needs it and boxed, so
/// the index itself never carries or moves the
/// slots and a short collection never pays them;
/// the standing seats drain into it a few per
/// admission, a duplicate behind the crossing
/// answering off the table and the seats not yet
/// drained alike, and the table doubles past three
/// quarters full the same way, the grown table
/// opening beside the old one and its slots
/// draining a few per admission behind the
/// admissions that follow, a duplicate behind the
/// growth answering off either table. A fresh id
/// answers off its hash alone past the short line,
/// a duplicate would carry the same hash, and only
/// a hash hit reads a standing id, the one seat
/// the hash names, so a hash collision between two
/// different ids still admits the second exactly
/// as the plain walk did, the second standing
/// further along the same probe sequence. No
/// crossing is started by a call that admits
/// nothing: a duplicate at the short line opens no
/// table and a duplicate at a growth line grows
/// nothing, each answering in the shape standing
/// before the next fresh id starts the crossing it
/// needs, and a duplicate behind a crossing
/// already started only helps drain it the one
/// step every admission pays there. The index
/// never decides equality alone.
#[derive(Debug)]
pub(crate) struct FocusIdIndex {
    /// Standing seats while the collection stands
    /// short, the first `entries` of them standing,
    /// and the seats not yet drained into the table
    /// behind the short line.
    short: [u32; FOCUS_ID_SHORT_BELOW],
    /// The length of the id each short seat names,
    /// standing beside the seat in the index
    /// itself, saturated where an id outgrows the
    /// word, so the short walk and the undrained
    /// walk behind the crossing answer on these
    /// lengths alone and read a standing id only
    /// where its length names the registering
    /// id's length, or stands saturated beside it.
    short_lengths: [u32; FOCUS_ID_SHORT_BELOW],
    /// The end sample of the id each short seat
    /// names, its first and last four bytes padded
    /// into one word standing beside the seat, so
    /// a same-length seat whose ends move, the
    /// staging digits at a tray id's tail among
    /// them, answers apart with no standing id
    /// reading, and an id of eight bytes at most
    /// stands whole inside its sample and length.
    short_samples: [u64; FOCUS_ID_SHORT_BELOW],
    /// Standing entries the index holds.
    entries: usize,
    /// Hash and seat per slot, a seat of `u32::MAX`
    /// naming an empty slot, standing boxed from the
    /// short line on and doubling past three
    /// quarters full. Fresh ids stand here from the
    /// crossing that opened it on.
    table: Option<Box<[(u64, u32)]>>,
    /// The table a growth line replaced, standing
    /// beside the grown table while its slots drain
    /// into it and leaving whole behind the last
    /// one. Its drained slots stand as they stood,
    /// so a duplicate answers off it whole until it
    /// leaves.
    old: Option<Box<[(u64, u32)]>>,
    /// The next seat or slot to drain: the next
    /// short seat while the short seats drain, the
    /// next old slot while an old table drains, and
    /// past either bound once nothing drains.
    migrate: usize,
}

impl Default for FocusIdIndex {
    fn default() -> Self {
        Self::new()
    }
}

impl FocusIdIndex {
    /// An empty index, the collection opening shape:
    /// no table stands and nothing hashes until the
    /// collection outgrows its short seats.
    pub(crate) fn new() -> Self {
        Self {
            short: [u32::MAX; FOCUS_ID_SHORT_BELOW],
            short_lengths: [0; FOCUS_ID_SHORT_BELOW],
            short_samples: [0; FOCUS_ID_SHORT_BELOW],
            entries: 0,
            table: None,
            old: None,
            migrate: 0,
        }
    }

    /// Whether `id` may register beside the
    /// `standing_count` stops, the standing id at a
    /// seat reading through `id_at`, recording it at
    /// the seat it will stand in when it may. A blank
    /// id never registers, the registry rule whole.
    /// The caller pushes an admitted stop at that
    /// seat and never removes one, so a recorded seat
    /// names its id for the collection's whole life.
    /// A duplicate answers in the shape standing,
    /// short walk or table probe alike, and starts
    /// no crossing; the first fresh id past a line
    /// opens the table or the grown table its own
    /// admission needs and drains one step into it,
    /// the admissions behind it draining the rest a
    /// step at a time.
    pub(crate) fn admits_at<'a>(
        &mut self,
        id: &str,
        standing_count: usize,
        id_at: impl Fn(usize) -> &'a str,
    ) -> bool {
        if id.trim().is_empty() {
            return false;
        }
        let seat = standing_count as u32;
        let sample = focus_id_sample(id.as_bytes());
        let mut checked = false;
        if self.table.is_none() {
            // Short: the standing lengths and end
            // samples alone, no hash and no table, a
            // standing id reading only where its
            // length and sample name this id's, and
            // an id inside its sample whole answering
            // there. Only a fresh id past the seats
            // opens one, and that id stands checked
            // against every standing seat here, so it
            // answers behind the opening without
            // probing the seats not yet drained again.
            for at in 0..self.entries {
                if self.short_names(at, id, sample, &id_at) {
                    return false;
                }
            }
            if self.entries < FOCUS_ID_SHORT_BELOW {
                self.short[self.entries] = seat;
                self.short_lengths[self.entries] =
                    u32::try_from(id.len()).unwrap_or(u32::MAX);
                self.short_samples[self.entries] = sample;
                self.entries += 1;
                return true;
            }
            self.table =
                Some(vec![(0, u32::MAX); FOCUS_ID_TABLE_FIRST_SLOTS].into_boxed_slice());
            self.migrate = 0;
            checked = true;
        }
        // Drain one step of a crossing already
        // standing before answering, so the empty
        // slot the probe names stands for the insert
        // behind it and no drained entry lands on it
        // between the two. A duplicate behind a
        // crossing already started helps drain it
        // this one step; a duplicate at a line not
        // yet crossed starts nothing.
        self.migrate_step(&id_at);
        let hash = focus_id_hash(id);
        if !checked {
            // Probe from the folded home slot to the
            // first empty one, reading a standing id
            // only where its hash stands equal. A
            // duplicate answers here even at a growth
            // line, so it starts no doubling.
            let Some(empty) = focus_id_probe(
                self.table.as_deref().expect("the table stands"),
                hash,
                id,
                &id_at,
            ) else {
                return false;
            };
            // Behind a crossing the standing ids not
            // yet drained answer beside the table: the
            // old table whole while it drains, its
            // drained slots standing as they stood,
            // and the short seats not yet drained on
            // their standing lengths and end samples
            // behind the short line.
            if let Some(old) = self.old.as_deref() {
                if focus_id_probe(old, hash, id, &id_at).is_none() {
                    return false;
                }
            } else if self.migrate < FOCUS_ID_SHORT_BELOW {
                for at in self.migrate..FOCUS_ID_SHORT_BELOW {
                    if self.short_names(at, id, sample, &id_at) {
                        return false;
                    }
                }
            }
            if self.entries * 4
                < self.table.as_deref().expect("the table stands").len() * 3
            {
                self.table.as_deref_mut().expect("the table stands")[empty] =
                    (hash, seat);
                self.entries += 1;
                return true;
            }
            // A fresh id past three quarters full
            // opens the doubled table its admission
            // needs and drains one step of the old
            // slots into it, instead of paying the
            // doubling whole. A drain still standing
            // finishes whole here first, so one old
            // table stands at a time; the drain steps
            // finish each crossing well ahead of the
            // next line, so that finish stands behind
            // no admission the steps already served.
            self.finish_migration(&id_at);
            self.begin_growth();
            self.migrate_step(&id_at);
        }
        let empty =
            focus_id_empty_slot(self.table.as_deref().expect("the table stands"), hash);
        self.table.as_deref_mut().expect("the table stands")[empty] = (hash, seat);
        self.entries += 1;
        true
    }

    /// Whether the short seat at `at` names `id`
    /// whole, its standing length and end sample
    /// answering before its standing id reads, an
    /// id inside its sample whole answering there,
    /// and a longer id reading its standing bytes
    /// only where the length and sample stand the
    /// same, a saturated length standing beside
    /// the sample the same way.
    fn short_names<'a>(
        &self,
        at: usize,
        id: &str,
        sample: u64,
        id_at: &impl Fn(usize) -> &'a str,
    ) -> bool {
        let length = self.short_lengths[at];
        let exact = length as usize == id.len();
        self.short_samples[at] == sample
            && ((exact && id.len() <= 8)
                || ((exact || length == u32::MAX)
                    && id_at(self.short[at] as usize) == id))
    }

    /// Drain one step of the crossing standing, if
    /// one stands: a few short seats hashing into
    /// the table behind the short line, or a few
    /// old slots reinserting their standing hashes
    /// into the grown table behind a growth line,
    /// the old table leaving whole behind its last
    /// slot.
    fn migrate_step<'a>(&mut self, id_at: &impl Fn(usize) -> &'a str) {
        if self.old.is_some() {
            self.migrate_old(FOCUS_ID_MIGRATE_SLOTS_PER_ADMIT);
        } else if self.table.is_some() && self.migrate < FOCUS_ID_SHORT_BELOW {
            let end = (self.migrate + FOCUS_ID_MIGRATE_SHORT_PER_ADMIT)
                .min(FOCUS_ID_SHORT_BELOW);
            while self.migrate < end {
                let seat = self.short[self.migrate];
                self.migrate += 1;
                let hash = focus_id_hash(id_at(seat as usize));
                let table = self.table.as_deref_mut().expect("the table stands");
                let slot = focus_id_empty_slot(table, hash);
                table[slot] = (hash, seat);
            }
        }
    }

    /// Drain up to `budget` old slots into the grown
    /// table, each standing hash and seat
    /// reinserting as it stands and no id hashing
    /// again, the old table leaving whole once its
    /// last slot drains.
    fn migrate_old(&mut self, budget: usize) {
        let Some(old) = self.old.as_deref() else {
            return;
        };
        let end = self.migrate.saturating_add(budget).min(old.len());
        while self.migrate < end {
            let (hash, seat) =
                self.old.as_deref().expect("the old table stands")[self.migrate];
            self.migrate += 1;
            if seat == u32::MAX {
                continue;
            }
            let table = self.table.as_deref_mut().expect("the table stands");
            let slot = focus_id_empty_slot(table, hash);
            table[slot] = (hash, seat);
        }
        if self.migrate >= self.old.as_deref().expect("the old table stands").len() {
            self.old = None;
        }
    }

    /// Finish the drain standing whole, ahead of a
    /// growth line opening the next one, so one old
    /// table stands at a time.
    fn finish_migration<'a>(&mut self, id_at: &impl Fn(usize) -> &'a str) {
        if self.old.is_some() {
            self.migrate_old(usize::MAX);
        } else {
            while self.table.is_some() && self.migrate < FOCUS_ID_SHORT_BELOW {
                self.migrate_step(id_at);
            }
        }
    }

    /// Open the doubled table beside the standing
    /// one, a fresh id having crossed three
    /// quarters full: the standing table stands as
    /// the old one draining into the grown table a
    /// step at a time behind the admissions that
    /// follow, and fresh ids stand in the grown
    /// table from here on.
    fn begin_growth(&mut self) {
        let Some(old) = self.table.take() else {
            return;
        };
        self.table = Some(vec![(0, u32::MAX); old.len() * 2].into_boxed_slice());
        self.old = Some(old);
        self.migrate = 0;
    }
}

/// The home slot and stride `hash` probes by in a
/// table masking with `mask`: the hash halves fold
/// for the home and the hash quarters fold for the
/// stride, odd so the sequence walks every slot.
/// Hashes crafted onto one home and stride of the
/// raw hash scatter by the bits the fold brings in
/// from the other half and quarters; hashes
/// sharing the folded home and stride alike still
/// probe that one sequence.
fn focus_id_home_step(hash: u64, mask: usize) -> (usize, usize) {
    let home = (hash ^ (hash >> 32)) as usize & mask;
    let step = (((hash >> 16) ^ (hash >> 48)) as usize & mask) | 1;
    (home, step)
}

/// The first empty slot on `hash`'s probe sequence,
/// the table standing at most three quarters full
/// of the entries it carries and the odd stride
/// walking every slot, so the sequence always
/// reaches one.
fn focus_id_empty_slot(table: &[(u64, u32)], hash: u64) -> usize {
    let mask = table.len() - 1;
    let (mut slot, step) = focus_id_home_step(hash, mask);
    while table[slot].1 != u32::MAX {
        slot = (slot + step) & mask;
    }
    slot
}

/// The first empty slot on `hash`'s probe sequence
/// where `id` stands nowhere in the table, reading
/// a standing id only where its hash stands equal,
/// and nothing where a standing id names `id`
/// whole, the duplicate answering there.
fn focus_id_probe<'a>(
    table: &[(u64, u32)],
    hash: u64,
    id: &str,
    id_at: &impl Fn(usize) -> &'a str,
) -> Option<usize> {
    let mask = table.len() - 1;
    let (mut slot, step) = focus_id_home_step(hash, mask);
    loop {
        let (standing_hash, standing_seat) = table[slot];
        if standing_seat == u32::MAX {
            return Some(slot);
        }
        if standing_hash == hash && id_at(standing_seat as usize) == id {
            return None;
        }
        slot = (slot + step) & mask;
    }
}

/// The end sample one short seat stands beside
/// its id by: the id's first and last four
/// bytes, each padded with zeroes where the id
/// stands shorter and packed into one word, read
/// off the id's ends alone however long it
/// stands. The sample and the length name an id
/// of eight bytes at most whole, the two halves
/// overlapping or padding behind every byte it
/// carries, and name a longer id at its ends
/// alone, its middle answering on the standing
/// bytes where the sample stands the same.
fn focus_id_sample(bytes: &[u8]) -> u64 {
    fn half(bytes: &[u8]) -> u64 {
        let mut padded = [0u8; 4];
        padded[..bytes.len()].copy_from_slice(bytes);
        u64::from(u32::from_le_bytes(padded))
    }
    let head = half(&bytes[..bytes.len().min(4)]);
    let tail = half(&bytes[bytes.len().saturating_sub(4)..]);
    head | (tail << 32)
}

/// One focus id's index hash: the id's length and
/// its bytes in eight byte chunks, a four, two and
/// one byte tail behind them, each chunk folding
/// by one rotate, xor and multiply instead of the
/// standard hasher's keyed rounds over the same
/// bytes whole. An id past three chunks hashes
/// its length and its head, middle and tail
/// chunks alone, read off three places in the id
/// however long it stands instead of every chunk
/// whole on every registration and drain step
/// behind the seats. The value never leaves the
/// collection and equality never rests on it
/// alone, a hash hit reading the standing id
/// whole before a duplicate answers, so the fold
/// needs no keying and two long ids sharing
/// their sampled chunks still tell apart on
/// their standing bytes behind the one probe
/// sequence they share; a murmur final mix
/// stands behind the fold on the sampled path
/// and the whole path alike, so sequential ids
/// sharing one prefix, long sampled ids
/// included, scatter over the home slots
/// instead of gathering where their last
/// digits left the fold's low bits; a set of
/// ids crafted onto one folded home and
/// stride, a full hash shared included, still
/// probes that one sequence.
fn focus_id_hash(id: &str) -> u64 {
    fn add(hash: u64, value: u64) -> u64 {
        (hash.rotate_left(5) ^ value).wrapping_mul(0x517c_c1b7_2722_0a95)
    }
    let bytes = id.as_bytes();
    let mut hash = add(0, id.len() as u64);
    if bytes.len() > 24 {
        let middle = bytes.len() / 2 - 4;
        for chunk in [&bytes[..8], &bytes[middle..middle + 8], &bytes[bytes.len() - 8..]] {
            hash = add(hash, u64::from_le_bytes(chunk.try_into().expect("the chunk stands")));
        }
    } else {
        let mut rest = bytes;
        while let Some((chunk, tail)) = rest.split_first_chunk::<8>() {
            hash = add(hash, u64::from_le_bytes(*chunk));
            rest = tail;
        }
        if let Some((chunk, tail)) = rest.split_first_chunk::<4>() {
            hash = add(hash, u64::from(u32::from_le_bytes(*chunk)));
            rest = tail;
        }
        if let Some((chunk, tail)) = rest.split_first_chunk::<2>() {
            hash = add(hash, u64::from(u16::from_le_bytes(*chunk)));
            rest = tail;
        }
        if let Some((&byte, _)) = rest.split_first() {
            hash = add(hash, u64::from(byte));
        }
    }
    // The murmur final mix behind both paths:
    // every output bit answers on every folded
    // bit, so sequential ids sharing one prefix
    // scatter over the home slots instead of
    // gathering where their last digits left
    // the fold's low bits, the sampled long ids
    // whose tail chunk carries those digits
    // included.
    hash ^= hash >> 33;
    hash = hash.wrapping_mul(0xff51_afd7_ed55_8ccd);
    hash ^= hash >> 33;
    hash = hash.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    hash ^ (hash >> 33)
}

/// Whether `haystack` contains `needle`, where `needle`
/// stands already lowercased by the caller: exactly
/// `haystack.to_lowercase().contains(needle)`, without
/// allocating the folded haystack when both sides are
/// ASCII (the common roster and catalog row). A
/// non-ASCII side keeps the allocating fold, so Unicode
/// casing answers stay identical.
#[must_use]
pub(crate) fn contains_lowercased(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle.is_ascii() {
        haystack
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
    } else {
        haystack.to_lowercase().contains(needle)
    }
}

/// Whether `haystack` starts with `needle`, where
/// `needle` stands already lowercased: the
/// [`contains_lowercased`] rule at the head of the row.
#[must_use]
pub(crate) fn starts_lowercased(haystack: &str, needle: &str) -> bool {
    if haystack.is_ascii() && needle.is_ascii() {
        haystack.len() >= needle.len()
            && haystack.as_bytes()[..needle.len()].eq_ignore_ascii_case(needle.as_bytes())
    } else {
        haystack.to_lowercase().starts_with(needle)
    }
}

/// Whether `haystack` equals `needle`, where `needle`
/// stands already lowercased: the
/// [`contains_lowercased`] rule over the whole row.
#[must_use]
pub(crate) fn eq_lowercased(haystack: &str, needle: &str) -> bool {
    if haystack.is_ascii() && needle.is_ascii() {
        haystack.eq_ignore_ascii_case(needle)
    } else {
        haystack.to_lowercase() == needle
    }
}

// ----------------------------------------------------------------
// Shared keyboard vocabulary
// ----------------------------------------------------------------

/// The keys every primitive answers, mapped by the caller from
/// GPUI key events so the state logic stays window-free.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavKey {
    /// Arrow up.
    Up,
    /// Arrow down.
    Down,
    /// Arrow left.
    Left,
    /// Arrow right.
    Right,
    /// Home.
    Home,
    /// End.
    End,
    /// Page up.
    PageUp,
    /// Page down.
    PageDown,
    /// Enter or Space: activate the highlighted row.
    Activate,
    /// Escape: dismiss without picking.
    Escape,
    /// Tab: move focus forward (dialog trap, menu cycle).
    Tab,
    /// Shift+Tab: move focus backward.
    BackTab,
    /// A printable character: menu typeahead.
    Char(char),
}

// ----------------------------------------------------------------
// Menu and context menu
// ----------------------------------------------------------------

/// Narrowest a popup menu may be; it hugs its longest label.
pub const MENU_MIN_W: f32 = 168.0;
/// Widest a standard popup menu may be; longer labels truncate.
pub const MENU_MAX_W: f32 = 256.0;
/// Standard menu row height.
pub const MENU_ROW_H: f32 = 32.0;
/// Context menu row height, measured from the native frame.
pub const CONTEXT_ROW_H: f32 = 41.0;
/// Context menu vertical frame padding (9 pt, native frame).
pub const CONTEXT_PAD_Y: f32 = 9.0;

/// One menu row. Build with [`MenuItem::new`] and the builder
/// methods; separators and disabled rows are never highlighted
/// or picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    /// Row label.
    pub label: String,
    /// Optional glyph rendered in the icon gutter. The caller
    /// supplies the WDS glyph string; this module draws no icons
    /// of its own.
    pub icon: Option<String>,
    /// A facade icon for the gutter, painted through the
    /// shared `icons` paths in the row ink. Stands beside
    /// the glyph string form; the facade icon wins when
    /// both stand.
    pub glyph_icon: Option<Icon>,
    /// Right-aligned shortcut hint. Only for shortcuts that
    /// really exist.
    pub hint: Option<String>,
    /// Destructive tail row: danger ink.
    pub danger: bool,
    /// Visible but not pickable.
    pub disabled: bool,
    /// Hairline divider instead of a row.
    pub separator: bool,
    /// Trailing chevron: a flyout opens beside this row.
    pub submenu: bool,
    /// Whether the submenu flyout stands open now, for
    /// the expanded state beside the chevron.
    pub submenu_expanded: bool,
    /// A label color dot in the gutter, the label
    /// checklist row's identity seat.
    pub dot: Option<Color>,
    /// Checkable row state: the label checklist paints
    /// its check at the right edge and carries the
    /// checkbox node instead of a plain menu item.
    pub checked: Option<bool>,
}

impl MenuItem {
    /// A plain pickable row.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            glyph_icon: None,
            hint: None,
            danger: false,
            disabled: false,
            separator: false,
            submenu: false,
            submenu_expanded: false,
            dot: None,
            checked: None,
        }
    }

    /// A destructive row.
    #[must_use]
    pub fn danger(label: impl Into<String>) -> Self {
        Self { danger: true, ..Self::new(label) }
    }

    /// A divider between row groups.
    #[must_use]
    pub fn separator() -> Self {
        Self { separator: true, ..Self::new("") }
    }

    /// This row with an icon-gutter glyph.
    #[must_use]
    pub fn icon(mut self, glyph: impl Into<String>) -> Self {
        self.icon = Some(glyph.into());
        self
    }

    /// This row with a facade icon in the gutter.
    #[must_use]
    pub fn with_icon(mut self, icon: Icon) -> Self {
        self.glyph_icon = Some(icon);
        self
    }

    /// This row with a shortcut hint.
    #[must_use]
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// This row disabled.
    #[must_use]
    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }

    /// This row opening a submenu flyout.
    #[must_use]
    pub fn submenu(mut self) -> Self {
        self.submenu = true;
        self
    }

    /// This submenu row with its flyout standing open.
    #[must_use]
    pub fn submenu_expanded(mut self, expanded: bool) -> Self {
        self.submenu_expanded = expanded;
        self
    }

    /// This row with a label color dot in the gutter.
    #[must_use]
    pub fn with_dot(mut self, dot: Color) -> Self {
        self.dot = Some(dot);
        self
    }

    /// This row as a checkable checklist row.
    #[must_use]
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    /// Whether keyboard navigation may land on this row.
    #[must_use]
    pub fn pickable(&self) -> bool {
        !self.separator && !self.disabled
    }
}

/// What one key did to a menu, so the caller can react (run the
/// picked action, return focus to the trigger) without diffing
/// state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuOutcome {
    /// Nothing changed.
    None,
    /// The highlight moved.
    Highlighted,
    /// A row was picked; the menu is now closed.
    Picked(usize),
    /// Dismissed without picking; the menu is now closed.
    Closed,
}

/// Menu open/highlight state, owned by the caller entity. The
/// item list itself stays with the caller and is passed to each
/// call, so rows can be rebuilt per frame without stale copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MenuState {
    /// Whether the menu stands open.
    pub open: bool,
    /// Highlighted row index, always pickable when `Some`.
    pub highlighted: Option<usize>,
}

impl MenuState {
    /// A closed menu.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Open with the first pickable row highlighted (keyboard
    /// entry from the trigger).
    pub fn open_first(&mut self, items: &[MenuItem]) {
        self.open = true;
        self.highlighted = items.iter().position(MenuItem::pickable);
    }

    /// Open with the last pickable row highlighted (ArrowUp
    /// entry from the trigger).
    pub fn open_last(&mut self, items: &[MenuItem]) {
        self.open = true;
        self.highlighted = items.iter().rposition(MenuItem::pickable);
    }

    /// Open with nothing highlighted (pointer entry: the hover
    /// wash is the highlight until the keyboard speaks).
    pub fn open_pointer(&mut self) {
        self.open = true;
        self.highlighted = None;
    }

    /// Close and clear the highlight. The caller returns focus
    /// to the trigger; this state holds no focus handle.
    pub fn close(&mut self) {
        self.open = false;
        self.highlighted = None;
    }

    /// Move the highlight by `delta` pickable rows, wrapping at
    /// both ends, skipping separators and disabled rows.
    pub fn move_highlight(&mut self, items: &[MenuItem], delta: i32) {
        // Count and walk the pickable rows in place:
        // collecting their indices allocated on every
        // arrow press for a list the caller already owns.
        let count = items.iter().filter(|item| item.pickable()).count();
        if count == 0 {
            self.highlighted = None;
            return;
        }
        let current = self.highlighted.and_then(|index| {
            items
                .iter()
                .enumerate()
                .filter(|(_, item)| item.pickable())
                .position(|(at, _)| at == index)
        });
        let next = match current {
            Some(position) => {
                // Wide math: an extreme delta beside a
                // standing position overflowed i32
                // before the wrap could land.
                let len = count as i64;
                ((position as i64 + i64::from(delta)).rem_euclid(len)) as usize
            }
            None if delta < 0 => count - 1,
            None => 0,
        };
        self.highlighted = items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.pickable())
            .map(|(index, _)| index)
            .nth(next);
    }

    /// Typeahead: highlight the next pickable row whose label
    /// starts with `ch` (case-insensitive), cycling past the
    /// current row so repeated presses walk the matches.
    pub fn typeahead(&mut self, items: &[MenuItem], ch: char) {
        if items.is_empty() {
            return;
        }
        // A stale highlight near the ceiling wraps
        // into the list instead of overflowing the
        // start and offset adds.
        let start = self.highlighted.map_or(0, |index| index.saturating_add(1) % items.len());
        let found = (0..items.len()).map(|offset| start.saturating_add(offset) % items.len()).find(|&index| {
            items[index].pickable()
                && items[index]
                    .label
                    .chars()
                    .next()
                    .is_some_and(|first| first.eq_ignore_ascii_case(&ch))
        });
        if let Some(index) = found {
            self.highlighted = Some(index);
        }
    }

    /// Pick a row by index (pointer click). Returns the index
    /// and closes, or `None` for a separator/disabled row, which
    /// leaves the menu open.
    pub fn pick(&mut self, items: &[MenuItem], index: usize) -> Option<usize> {
        if items.get(index).is_some_and(MenuItem::pickable) {
            self.close();
            Some(index)
        } else {
            None
        }
    }

    /// One keyboard step inside the menu trap, the modal
    /// rule the popovers share: Down, Right, Home and Tab
    /// enter at the first pickable row and Up, End and
    /// Shift+Tab at the last while no highlight stands (a
    /// pointer open), Tab and Shift+Tab cycle the rows
    /// and never walk the surface behind the menu,
    /// Escape closes and Activate picks the highlight.
    /// Right on a standing highlight is the caller's
    /// submenu key, not a move. A menu with no pickable
    /// row answers `None` and the caller holds the press.
    pub fn handle_key(&mut self, items: &[MenuItem], key: NavKey) -> MenuOutcome {
        if !self.open {
            return MenuOutcome::None;
        }
        match key {
            NavKey::Down => {
                self.move_highlight(items, 1);
                MenuOutcome::Highlighted
            }
            NavKey::Up => {
                self.move_highlight(items, -1);
                MenuOutcome::Highlighted
            }
            NavKey::Home => {
                self.highlighted = items.iter().position(MenuItem::pickable);
                if self.highlighted.is_some() {
                    MenuOutcome::Highlighted
                } else {
                    MenuOutcome::None
                }
            }
            NavKey::End => {
                self.highlighted = items.iter().rposition(MenuItem::pickable);
                if self.highlighted.is_some() {
                    MenuOutcome::Highlighted
                } else {
                    MenuOutcome::None
                }
            }
            NavKey::Right if self.highlighted.is_none() => {
                self.highlighted = items.iter().position(MenuItem::pickable);
                if self.highlighted.is_some() {
                    MenuOutcome::Highlighted
                } else {
                    MenuOutcome::None
                }
            }
            NavKey::Activate => match self.highlighted {
                Some(index) => match self.pick(items, index) {
                    Some(picked) => MenuOutcome::Picked(picked),
                    None => MenuOutcome::None,
                },
                None => MenuOutcome::None,
            },
            NavKey::Tab => {
                self.move_highlight(items, 1);
                if self.highlighted.is_some() {
                    MenuOutcome::Highlighted
                } else {
                    MenuOutcome::None
                }
            }
            NavKey::BackTab => {
                self.move_highlight(items, -1);
                if self.highlighted.is_some() {
                    MenuOutcome::Highlighted
                } else {
                    MenuOutcome::None
                }
            }
            NavKey::Escape => {
                self.close();
                MenuOutcome::Closed
            }
            NavKey::Char(ch) => {
                self.typeahead(items, ch);
                MenuOutcome::Highlighted
            }
            NavKey::Left | NavKey::Right | NavKey::PageUp | NavKey::PageDown => {
                MenuOutcome::None
            }
        }
    }
}

/// A context menu: menu state plus the point it opened at. The
/// caller clamps the origin into the window with
/// [`clamp_origin`] before rendering.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ContextMenuState {
    /// The shared menu state.
    pub menu: MenuState,
    /// Open point, window coordinates.
    pub origin: (f32, f32),
}

impl ContextMenuState {
    /// A closed context menu.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Open at a point (right-click), pointer entry.
    pub fn open_at(&mut self, x: f32, y: f32) {
        self.origin = (x, y);
        self.menu.open_pointer();
    }

    /// Close.
    pub fn close(&mut self) {
        self.menu.close();
    }
}

// ----------------------------------------------------------------
// Dialog
// ----------------------------------------------------------------

/// How a dialog ended. The caller runs the confirmed action;
/// cancel and confirm are the only exits, never a silent close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogOutcome {
    /// Still open.
    None,
    /// The confirming action was chosen.
    Confirmed,
    /// Cancel, Escape or backdrop click.
    Cancelled,
}

/// Centered-dialog state: open flag plus the focus trap. Focus
/// indices run over the dialog's focusable controls in tab
/// order; the caller maps the index to its focus handles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DialogState {
    /// Whether the dialog stands open.
    pub open: bool,
    /// Focused control index inside the trap.
    pub focus_index: usize,
    /// How many controls the trap cycles through.
    pub focus_count: usize,
}

impl DialogState {
    /// A closed dialog trapping `focus_count` controls.
    #[must_use]
    pub fn new(focus_count: usize) -> Self {
        Self { open: false, focus_index: 0, focus_count }
    }

    /// Open with focus on the safe action (index 0, the cancel
    /// side), the native confirmation rule.
    pub fn open(&mut self) {
        self.open = true;
        self.focus_index = 0;
    }

    /// Close without an outcome (the caller already has one).
    pub fn close(&mut self) {
        self.open = false;
    }

    /// A pointer click on one trapped control moves the
    /// trap to it, so the ring, the next Enter and the
    /// next Tab all agree with the control just touched,
    /// the egui focus-follows-click rule. An index the
    /// trap does not hold changes nothing.
    pub fn focus_click(&mut self, index: usize) {
        if self.open && index < self.focus_count {
            self.focus_index = index;
        }
    }

    /// One keyboard step inside the trap: Tab and Shift+Tab
    /// cycle and never leave, Escape cancels.
    pub fn handle_key(&mut self, key: NavKey) -> DialogOutcome {
        if !self.open {
            return DialogOutcome::None;
        }
        match key {
            NavKey::Escape => {
                self.close();
                DialogOutcome::Cancelled
            }
            NavKey::Tab if self.focus_count > 0 => {
                // Wrap by comparison: a stale focus index
                // beside a huge trap count overflowed the
                // add before the modulo could land.
                let current = self.focus_index % self.focus_count;
                self.focus_index = if current + 1 < self.focus_count { current + 1 } else { 0 };
                DialogOutcome::None
            }
            NavKey::BackTab if self.focus_count > 0 => {
                let current = self.focus_index % self.focus_count;
                self.focus_index =
                    if current == 0 { self.focus_count - 1 } else { current - 1 };
                DialogOutcome::None
            }
            _ => DialogOutcome::None,
        }
    }

    /// A click on the scrim cancels; a click on the card never
    /// reaches this (the card sits a layer above).
    pub fn backdrop_click(&mut self) -> DialogOutcome {
        if self.open {
            self.close();
            DialogOutcome::Cancelled
        } else {
            DialogOutcome::None
        }
    }

    /// The confirming action was chosen.
    pub fn confirm(&mut self) -> DialogOutcome {
        if self.open {
            self.close();
            DialogOutcome::Confirmed
        } else {
            DialogOutcome::None
        }
    }

    /// The content width for the 400 pt dialog class (352 of
    /// content inside 24 pt padding), yielding on narrow windows
    /// so the card keeps a 16 pt margin from each edge.
    #[must_use]
    pub fn content_width(window_width: f32) -> f32 {
        // A stray window width rests at the preference
        // instead of collapsing the dialog content.
        if window_width.is_finite() {
            352.0_f32.min((window_width.clamp(0.0, 16_384.0) - 80.0).max(0.0))
        } else {
            352.0
        }
    }

    /// The card width that content sits in: the 400 pt class,
    /// yielding to a 16 pt margin on each side of a narrow
    /// window instead of overflowing it.
    #[must_use]
    pub fn card_width(window_width: f32) -> f32 {
        Self::content_width(window_width) + 48.0
    }
}

// ----------------------------------------------------------------
// Combobox
// ----------------------------------------------------------------

/// Combobox state: query text, open flag, highlight over the
/// filtered options. Unlike the menu, arrow movement clamps at
/// both ends instead of wrapping (the country-picker rule the
/// egui shell already ships).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ComboboxState {
    /// Whether the option list stands open.
    pub open: bool,
    /// Filter text.
    pub query: String,
    /// Highlighted position inside the filtered list.
    pub highlighted: usize,
    /// Selected option index in the caller's full list.
    pub selected: Option<usize>,
}

impl ComboboxState {
    /// A closed combobox with no selection.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Indices of the options matching the query
    /// (case-insensitive substring), in caller order.
    #[must_use]
    pub fn filtered(&self, options: &[String]) -> Vec<usize> {
        let query = self.query.to_lowercase();
        options
            .iter()
            .enumerate()
            .filter(|(_, option)| contains_lowercased(option, &query))
            .map(|(index, _)| index)
            .collect()
    }

    /// How many options match, without collecting the
    /// filtered indices the arrow keys only count.
    fn filtered_count(&self, options: &[String]) -> usize {
        let query = self.query.to_lowercase();
        options.iter().filter(|option| contains_lowercased(option, &query)).count()
    }

    /// The caller index of the `at`th matching option,
    /// without collecting the filtered indices a pick
    /// reads one entry from.
    fn filtered_nth(&self, options: &[String], at: usize) -> Option<usize> {
        let query = self.query.to_lowercase();
        options
            .iter()
            .enumerate()
            .filter(|(_, option)| contains_lowercased(option, &query))
            .map(|(index, _)| index)
            .nth(at)
    }

    /// Replace the query: the list opens and the highlight
    /// returns to the first match.
    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
        self.open = true;
        self.highlighted = 0;
    }

    /// Move the highlight by `delta`, clamped to the filtered
    /// list: it rests on the first/last match, never wraps.
    pub fn move_highlight(&mut self, options: &[String], delta: i32) {
        let len = self.filtered_count(options);
        if len == 0 {
            self.highlighted = 0;
            return;
        }
        let highlighted = i64::try_from(self.highlighted).unwrap_or(i64::MAX);
        let last = i64::try_from(len - 1).unwrap_or(i64::MAX);
        let next = highlighted.saturating_add(i64::from(delta)).clamp(0, last);
        self.highlighted = usize::try_from(next).unwrap_or(0);
    }

    /// Pick the highlighted option: records the selection,
    /// closes, clears the query, returns the caller's index.
    pub fn pick_highlighted(&mut self, options: &[String]) -> Option<usize> {
        let index = self.filtered_nth(options, self.highlighted)?;
        self.selected = Some(index);
        self.open = false;
        self.query.clear();
        self.highlighted = 0;
        Some(index)
    }

    /// One keyboard step. Returns the picked index on Activate,
    /// `None` otherwise (Escape closes, arrows move or open).
    pub fn handle_key(&mut self, options: &[String], key: NavKey) -> Option<usize> {
        match key {
            NavKey::Down => {
                if self.open {
                    self.move_highlight(options, 1);
                } else {
                    self.open = true;
                }
                None
            }
            NavKey::Up => {
                if self.open {
                    self.move_highlight(options, -1);
                } else {
                    self.open = true;
                }
                None
            }
            NavKey::Activate if self.open => self.pick_highlighted(options),
            NavKey::Escape => {
                self.open = false;
                None
            }
            _ => None,
        }
    }
}

// ----------------------------------------------------------------
// Slider
// ----------------------------------------------------------------

/// Slider state: a snapped value inside a range. Pointer
/// position enters as a fraction of the track, so the geometry
/// stays with the render helper and the logic stays pure.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SliderState {
    /// Range low end.
    pub min: f32,
    /// Range high end.
    pub max: f32,
    /// Snap step; `0.0` means continuous.
    pub step: f32,
    /// Current value, always inside the range and on a step.
    pub value: f32,
    /// Whether a drag is in flight.
    pub dragging: bool,
}

impl SliderState {
    /// A slider over `min..=max` resting at `value`, snapped.
    #[must_use]
    pub fn new(min: f32, max: f32, step: f32, value: f32) -> Self {
        // A non-finite bound or step rests at a sane
        // range instead of poisoning every later clamp.
        let min = if min.is_finite() { min.clamp(-16_384.0, 16_384.0) } else { 0.0 };
        let max = if max.is_finite() { max.clamp(min, 16_384.0) } else { min };
        let step = if step.is_finite() { step.clamp(0.0, 16_384.0) } else { 0.0 };
        let mut state = Self { min, max, step, value: min, dragging: false };
        state.set_value(value);
        state
    }

    /// Set the value, clamped to the range and snapped to the
    /// step grid anchored at `min`. Non-finite input is ignored:
    /// a broken pointer read must not slam the thumb to an end.
    pub fn set_value(&mut self, value: f32) {
        if !value.is_finite() {
            return;
        }
        let clamped = value.clamp(self.min, self.max);
        self.value = if self.step > 0.0 {
            let snapped = self.min + ((clamped - self.min) / self.step).round() * self.step;
            snapped.clamp(self.min, self.max)
        } else {
            clamped
        };
    }

    /// The value as a fraction of the track, `0.0..=1.0`.
    #[must_use]
    pub fn fraction(&self) -> f32 {
        if self.max <= self.min {
            return 0.0;
        }
        let fraction = (self.value - self.min) / (self.max - self.min);
        if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 0.0 }
    }

    /// Set from a pointer fraction of the track (tap or drag).
    pub fn set_fraction(&mut self, fraction: f32) {
        if fraction.is_finite() {
            let next = self.min + fraction.clamp(0.0, 1.0) * (self.max - self.min);
            // A range spanning the finite extremes
            // overflows the interpolation; the pointer
            // still lands on the end it pointed at.
            if next.is_finite() {
                self.set_value(next);
            } else if fraction >= 0.5 {
                self.set_value(self.max);
            } else {
                self.set_value(self.min);
            }
        }
    }

    /// Step by `count` steps (keyboard arrows); a continuous
    /// slider steps by a hundredth of its range.
    pub fn step_by(&mut self, count: i32) {
        let unit = if self.step > 0.0 { self.step } else { (self.max - self.min) / 100.0 };
        let next = self.value + unit * count as f32;
        // A huge range can overflow the step product to
        // infinity, which set_value rightly ignores as a
        // broken read; a keyboard step still lands on
        // the end it was heading for.
        if next.is_finite() {
            self.set_value(next);
        } else if count > 0 {
            self.set_value(self.max);
        } else if count < 0 {
            self.set_value(self.min);
        }
    }

    /// One keyboard step: arrows step, Home/End jump,
    /// PageUp/PageDown step by ten. Returns whether the value
    /// moved, so the caller only notifies on a real change.
    pub fn handle_key(&mut self, key: NavKey) -> bool {
        let before = self.value;
        match key {
            NavKey::Right | NavKey::Up => self.step_by(1),
            NavKey::Left | NavKey::Down => self.step_by(-1),
            NavKey::PageUp => self.step_by(10),
            NavKey::PageDown => self.step_by(-10),
            NavKey::Home => self.set_value(self.min),
            NavKey::End => self.set_value(self.max),
            _ => {}
        }
        self.value != before
    }
}

// ----------------------------------------------------------------
// Popover, tooltip, toast
// ----------------------------------------------------------------

/// Which side of its anchor a popover hangs from. The caller
/// flips the placement when the preferred side has no room;
/// [`clamp_origin`] is the final guard either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Placement {
    /// Below the anchor, left edges aligned.
    #[default]
    Below,
    /// Above the anchor, left edges aligned.
    Above,
    /// Below the anchor, right edges aligned (kebab menus).
    BelowEnd,
    /// Above the anchor, right edges aligned.
    AboveEnd,
}

/// Popover open state. Content and anchoring stay with the
/// caller; this is the toggle/dismiss logic only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PopoverState {
    /// Whether the popover stands open.
    pub open: bool,
    /// Preferred placement.
    pub placement: Placement,
}

impl PopoverState {
    /// A closed popover with the default placement.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Toggle from the trigger.
    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    /// Dismiss (Escape or outside click).
    pub fn close(&mut self) {
        self.open = false;
    }

    /// One keyboard step: Escape dismisses, everything else is
    /// the content's business.
    pub fn handle_key(&mut self, key: NavKey) -> bool {
        if self.open && key == NavKey::Escape {
            self.close();
            true
        } else {
            false
        }
    }
}

/// Clamp a floating surface's origin so the whole surface stays
/// inside the viewport with `margin` to spare. A surface larger
/// than the viewport pins to the margin instead of going
/// negative.
#[must_use]
pub fn clamp_origin(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    viewport: (f32, f32),
    margin: f32,
) -> (f32, f32) {
    // A stray non-finite read rests at the margin instead
    // of painting the surface at NaN geometry, and a
    // stray margin rests at zero.
    let margin = if margin.is_finite() { margin.clamp(0.0, 16_384.0) } else { 0.0 };
    let clamp_axis = |origin: f32, size: f32, extent: f32| {
        let size = if size.is_finite() { size.clamp(0.0, 16_384.0) } else { 0.0 };
        let extent = if extent.is_finite() { extent.clamp(0.0, 16_384.0) } else { 0.0 };
        let max = (extent - size - margin).max(margin);
        if origin.is_finite() { origin.clamp(margin, max) } else { margin }
    };
    (clamp_axis(x, width, viewport.0), clamp_axis(y, height, viewport.1))
}

/// How long the pointer must rest before a tooltip shows.
pub const TOOLTIP_DELAY: Duration = Duration::from_millis(500);
/// How long a shown tooltip survives crossing to a neighbour.
pub const TOOLTIP_GRACE: Duration = Duration::from_millis(200);

/// Tooltip timing state across neighbouring controls,
/// driven by the caller's clock in milliseconds, porting
/// the egui interaction contract whole: a bubble shows
/// only after the pointer rests still on one control for
/// [`TOOLTIP_DELAY`] (moving within the control restarts
/// the stillness clock, egui's
/// `show_tooltips_only_when_still`), and crossing to a
/// neighbour inside [`TOOLTIP_GRACE`] of the last bubble
/// closing shows the neighbour's bubble at once instead
/// of charging the delay again. GPUI's built-in tooltip
/// carries the delay but no grace across stops, so the
/// rail owns this state and paints the shared bubble
/// itself.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TooltipState {
    pending: Option<(String, u64)>,
    shown: Option<String>,
    grace_until_ms: Option<u64>,
}

impl TooltipState {
    /// No hover, nothing shown, no grace standing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The pointer entered `target`. A bubble already
    /// standing, or one that closed inside the grace
    /// window, hands over at once; otherwise the
    /// stillness clock starts.
    pub fn enter(&mut self, target: &str, now_ms: u64) {
        if self.shown.as_deref() == Some(target) {
            return;
        }
        let in_grace = self.grace_until_ms.is_some_and(|until| now_ms <= until);
        if self.shown.is_some() || in_grace {
            self.shown = Some(target.to_owned());
            self.pending = None;
        } else {
            self.pending = Some((target.to_owned(), now_ms));
        }
        self.grace_until_ms = None;
    }

    /// The pointer moved within `target`: while no bubble
    /// stands for it the stillness clock restarts, so the
    /// bubble waits for the pointer to settle.
    pub fn move_within(&mut self, target: &str, now_ms: u64) {
        if self.shown.as_deref() != Some(target) {
            self.pending = Some((target.to_owned(), now_ms));
        }
    }

    /// The pointer left `target`. A standing bubble
    /// closes and leaves the grace window behind; a
    /// pending one simply never shows.
    pub fn leave(&mut self, target: &str, now_ms: u64) {
        if self.shown.as_deref() == Some(target) {
            self.shown = None;
            self.grace_until_ms = Some(now_ms.saturating_add(TOOLTIP_GRACE.as_millis() as u64));
        }
        if self.pending.as_ref().is_some_and(|(pending, _)| pending == target) {
            self.pending = None;
        }
    }

    /// When the pending bubble comes due, for the caller
    /// to arm its wake; `None` when nothing is pending.
    #[must_use]
    pub fn pending_deadline_ms(&self) -> Option<u64> {
        self.pending.as_ref().map(|(_, since)| since.saturating_add(TOOLTIP_DELAY.as_millis() as u64))
    }

    /// The target whose bubble paints at `now_ms`,
    /// settling a due pending bubble into the shown one.
    pub fn visible_target(&mut self, now_ms: u64) -> Option<&str> {
        if self.shown.is_none()
            && self.pending_deadline_ms().is_some_and(|deadline| now_ms >= deadline)
        {
            self.shown = self.pending.take().map(|(target, _)| target);
        }
        self.shown.as_deref()
    }

    /// Drop every trace: no bubble, no pending clock, no
    /// grace carried into the next surface.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// What a toast is doing, in the egui notice's voice: an
/// ordinary result, work in flight, or a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    /// Ordinary result; dismisses itself after 5 s.
    Info,
    /// Work in flight; never expires, replaced by its result.
    Busy,
    /// Failure; dismisses itself after 10 s.
    Error,
}

impl ToastKind {
    /// Self-dismiss delay, `None` for busy.
    #[must_use]
    pub const fn ttl(self) -> Option<Duration> {
        match self {
            Self::Info => Some(Duration::from_secs(5)),
            Self::Busy => None,
            Self::Error => Some(Duration::from_secs(10)),
        }
    }
}

/// One standing toast. A new toast replaces the old wholesale,
/// so a busy toast never outlives the result that ends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    /// Voice of the toast.
    pub kind: ToastKind,
    /// The message.
    pub text: String,
    /// The one action label, when the operation genuinely
    /// supports it (the native snackbar's single action).
    pub action_label: Option<String>,
    /// When it was raised, caller clock in milliseconds.
    pub created_ms: u64,
}

impl Toast {
    /// Whether the card carries its own close button:
    /// a busy or error toast stands until dismissed or
    /// replaced, while an info toast dismisses itself
    /// at its TTL and carries none, the egui notice rule.
    #[must_use]
    pub const fn dismissible(&self) -> bool {
        !matches!(self.kind, ToastKind::Info)
    }

    /// Whether the TTL has elapsed by `now_ms`.
    #[must_use]
    pub fn expired_at(&self, now_ms: u64) -> bool {
        self.kind
            .ttl()
            .is_some_and(|ttl| now_ms.saturating_sub(self.created_ms) >= ttl.as_millis() as u64)
    }
}

/// The standing toast, if any. One at a time, centered: the
/// toast discipline the shell already keeps (not every event
/// earns one).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToastState {
    current: Option<Toast>,
}

impl ToastState {
    /// No toast standing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Raise a toast, replacing whatever stands.
    pub fn push(
        &mut self,
        kind: ToastKind,
        text: impl Into<String>,
        action_label: Option<String>,
        now_ms: u64,
    ) {
        self.current = Some(Toast { kind, text: text.into(), action_label, created_ms: now_ms });
    }

    /// The standing toast.
    #[must_use]
    pub fn current(&self) -> Option<&Toast> {
        self.current.as_ref()
    }

    /// Dismiss now (action taken, or the surface it belonged to
    /// closed).
    pub fn dismiss(&mut self) {
        self.current = None;
    }

    /// Clear a busy toast only: the in-flight marker whose
    /// completion landed without a result of its own. A standing
    /// info/error result is never cleared by this.
    pub fn clear_busy(&mut self) {
        if self.current.as_ref().is_some_and(|t| t.kind == ToastKind::Busy) {
            self.current = None;
        }
    }

    /// Per-frame expiry: clears and returns `true` when the
    /// standing toast just dismissed itself.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        if self.current.as_ref().is_some_and(|t| t.expired_at(now_ms)) {
            self.current = None;
            true
        } else {
            false
        }
    }
}

// ----------------------------------------------------------------
// Accessibility nodes
// ----------------------------------------------------------------
//
// Every interactive primitive stamps its node through these
// constructors, so role, label and state cannot be forgotten
// at a render call site. They are pure data, validated in
// tests without a window.

/// The node for one menu row: highlighted is the active
/// descendant, disabled and submenu state ride along, and a
/// shortcut hint becomes the description.
#[must_use]
pub fn menu_item_node(item: &MenuItem, highlighted: bool) -> A11y {
    if let Some(checked) = item.checked {
        return a11y::checkbox(
            item.label.clone(),
            if checked { a11y::TriState::On } else { a11y::TriState::Off },
        )
        .with_disabled(item.disabled);
    }
    let mut node = a11y::menu_item(item.label.clone(), highlighted).with_disabled(item.disabled);
    if item.submenu {
        node = node.with_expanded(item.submenu_expanded);
    }
    if let Some(hint) = &item.hint {
        node = node.with_description(hint.clone());
    }
    node
}

/// The node for a centered dialog: a destructive confirmation
/// is an alert dialog, anything else a plain modal dialog.
#[must_use]
pub fn dialog_node(title: &str, confirm_danger: bool) -> A11y {
    if confirm_danger {
        a11y::alert_dialog(title.to_owned())
    } else {
        a11y::dialog(title.to_owned())
    }
}

/// The node for the standing toast: failures announce
/// assertively, everything else politely.
#[must_use]
pub fn toast_node(toast: &Toast) -> A11y {
    if toast.kind == ToastKind::Error {
        a11y::alert(toast.text.clone())
    } else {
        a11y::status(toast.text.clone())
    }
}

/// The node for a slider, carrying its full range so the
/// value announces as a proportion.
#[must_use]
pub fn slider_node(state: &SliderState, label: &str) -> A11y {
    a11y::slider(
        label.to_owned(),
        NumericValue {
            value: f64::from(state.value),
            min: f64::from(state.min),
            max: f64::from(state.max),
            step: (state.step > 0.0).then(|| f64::from(state.step)),
        },
        Axis::Horizontal,
    )
}

// ----------------------------------------------------------------
// Render helpers
// ----------------------------------------------------------------

/// Callback into the caller entity when a row is picked. A plain
/// function pointer, so render helpers stay stateless and the
/// entity keeps sole ownership of the resulting mutation.
pub type PickHandler<T> = fn(&mut T, usize, &mut Context<T>);

/// The shared floating surface: popup fill, hairline edge,
/// overlay shadow, panel radius. Menus, popovers, combobox
/// lists and toasts frame through here so they cannot drift
/// into per-surface dialects.
pub fn surface(theme: Theme) -> Div {
    div()
        .bg(theme.colors.popup.gpui())
        .border_1()
        .border_color(theme.colors.hairline.gpui())
        .rounded(px(theme.radius.panel))
        .shadow(box_shadows(&Shadow::OVERLAY_LAYERS, theme.colors.shadow_tint))
        .text_color(theme.colors.text_primary.gpui())
}

/// One menu row at the measured metrics. Context rows
/// are the native anatomy the egui shell measured: 41 pt
/// row, wash inset 6 pt, 20 pt icon centred 30 pt from
/// the surface edge, label at 52 pt truncating before
/// the submenu chevron (the WDS ChevronRight centred
/// 18 pt from the right edge). The label checklist row
/// is its own egui anatomy: dot centred 18 pt, name at
/// 40 pt truncating before the 16 pt check centred
/// 16 pt from the right edge, wash full width. Standard
/// rows are the egui `menu_item_row`: 32 pt, icon
/// centred 19 pt in the secondary ink, label at 38 pt
/// (16 pt for a text-only row), hint at the right edge.
#[allow(clippy::too_many_arguments)]
fn menu_row<T: 'static>(
    theme: Theme,
    item: &MenuItem,
    index: usize,
    highlighted: bool,
    context: bool,
    id_prefix: &'static str,
    cx: &mut Context<T>,
    on_pick: PickHandler<T>,
    on_hover: Option<PickHandler<T>>,
) -> gpui::Stateful<Div> {
    if item.separator {
        return div()
            .id((id_prefix, index))
            .h(px(theme.spacing.s2 + 1.0))
            .flex()
            .items_center()
            .child(div().w(px(theme.spacing.s4)))
            .child(div().flex_1().h(px(1.0)).bg(theme.colors.hairline.gpui()))
            .child(div().w(px(theme.spacing.s4)));
    }
    let colors = theme.colors;
    let ink = if item.disabled {
        colors.text_faint
    } else if item.danger {
        if context {
            colors.context_menu_danger
        } else {
            colors.danger
        }
    } else {
        colors.text_primary
    };
    let wash = if context { colors.context_menu_hover() } else { colors.menu_hover() };
    // The checklist row is the one carrying a label dot;
    // it keeps the egui label-picker anatomy instead of
    // the context row's.
    let checklist = context && item.dot.is_some();
    let has_gutter = item.dot.is_some() || item.glyph_icon.is_some() || item.icon.is_some();
    // Gutter width and the padding around it, summing to
    // the measured label inset per family: context
    // 6 + 6 + 36 + 4 = 52 (icon centre 30), checklist
    // 36 + 4 = 40 (dot centre 18), standard 38 + 0 = 38
    // (icon centre 19), text-only 16.
    let (margin_x, pad_left, gutter_w, gap) = if checklist {
        (0.0, 0.0, 36.0, 4.0)
    } else if context {
        (6.0, 6.0, 36.0, 4.0)
    } else if has_gutter {
        (0.0, 0.0, 38.0, 0.0)
    } else {
        (0.0, 16.0, 0.0, 0.0)
    };
    let pad_right = if checklist || item.submenu {
        0.0
    } else if context || item.hint.is_some() {
        10.0
    } else {
        16.0
    };
    let row = menu_item_node(item, highlighted).apply(
        div()
            .id((id_prefix, index))
            .h(px(if context { CONTEXT_ROW_H } else { MENU_ROW_H }))
            .mx(px(margin_x))
            .pl(px(pad_left))
            .pr(px(pad_right))
            .flex()
            .items_center()
            .gap(px(gap))
            .rounded(px(theme.radius.micro))
            .text_color(ink.gpui())
            .text_size(px(if context { theme.type_scale.body2 } else { theme.type_scale.caption }))
            .when(highlighted, |row| row.bg(wash.gpui()))
            // A surface reporting hovers washes the row
            // under the pointer at once, the egui menu row
            // rule; the hover report then moves the one
            // keyboard highlight onto the same row, so
            // the two never stand apart.
            .when(item.pickable() && on_hover.is_some(), |row| {
                row.hover(move |style| style.bg(wash.gpui()))
            })
            .when(item.pickable(), |row| row.cursor_pointer()),
    );
    let row = if gutter_w > 0.0 {
        let gutter = div().w(px(gutter_w)).flex_none().flex().justify_center();
        let gutter = match (&item.dot, &item.glyph_icon, &item.icon) {
            (Some(dot), _, _) => gutter.child(
                div()
                    .size(px(24.0))
                    .rounded_full()
                    .bg(colors.context_menu.mix(*dot, 0.22).gpui())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().size(px(12.0)).rounded_full().bg(dot.gpui())),
            ),
            (None, Some(icon), _) => {
                // Standard rows paint the glyph in the
                // secondary ink, the egui menu_item_icon
                // rule; context rows carry the row ink.
                let glyph_ink = if context || item.disabled || item.danger {
                    ink
                } else {
                    colors.text_secondary
                };
                gutter.child(icons::element_resting(*icon, icons::SIZE_MENU, glyph_ink))
            }
            (None, None, Some(glyph)) => gutter.child(glyph.clone()),
            (None, None, None) => gutter,
        };
        row.child(gutter)
    } else {
        row
    };
    // The label truncates inside its budget, never
    // wrapping or painting under the trailing seat.
    let row = row.child(
        div().flex_1().min_w(px(0.0)).overflow_hidden().truncate().child(item.label.clone()),
    );
    let row = match &item.hint {
        Some(hint) => row.child(
            div()
                .flex_none()
                .ml(px(24.0))
                .text_color(colors.text_secondary.gpui())
                .text_size(px(theme.type_scale.caption))
                .child(hint.clone()),
        ),
        None => row,
    };
    // The trailing seats reserve exactly the egui label
    // budget after the label, flex gap counted once:
    // submenu gap 4 + seat margin 2 + seat 24 + row
    // margin 6 = 36 (chevron centre right less 18), and
    // checklist gap 4 + seat margin -4 + seat 32 = 32
    // (check centre right less 16). The seat stays
    // right-anchored; the margin only moves where the
    // label truncates.
    let row =
        if item.submenu {
            row.child(div().w(px(24.0)).ml(px(2.0)).flex_none().flex().justify_center().child(
                icons::element_resting(Icon::ChevronRight, icons::SIZE_ROW, colors.text_faint),
            ))
        } else {
            row
        };
    let row = match item.checked {
        Some(checked) => {
            row.child(div().w(px(32.0)).ml(px(-4.0)).flex_none().flex().justify_center().when(
                checked,
                |seat| {
                    seat.child(icons::element_resting(Icon::Check, icons::SIZE_ROW, colors.accent))
                },
            ))
        }
        None => row,
    };
    if item.pickable() {
        let row = row.on_click(cx.listener(move |this, _event, _window, cx| {
            on_pick(this, index, cx);
        }));
        match on_hover {
            // Hovering a row reports its index, the
            // submenu rule: the Mute row opens its flyout
            // and a sibling row drops it.
            Some(on_hover) => {
                row.on_hover(cx.listener(move |this, hovered: &bool, _window, cx| {
                    if *hovered {
                        on_hover(this, index, cx);
                    }
                }))
            }
            None => row,
        }
    } else {
        row
    }
}

/// A popup menu surface at the native metrics: 8 pt vertical
/// frame padding, rows edge to edge, width clamped to
/// [`MENU_MIN_W`]..=[`MENU_MAX_W`]. The caller anchors it and
/// owns dismissal (Escape/outside click through [`MenuState`]).
#[allow(clippy::too_many_arguments)]
pub fn menu<T: 'static>(
    theme: Theme,
    state: &MenuState,
    items: &[MenuItem],
    width: f32,
    id_prefix: &'static str,
    label: &str,
    cx: &mut Context<T>,
    on_pick: PickHandler<T>,
) -> Stateful<Div> {
    menu_full(theme, state, items, width, id_prefix, label, cx, on_pick, None, None)
}

/// [`menu`] reporting row hovers, so the pointer washes
/// its row and the one highlight follows it, the egui
/// popup menu rule.
#[allow(clippy::too_many_arguments)]
pub fn menu_with_hover<T: 'static>(
    theme: Theme,
    state: &MenuState,
    items: &[MenuItem],
    width: f32,
    id_prefix: &'static str,
    label: &str,
    cx: &mut Context<T>,
    on_pick: PickHandler<T>,
    on_hover: PickHandler<T>,
    scroll: &ScrollHandle,
) -> Stateful<Div> {
    menu_full(
        theme,
        state,
        items,
        width,
        id_prefix,
        label,
        cx,
        on_pick,
        Some(on_hover),
        Some(scroll),
    )
}

#[allow(clippy::too_many_arguments)]
fn menu_full<T: 'static>(
    theme: Theme,
    state: &MenuState,
    items: &[MenuItem],
    width: f32,
    id_prefix: &'static str,
    label: &str,
    cx: &mut Context<T>,
    on_pick: PickHandler<T>,
    on_hover: Option<PickHandler<T>>,
    scroll: Option<&ScrollHandle>,
) -> Stateful<Div> {
    let rows: Vec<gpui::Stateful<Div>> = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            menu_row(
                theme,
                item,
                index,
                state.highlighted == Some(index),
                false,
                id_prefix,
                cx,
                on_pick,
                on_hover,
            )
        })
        .collect();
    a11y::menu(label.to_owned())
        .apply(surface(theme).id(id_prefix))
        .w(px(menu_width(width)))
        // A long menu scrolls inside the context menu's
        // cap instead of running off the window foot, so
        // the keyboard highlight can reveal its row.
        .max_h(px(520.0))
        .overflow_y_scroll()
        .when_some(scroll, |menu, scroll| menu.track_scroll(scroll))
        .py(px(theme.layout.menu_pad_y))
        .flex()
        .flex_col()
        .children(rows)
}

/// A menu measure: a stray non-finite width rests at
/// the measured floor instead of NaN geometry.
fn menu_width(width: f32) -> f32 {
    if width.is_finite() {
        width.clamp(MENU_MIN_W, MENU_MAX_W)
    } else {
        MENU_MIN_W
    }
}

/// A context menu surface: the measured context fill, 9 pt
/// vertical padding, 41 pt rows. Same state and handler contract
/// as [`menu`].
#[allow(clippy::too_many_arguments)]
pub fn context_menu<T: 'static>(
    theme: Theme,
    state: &ContextMenuState,
    items: &[MenuItem],
    width: f32,
    id_prefix: &'static str,
    label: &str,
    cx: &mut Context<T>,
    on_pick: PickHandler<T>,
) -> Stateful<Div> {
    context_menu_with_header(theme, state, items, width, id_prefix, label, cx, on_pick, None, None)
}

/// A context menu with a header row standing above its
/// rows inside the same surface: the message menu's
/// quick-reaction strip rides here, so strip and rows
/// share one anchored surface and one dismiss.
#[allow(clippy::too_many_arguments)]
pub fn context_menu_with_header<T: 'static>(
    theme: Theme,
    state: &ContextMenuState,
    items: &[MenuItem],
    width: f32,
    id_prefix: &'static str,
    label: &str,
    cx: &mut Context<T>,
    on_pick: PickHandler<T>,
    header: Option<Div>,
    scroll: Option<&ScrollHandle>,
) -> Stateful<Div> {
    context_menu_full(
        theme, state, items, width, 520.0, scroll, id_prefix, label, cx, on_pick, None, header,
    )
}

/// [`context_menu`] reporting row hovers, for a menu
/// whose submenu flyout opens on hover and drops when
/// the pointer moves to a sibling row.
#[allow(clippy::too_many_arguments)]
pub fn context_menu_with_hover<T: 'static>(
    theme: Theme,
    state: &ContextMenuState,
    items: &[MenuItem],
    width: f32,
    id_prefix: &'static str,
    label: &str,
    cx: &mut Context<T>,
    on_pick: PickHandler<T>,
    on_hover: PickHandler<T>,
    scroll: Option<&ScrollHandle>,
) -> Stateful<Div> {
    context_menu_full(
        theme,
        state,
        items,
        width,
        520.0,
        scroll,
        id_prefix,
        label,
        cx,
        on_pick,
        Some(on_hover),
        None,
    )
}

/// [`context_menu`] capped to the caller's height and
/// tracked by the caller's scroll handle, so keyboard
/// highlight can scroll its row into view: the label
/// checklist, whose cap follows the viewport, the egui
/// label menu rule.
#[allow(clippy::too_many_arguments)]
pub fn context_menu_capped<T: 'static>(
    theme: Theme,
    state: &ContextMenuState,
    items: &[MenuItem],
    width: f32,
    max_height: f32,
    scroll: &ScrollHandle,
    id_prefix: &'static str,
    label: &str,
    cx: &mut Context<T>,
    on_pick: PickHandler<T>,
    on_hover: PickHandler<T>,
    header: Option<Div>,
) -> Stateful<Div> {
    context_menu_full(
        theme,
        state,
        items,
        width,
        max_height,
        Some(scroll),
        id_prefix,
        label,
        cx,
        on_pick,
        Some(on_hover),
        header,
    )
}

#[allow(clippy::too_many_arguments)]
fn context_menu_full<T: 'static>(
    theme: Theme,
    state: &ContextMenuState,
    items: &[MenuItem],
    width: f32,
    max_height: f32,
    scroll: Option<&ScrollHandle>,
    id_prefix: &'static str,
    label: &str,
    cx: &mut Context<T>,
    on_pick: PickHandler<T>,
    on_hover: Option<PickHandler<T>>,
    header: Option<Div>,
) -> Stateful<Div> {
    let rows: Vec<gpui::Stateful<Div>> = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            menu_row(
                theme,
                item,
                index,
                state.menu.highlighted == Some(index),
                true,
                id_prefix,
                cx,
                on_pick,
                on_hover,
            )
        })
        .collect();
    a11y::menu(label.to_owned())
        .apply(div().id(id_prefix))
        .w(px(menu_width(width)))
        // A long checklist scrolls inside the capped
        // surface instead of running off the window foot,
        // the egui label menu rule.
        .max_h(px(max_height))
        .overflow_y_scroll()
        .when_some(scroll, |menu, scroll| menu.track_scroll(scroll))
        .py(px(CONTEXT_PAD_Y))
        .flex()
        .flex_col()
        .bg(theme.colors.context_menu.gpui())
        .border_1()
        .border_color(theme.colors.hairline.gpui())
        .rounded(px(theme.radius.panel))
        .shadow(box_shadows(&Shadow::OVERLAY_LAYERS, theme.colors.shadow_tint))
        .text_color(theme.colors.text_primary.gpui())
        .when_some(header, |menu, header| menu.child(header))
        .children(rows)
}

/// The dialog action row's two exits, reported to the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogAction {
    /// The quiet safe action, first.
    Cancel,
    /// The confirming action, last.
    Confirm,
    /// The dialog's checkbox row flipped; the dialog
    /// stays open and the caller owns the standing value.
    ToggleCheckbox,
}

/// A centered dialog over the tinted WDS scrim: radius 32,
/// 24 pt padding, 20 pt title, 15 pt body, the quiet
/// Cancel at the left and the confirming action at the
/// right in the accent (danger only when the action
/// itself is destructive), the egui modal anatomy: both
/// actions stand as the native 40 pt pill, the quiet
/// Cancel washing to the search rung's hover step and
/// the confirming fill stepping its own hover tone, so
/// the pointer never rests on a dead dialog button. A
/// backdrop click cancels; the trapped focus index
/// paints its ring on the control Enter will run, so
/// the trap is never invisible. Fills its parent; the
/// caller renders it as the top layer and feeds Escape
/// through [`DialogState`].
#[allow(clippy::too_many_arguments)]
pub fn dialog<T: 'static>(
    theme: Theme,
    title: &str,
    body: &str,
    cancel_label: &str,
    confirm_label: &str,
    confirm_danger: bool,
    cx: &mut Context<T>,
    on_action: fn(&mut T, DialogAction, &mut Context<T>),
) -> Stateful<Div> {
    dialog_with_checkbox(
        theme,
        title,
        body,
        None,
        cancel_label,
        confirm_label,
        confirm_danger,
        0,
        cx,
        on_action,
    )
}

/// [`dialog`] with one checkbox row between body and
/// actions, the clear-chat dialog's keep-starred choice:
/// a themed box and label, flipped through
/// [`DialogAction::ToggleCheckbox`] without closing. An
/// empty body paints no body row, the native dialog's
/// title-alone form.
#[allow(clippy::too_many_arguments)]
pub fn dialog_with_checkbox<T: 'static>(
    theme: Theme,
    title: &str,
    body: &str,
    checkbox: Option<(&str, bool)>,
    cancel_label: &str,
    confirm_label: &str,
    confirm_danger: bool,
    focus_index: usize,
    cx: &mut Context<T>,
    on_action: fn(&mut T, DialogAction, &mut Context<T>),
) -> Stateful<Div> {
    // Trap order: Cancel, the checkbox when it stands,
    // Confirm. The ring marks the trapped control.
    let confirm_focus = if checkbox.is_some() { 2 } else { 1 };
    let colors = theme.colors;
    let confirm_bg = if confirm_danger { colors.danger } else { colors.accent };
    let confirm_ink = if confirm_danger { colors.on_danger } else { colors.on_accent };
    let card = dialog_node(title, confirm_danger)
        .apply(
            div()
                .id("dialog-card")
                .w_full()
                .max_w(px(400.0))
                .p(px(theme.layout.dialog_padding))
                .flex()
                .flex_col()
                .gap(px(theme.spacing.s3))
                .bg(colors.popup.gpui())
                .border_1()
                .border_color(colors.hairline.gpui())
                .rounded(px(theme.radius.dialog))
                .shadow(box_shadows(&Shadow::MODAL_LAYERS, colors.shadow_tint))
                .child(
                    div()
                        .text_color(colors.text_primary.gpui())
                        .text_size(px(theme.type_scale.dialog_title))
                        .child(title.to_string()),
                )
                .when(!body.is_empty(), |card| {
                    card.child(
                        div()
                            .text_color(colors.text_secondary.gpui())
                            .text_size(px(theme.type_scale.dialog_body))
                            .child(body.to_string()),
                    )
                })
                .when_some(checkbox, |card, (label, checked)| {
                    let label = label.to_owned();
                    card.child(
                        a11y::checkbox(
                            label.clone(),
                            if checked { a11y::TriState::On } else { a11y::TriState::Off },
                        )
                        .apply(
                            div()
                                .id("dialog-checkbox")
                                .flex()
                                .items_center()
                                .gap(px(theme.spacing.s2_5))
                                .px(px(theme.spacing.s2))
                                .py(px(theme.spacing.s1_5))
                                .rounded(px(theme.radius.small))
                                .border_2()
                                .border_color(
                                    if focus_index == 1 { colors.accent } else { colors.popup }
                                        .gpui(),
                                )
                                .cursor_pointer()
                                .child(
                                    div()
                                        .size(px(20.0))
                                        .flex_none()
                                        .rounded(px(theme.radius.micro))
                                        .border_1()
                                        .border_color(
                                            if checked { colors.accent } else { colors.text_faint }
                                                .gpui(),
                                        )
                                        .when(checked, |box_| box_.bg(colors.accent.gpui()))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .when(checked, |box_| {
                                            box_.child(icons::element_resting(
                                                Icon::Check,
                                                14.0,
                                                colors.on_accent,
                                            ))
                                        }),
                                )
                                .child(
                                    div()
                                        .text_color(colors.text_primary.gpui())
                                        .text_size(px(theme.type_scale.dialog_body))
                                        .child(label),
                                ),
                        )
                        .on_click(cx.listener(
                            move |this, _event, _window, cx| {
                                on_action(this, DialogAction::ToggleCheckbox, cx);
                            },
                        )),
                    )
                })
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .gap(px(theme.spacing.s2))
                        .pt(px(theme.spacing.s3))
                        .child(
                            a11y::button(cancel_label.to_owned()).apply(
                                div()
                                    .id("dialog-cancel")
                                    .h(px(40.0))
                                    .px(px(theme.spacing.s4))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .hover(move |style| {
                                        style.bg(colors.bg_search.hover_step().gpui())
                                    })
                                    .border_2()
                                    .border_color(
                                        if focus_index == 0 {
                                            colors.accent
                                        } else {
                                            colors.hairline
                                        }
                                        .gpui(),
                                    )
                                    .text_color(colors.text_primary.gpui())
                                    .text_size(px(theme.type_scale.body2))
                                    .cursor_pointer()
                                    .child(cancel_label.to_string())
                                    .on_click(cx.listener(move |this, _event, _window, cx| {
                                        on_action(this, DialogAction::Cancel, cx);
                                    })),
                            ),
                        )
                        .child(
                            a11y::default_button(confirm_label.to_owned()).apply(
                                div()
                                    .id("dialog-confirm")
                                    .h(px(40.0))
                                    .px(px(theme.spacing.s4))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .hover(move |style| style.bg(confirm_bg.hover_step().gpui()))
                                    .border_2()
                                    .border_color(
                                        if focus_index == confirm_focus {
                                            colors.accent
                                        } else {
                                            confirm_bg
                                        }
                                        .gpui(),
                                    )
                                    .bg(confirm_bg.gpui())
                                    .text_color(confirm_ink.gpui())
                                    .text_size(px(theme.type_scale.body2))
                                    .cursor_pointer()
                                    .child(confirm_label.to_string())
                                    .on_click(cx.listener(move |this, _event, _window, cx| {
                                        on_action(this, DialogAction::Confirm, cx);
                                    })),
                            ),
                        ),
                ),
        )
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(|_this, _event, _window, cx| cx.stop_propagation()),
        );
    div()
        .id("dialog-backdrop")
        .size_full()
        .px(px(theme.spacing.s4))
        .flex()
        .items_center()
        .justify_center()
        .bg(colors.modal_backdrop.gpui())
        .child(card)
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |this, _event, _window, cx| {
                on_action(this, DialogAction::Cancel, cx);
            }),
        )
}

/// The combobox trigger node: `label` names the field
/// alone, the standing choice (or the filter text while
/// typing) rides as the value, and the open state
/// announces expanded, never a plain disclosure button
/// repeating the choice as its name. No choice and no
/// filter text stamps no value; the placeholder stays
/// paint only.
#[must_use]
pub fn combobox_node(state: &ComboboxState, options: &[String], label: &str) -> A11y {
    let value = if state.query.is_empty() {
        state.selected.and_then(|index| options.get(index).cloned()).unwrap_or_default()
    } else {
        state.query.clone()
    };
    a11y::combobox(label, value, state.open)
}

/// A combobox: the trigger row (selected label or placeholder,
/// chevron) and, while open, the filtered option list under it
/// in flow. The caller anchors the list as a popover when the
/// surface needs to escape its parent; the state and handler
/// contract stay the same. `label` names the field for
/// assistive technology, apart from the choice it shows.
#[allow(clippy::too_many_arguments)]
pub fn combobox<T: 'static>(
    theme: Theme,
    state: &ComboboxState,
    options: &[String],
    placeholder: &str,
    width: f32,
    id_prefix: &'static str,
    label: &str,
    cx: &mut Context<T>,
    on_pick: PickHandler<T>,
) -> Div {
    let colors = theme.colors;
    let trigger_label = if !state.query.is_empty() {
        state.query.clone()
    } else {
        state
            .selected
            .and_then(|index| options.get(index).cloned())
            .unwrap_or_else(|| placeholder.to_string())
    };
    let trigger = combobox_node(state, options, label).apply(
        div()
            .id((id_prefix, usize::MAX))
            .h(px(theme.layout.search_pill))
            .px(px(theme.spacing.s4))
            .flex()
            .items_center()
            .justify_between()
            .rounded(px(theme.radius.small))
            .bg(colors.bg_search.gpui())
            .text_color(colors.text_primary.gpui())
            .text_size(px(theme.type_scale.body2))
            .child(trigger_label)
            .child(div().text_color(colors.text_faint.gpui()).child(if state.open {
                "\u{2303}"
            } else {
                "\u{2304}"
            })),
    );
    let mut root = div().w(px(width)).flex().flex_col().child(trigger);
    if state.open {
        let filtered = state.filtered(options);
        let rows: Vec<gpui::Stateful<Div>> = filtered
            .iter()
            .enumerate()
            .map(|(position, &index)| {
                let selected = state.selected == Some(index);
                a11y::list_box_option(
                    options[index].clone(),
                    selected,
                    state.highlighted == position,
                    position + 1,
                    filtered.len(),
                )
                .apply(
                    div()
                        .id((id_prefix, index))
                        .h(px(MENU_ROW_H))
                        .px(px(theme.spacing.s4))
                        .flex()
                        .items_center()
                        .gap(px(theme.spacing.s3))
                        .rounded(px(theme.radius.micro))
                        .text_color(colors.text_primary.gpui())
                        .text_size(px(theme.type_scale.body2))
                        .cursor_pointer()
                        .when(state.highlighted == position, |row| {
                            row.bg(colors.menu_hover().gpui())
                        })
                        .child(div().flex_1().child(options[index].clone()))
                        .when(selected, |row| {
                            row.child(div().text_color(colors.accent.gpui()).child("\u{2713}"))
                        })
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            on_pick(this, index, cx);
                        })),
                )
            })
            .collect();
        root = root
            .child(surface(theme).py(px(theme.layout.menu_pad_y)).flex().flex_col().children(rows));
    }
    root
}

/// The pointer's fraction of a slider track: the
/// track runs from the thumb radius inset to the same
/// inset at the far end, so the thumb centre lands
/// under the pointer at both ends. Non-finite or
/// degenerate geometry rests at the low end.
#[must_use]
pub fn slider_fraction(pointer_x: f32, origin_x: f32, width: f32) -> f32 {
    let track = width - 20.0;
    if !pointer_x.is_finite() || !origin_x.is_finite() || !track.is_finite() || track <= 0.0 {
        return 0.0;
    }
    ((pointer_x - origin_x - 10.0) / track).clamp(0.0, 1.0)
}

/// A slider in the native anatomy: a 4 pt rounded track filled
/// in the accent up to a 20 pt thumb with a panel-colored ring.
/// A press on the track and a drag along it report the
/// pointer fraction through `on_fraction` (the voice
/// scrubber's painted-bounds rule, so the thumb lands
/// where the pointer stands); keyboard steps stay the
/// caller's, through [`SliderState::handle_key`] or step
/// controls beside it. The container stamps
/// [`slider_node`] under `id`, so the value announces
/// with its range.
#[allow(clippy::too_many_arguments)]
pub fn slider<T: 'static, F>(
    theme: Theme,
    state: &SliderState,
    width: f32,
    id: &'static str,
    label: &str,
    cx: &mut Context<T>,
    on_fraction: F,
) -> Stateful<Div>
where
    F: Fn(&mut T, f32, &mut Context<T>) + Clone + 'static,
{
    let colors = theme.colors;
    let width = if width.is_finite() { width.clamp(0.0, 16_384.0) } else { 0.0 };
    let track_width = (width - 20.0).max(0.0);
    let filled = track_width * state.fraction();
    let bounds: Rc<RefCell<Option<Bounds<Pixels>>>> = Rc::new(RefCell::new(None));
    let painted_bounds = Rc::clone(&bounds);
    let press_bounds = Rc::clone(&bounds);
    let drag_bounds = Rc::clone(&bounds);
    let drag_fraction = on_fraction.clone();
    slider_node(state, label)
        .apply(div().id(id))
        .w(px(width))
        .h(px(28.0))
        .relative()
        .flex()
        .items_center()
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .left(px(10.0))
                .w(px(track_width))
                .h(px(4.0))
                .rounded(px(theme.radius.hairline))
                .bg(colors.bg_search.gpui()),
        )
        .child(
            div()
                .absolute()
                .left(px(10.0))
                .w(px(filled))
                .h(px(4.0))
                .rounded(px(theme.radius.hairline))
                .bg(colors.accent.gpui()),
        )
        .child(
            div()
                .absolute()
                .left(px(filled))
                .size(px(20.0))
                .rounded_full()
                .bg(colors.accent.gpui())
                .border_1()
                .border_color(colors.bg_panel.gpui()),
        )
        .child(
            canvas(
                |_bounds, _window, _cx| {},
                move |painted, _state, _window, _cx| {
                    *painted_bounds.borrow_mut() = Some(painted);
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                let Some(painted) = *press_bounds.borrow() else { return };
                cx.stop_propagation();
                on_fraction(
                    this,
                    slider_fraction(
                        f32::from(event.position.x),
                        f32::from(painted.origin.x),
                        f32::from(painted.size.width),
                    ),
                    cx,
                );
            }),
        )
        .on_mouse_move(cx.listener(move |this, event: &gpui::MouseMoveEvent, _window, cx| {
            if event.pressed_button != Some(MouseButton::Left) {
                return;
            }
            let Some(painted) = *drag_bounds.borrow() else { return };
            drag_fraction(
                this,
                slider_fraction(
                    f32::from(event.position.x),
                    f32::from(painted.origin.x),
                    f32::from(painted.size.width),
                ),
                cx,
            );
        }))
}

/// A padded popover surface around caller content: the shared
/// frame at the WDS popover padding. Row menus keep [`menu`],
/// whose rows carry their own insets.
pub fn popover(theme: Theme, content: Div) -> Div {
    surface(theme).p(px(theme.layout.popover_padding)).child(content)
}

/// A tooltip bubble: caption text on the popup surface at the
/// small radius, hairline edge like every floating surface.
pub fn tooltip(theme: Theme, text: &str) -> Div {
    div()
        .px(px(theme.spacing.s3))
        .py(px(theme.spacing.s2))
        .rounded(px(theme.radius.small))
        .bg(theme.colors.popup.gpui())
        .border_1()
        .border_color(theme.colors.hairline.gpui())
        .shadow(box_shadows(&Shadow::OVERLAY_LAYERS, theme.colors.shadow_tint))
        .text_color(theme.colors.text_primary.gpui())
        .text_size(px(theme.type_scale.caption))
        .whitespace_nowrap()
        .child(text.to_string())
}

/// The shared spinner's turn period, the egui motion
/// token: one full turn in 0.9 s.
pub const SPINNER_PERIOD: Duration = Duration::from_millis(900);
/// The spinner's repaint cadence while it stands: a 50 ms
/// wake keeps the arc turning smoothly at a fifth of the
/// frame cost of an immediate repaint, the egui rule.
pub const SPINNER_REPAINT: Duration = Duration::from_millis(50);

/// The spinner arc's start angle at `now_ms`: the egui
/// clock turn, resting at zero with animation off so the
/// arc stands still and asks for no repaint.
#[must_use]
pub fn spinner_angle(now_ms: u64, animated: bool) -> f32 {
    if animated {
        (now_ms % SPINNER_PERIOD.as_millis() as u64) as f32 / SPINNER_PERIOD.as_millis() as f32
            * std::f32::consts::TAU
    } else {
        0.0
    }
}

/// The spinner arc's points inside a `size` box, the egui
/// construction whole: radius `size / 2 - 1.5`, a
/// three-quarter sweep in 24 steps from `start`.
#[must_use]
pub fn spinner_arc(size: f32, start: f32) -> Vec<(f32, f32)> {
    if !size.is_finite() || size <= 0.0 || !start.is_finite() {
        return Vec::new();
    }
    let center = size / 2.0;
    let radius = (size / 2.0 - 1.5).max(1.0);
    (0..=24)
        .map(|step| {
            let angle = start + (step as f32 / 24.0) * std::f32::consts::TAU * 0.75;
            (center + radius * angle.cos(), center + radius * angle.sin())
        })
        .collect()
}

/// The one spinner, sized by the caller: the egui
/// hand-drawn arc (2 pt stroke, three-quarter sweep,
/// 0.9 s turn) painted through a canvas, never a stock
/// widget repainting at display rate. The caller owns
/// the clock and the [`SPINNER_REPAINT`] wake while it
/// stands; with animation off the arc rests.
#[must_use]
pub fn spinner(color: Color, size: f32, now_ms: u64, animated: bool) -> AnyElement {
    // A stray seat rests finite beside the guarded
    // arc instead of sizing the canvas without bound.
    let size = if size.is_finite() { size.clamp(0.0, 16_384.0) } else { 0.0 };
    // The arc stands in a fixed array on the repaint
    // path: the same 25 points `spinner_arc` collects,
    // without a heap vector per repaint. A zero size
    // paints no points, the guarded arc's empty answer;
    // the angle from the clock is always finite.
    let start = spinner_angle(now_ms, animated);
    let center = size / 2.0;
    let radius = (size / 2.0 - 1.5).max(1.0);
    let points: [(f32, f32); 25] = std::array::from_fn(|step| {
        let angle = start + (step as f32 / 24.0) * std::f32::consts::TAU * 0.75;
        (center + radius * angle.cos(), center + radius * angle.sin())
    });
    let point_count = if size > 0.0 { points.len() } else { 0 };
    canvas(
        |_bounds, _window, _cx| {},
        move |bounds, _state, window, _cx| {
            let mut builder = PathBuilder::stroke(px(2.0));
            for (index, (x, y)) in points[..point_count].iter().enumerate() {
                let at = point(bounds.origin.x + px(*x), bounds.origin.y + px(*y));
                if index == 0 {
                    builder.move_to(at);
                } else {
                    builder.line_to(at);
                }
            }
            if let Ok(path) = builder.build() {
                window.paint_path(path, color.gpui());
            }
        },
    )
    .size(px(size))
    .flex_none()
    .into_any_element()
}

/// What one toast paint needs from its caller beyond
/// the card itself: the close button's label, the shell
/// focus stop standing on the action or the close (its
/// ring paints here so Tab never lands unseen), and the
/// clock the busy spinner's angle reads, resting while
/// animation is off, the egui motion gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToastPaint<'a> {
    /// The close button's accessible label.
    pub close_label: &'a str,
    /// The focused shell stop, when it is the toast's.
    pub focused_stop: Option<&'a str>,
    /// Caller clock in milliseconds.
    pub now_ms: u64,
    /// Whether animation stands.
    pub animated: bool,
}

/// The standing toast, centered in a full-width bar the caller
/// anchors to the bottom of the window. The message reads in
/// the primary ink in every voice, an error marked by its
/// danger info glyph alone and busy by the shared
/// spinner in its 20 pt slot, the egui notice anatomy. The single action rides at the
/// trailing edge when present, and a dismissible toast (busy
/// or error) carries its close button beside it; an info
/// toast carries none and dismisses itself.
pub fn toast<T: 'static>(
    theme: Theme,
    toast: &Toast,
    paint: ToastPaint<'_>,
    cx: &mut Context<T>,
    on_action: fn(&mut T, &mut Context<T>),
    on_close: fn(&mut T, &mut Context<T>),
) -> Div {
    let colors = theme.colors;
    let mut card = toast_node(toast)
        .apply(surface(theme).id("toast"))
        // The card yields to the bar's padded width on a
        // narrow window and the message wraps inside it,
        // so a long unavailable line never clips past
        // either edge or pushes its action and close
        // seats off screen.
        .max_w_full()
        .min_w(px(0.0))
        .px(px(theme.spacing.s4))
        .py(px(theme.spacing.s3))
        .flex()
        .items_center()
        .gap(px(theme.spacing.s3))
        .text_size(px(theme.type_scale.body2));
    match toast.kind {
        ToastKind::Busy => {
            card = card.child(
                div()
                    .size(px(20.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(spinner(colors.text_primary, 16.0, paint.now_ms, paint.animated)),
            );
        }
        ToastKind::Error => {
            card = card.child(
                div()
                    .flex_none()
                    .child(icons::element(Icon::Info, 20.0, colors.danger, false)),
            );
        }
        ToastKind::Info => {}
    }
    card = card.child(
        div()
            .flex_1()
            .min_w(px(0.0))
            .text_color(colors.text_primary.gpui())
            .child(toast.text.clone()),
    );
    if let Some(action) = &toast.action_label {
        card = card.child(
            a11y::button(action.clone())
                .with_accessibility_id("toast-action")
                .apply(div().id("toast-action"))
                .flex_none()
                .px(px(theme.spacing.s2))
                .py(px(theme.spacing.s1))
                .rounded(px(theme.radius.small))
                .text_color(colors.accent.gpui())
                .cursor_pointer()
                .when(paint.focused_stop == Some("toast-action"), |button| {
                    button.border_2().border_color(colors.focus_ring.gpui())
                })
                .child(action.clone())
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_action(this, cx);
                })),
        );
    }
    if toast.dismissible() {
        card = card.child(
            a11y::button(paint.close_label.to_owned())
                .with_accessibility_id("toast-close")
                .apply(div().id("toast-close"))
                .size(px(28.0))
                .flex_none()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |style| style.bg(colors.bg_panel_alt.gpui()))
                .when(paint.focused_stop == Some("toast-close"), |button| {
                    button.border_2().border_color(colors.focus_ring.gpui())
                })
                .child(icons::element(Icon::X, 18.0, colors.text_secondary, false))
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    on_close(this, cx);
                })),
        );
    }
    div()
        .w_full()
        .flex()
        .justify_center()
        .px(px(theme.spacing.s4))
        .pb(px(theme.spacing.s5))
        .child(card)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<MenuItem> {
        vec![
            MenuItem::new("Contact info"),
            MenuItem::separator(),
            MenuItem::new("Mute notifications").disabled(),
            MenuItem::new("Clear chat"),
            MenuItem::danger("Delete chat"),
        ]
    }

    #[test]
    fn menu_navigation_skips_and_wraps() {
        let items = items();
        let mut menu = MenuState::new();
        menu.open_first(&items);
        assert_eq!(menu.highlighted, Some(0));
        menu.handle_key(&items, NavKey::Down);
        assert_eq!(menu.highlighted, Some(3), "separator and disabled skipped");
        menu.handle_key(&items, NavKey::Down);
        assert_eq!(menu.highlighted, Some(4));
        menu.handle_key(&items, NavKey::Down);
        assert_eq!(menu.highlighted, Some(0), "wraps to the top");
        menu.handle_key(&items, NavKey::Up);
        assert_eq!(menu.highlighted, Some(4), "wraps to the bottom");
        assert_eq!(menu.handle_key(&items, NavKey::Tab), MenuOutcome::Highlighted);
        assert_eq!(menu.highlighted, Some(0), "Tab cycles inside the menu");
        assert_eq!(menu.handle_key(&items, NavKey::BackTab), MenuOutcome::Highlighted);
        assert_eq!(menu.highlighted, Some(4), "Shift+Tab cycles back");
        assert!(menu.open, "Tab never closes the menu");
        menu.handle_key(&items, NavKey::End);
        assert_eq!(menu.handle_key(&items, NavKey::Activate), MenuOutcome::Picked(4));
        assert!(!menu.open);
    }

    #[test]
    fn menu_typeahead_cycles_matches() {
        let items = vec![MenuItem::new("Archive"), MenuItem::new("Audio call")];
        let mut menu = MenuState::new();
        menu.open_pointer();
        menu.handle_key(&items, NavKey::Char('a'));
        assert_eq!(menu.highlighted, Some(0));
        menu.handle_key(&items, NavKey::Char('a'));
        assert_eq!(menu.highlighted, Some(1));
        assert_eq!(menu.handle_key(&items, NavKey::Escape), MenuOutcome::Closed);
    }

    #[test]
    fn menu_trap_keys_enter_from_a_pointer_open() {
        // A pointer open stands with no highlight: Tab
        // and Home enter at the first pickable row and
        // Shift+Tab and End at the last, the modal trap
        // rule, so no key walks the surface behind the
        // standing menu.
        let items = items();
        let mut menu = MenuState::new();
        for (key, row) in [
            (NavKey::Tab, 0),
            (NavKey::Home, 0),
            (NavKey::BackTab, 4),
            (NavKey::End, 4),
        ] {
            menu.open_pointer();
            assert_eq!(menu.handle_key(&items, key), MenuOutcome::Highlighted, "{key:?}");
            assert_eq!(menu.highlighted, Some(row), "{key:?} enters the trap");
            assert!(menu.open, "{key:?} never closes the menu");
        }
        // Enter then dispatches the row Tab landed on.
        menu.open_pointer();
        menu.handle_key(&items, NavKey::Tab);
        assert_eq!(menu.handle_key(&items, NavKey::Activate), MenuOutcome::Picked(0));
        // A menu with no pickable row traps nothing and
        // answers None for the caller to hold.
        let mut menu = MenuState::new();
        menu.open_pointer();
        let empty = [MenuItem::separator()];
        for key in [NavKey::Tab, NavKey::BackTab, NavKey::Home, NavKey::End] {
            assert_eq!(menu.handle_key(&empty, key), MenuOutcome::None, "{key:?}");
            assert_eq!(menu.highlighted, None, "{key:?} lands nowhere");
        }
        // Right enters at the first pickable row, the
        // submenu anchor rule; once inside it is the
        // caller's submenu key and moves nothing here.
        assert_eq!(menu.handle_key(&items, NavKey::Right), MenuOutcome::Highlighted);
        assert_eq!(menu.highlighted, Some(0));
        assert_eq!(menu.handle_key(&items, NavKey::Right), MenuOutcome::None);
        assert_eq!(menu.highlighted, Some(0));
        // Inside, Home and End answer again.
        assert_eq!(menu.handle_key(&items, NavKey::End), MenuOutcome::Highlighted);
        assert_eq!(menu.highlighted, Some(4));
        assert_eq!(menu.handle_key(&items, NavKey::Home), MenuOutcome::Highlighted);
        assert_eq!(menu.highlighted, Some(0));
        // Down and Up keep entering from outside at the
        // first and last pickable rows.
        menu.open_pointer();
        menu.handle_key(&items, NavKey::Down);
        assert_eq!(menu.highlighted, Some(0));
        menu.open_pointer();
        menu.handle_key(&items, NavKey::Up);
        assert_eq!(menu.highlighted, Some(4));
    }

    #[test]
    fn dialog_trap_cycles_and_escape_cancels() {
        let mut dialog = DialogState::new(2);
        dialog.open();
        dialog.handle_key(NavKey::Tab);
        assert_eq!(dialog.focus_index, 1);
        dialog.handle_key(NavKey::Tab);
        assert_eq!(dialog.focus_index, 0, "trap never leaves");
        dialog.handle_key(NavKey::BackTab);
        assert_eq!(dialog.focus_index, 1);
        // A click on a trapped control moves the trap:
        // Tab then steps from the clicked stop, and an
        // index outside the trap is ignored.
        let mut dialog = DialogState::new(3);
        dialog.open();
        dialog.focus_click(1);
        assert_eq!(dialog.focus_index, 1);
        dialog.handle_key(NavKey::Tab);
        assert_eq!(dialog.focus_index, 2);
        dialog.focus_click(3);
        assert_eq!(dialog.focus_index, 2);
        dialog.close();
        dialog.focus_click(0);
        assert_eq!(dialog.focus_index, 2, "a closed dialog takes no focus");
        let mut dialog = DialogState::new(2);
        dialog.open();
        dialog.handle_key(NavKey::BackTab);
        assert_eq!(dialog.handle_key(NavKey::Escape), DialogOutcome::Cancelled);
        assert_eq!(DialogState::content_width(1440.0), 352.0);
        assert_eq!(DialogState::content_width(320.0), 240.0);
    }

    #[test]
    fn lowercased_matchers_keep_the_allocating_fold_answers() {
        assert!(contains_lowercased("Family Group", "group"));
        assert!(contains_lowercased("Family Group", ""));
        assert!(!contains_lowercased("Family Group", "groups"));
        assert!(starts_lowercased("Family Group", "family"));
        assert!(!starts_lowercased("Family Group", "group"));
        assert!(eq_lowercased("BR", "br"));
        assert!(!eq_lowercased("BR", "bra"));
        // Non-ASCII sides keep the Unicode fold: the
        // dotted capital and the final sigma answer as
        // the allocating expression answered.
        assert!(contains_lowercased("\u{130}stanbul", "i\u{307}"));
        assert!(contains_lowercased("\u{39f}\u{3a3}", "\u{3bf}\u{3c2}"));
        assert!(eq_lowercased("\u{130}", "i\u{307}"));
        assert!(!contains_lowercased("Family", "\u{e9}"));
    }

    #[test]
    fn combobox_filters_clamps_and_picks() {
        let options: Vec<String> =
            ["Brazil", "Brunei", "Canada"].iter().map(ToString::to_string).collect();
        let mut combo = ComboboxState::new();
        combo.set_query("br");
        assert_eq!(combo.filtered(&options), vec![0, 1]);
        combo.move_highlight(&options, 5);
        assert_eq!(combo.highlighted, 1, "rests on the last match");
        combo.move_highlight(&options, -5);
        assert_eq!(combo.highlighted, 0, "rests on the first match");
        combo.move_highlight(&options, 1);
        assert_eq!(combo.handle_key(&options, NavKey::Activate), Some(1));
        assert_eq!(combo.selected, Some(1));
        assert!(!combo.open);
    }

    #[test]
    fn slider_snaps_clamps_and_steps() {
        let mut slider = SliderState::new(0.25, 2.0, 0.05, 1.0);
        slider.set_fraction(0.5);
        assert!((slider.value - 1.15).abs() < 0.001, "snapped: {}", slider.value);
        slider.set_value(f32::NAN);
        assert!((slider.value - 1.15).abs() < 0.001, "non-finite ignored");
        assert!(slider.handle_key(NavKey::End));
        assert_eq!(slider.value, 2.0);
        assert!(!slider.handle_key(NavKey::Right), "clamped at the end");
        assert_eq!(slider.fraction(), 1.0);
        // The drag geometry: thumb centres at the track
        // ends, the midpoint between them, and a pointer
        // past either end clamps instead of wrapping.
        assert_eq!(slider_fraction(110.0, 100.0, 220.0), 0.0);
        assert_eq!(slider_fraction(210.0, 100.0, 220.0), 0.5);
        assert_eq!(slider_fraction(310.0, 100.0, 220.0), 1.0);
        assert_eq!(slider_fraction(0.0, 100.0, 220.0), 0.0);
        assert_eq!(slider_fraction(999.0, 100.0, 220.0), 1.0);
        assert_eq!(slider_fraction(f32::NAN, 100.0, 220.0), 0.0);
        assert_eq!(slider_fraction(110.0, 100.0, 20.0), 0.0);
    }

    #[test]
    fn popover_clamp_keeps_the_surface_on_screen() {
        assert_eq!(clamp_origin(900.0, 700.0, 256.0, 200.0, (1000.0, 800.0), 8.0), (736.0, 592.0));
        assert_eq!(clamp_origin(-50.0, -50.0, 256.0, 200.0, (1000.0, 800.0), 8.0), (8.0, 8.0));
    }

    #[test]
    fn tooltip_waits_for_stillness_then_graces() {
        let mut tip = TooltipState::new();
        tip.enter("nav-chats", 0);
        tip.move_within("nav-chats", 300);
        assert_eq!(tip.visible_target(799), None, "moving restarts the stillness clock");
        assert_eq!(tip.visible_target(800), Some("nav-chats"));
        // Crossing to the neighbour inside the grace
        // window shows its bubble at once, no second delay.
        tip.leave("nav-chats", 900);
        assert_eq!(tip.visible_target(900), None, "the bubble closes on leave");
        tip.enter("nav-calls", 1_100);
        assert_eq!(tip.visible_target(1_100), Some("nav-calls"), "grace hands over at once");
        // Past the grace window the delay charges again.
        tip.leave("nav-calls", 1_200);
        tip.enter("nav-updates", 1_401);
        assert_eq!(tip.visible_target(1_900), None, "grace elapsed, delay stands");
        assert_eq!(tip.visible_target(1_901), Some("nav-updates"));
        // A direct cross with the bubble standing switches
        // without waiting for the leave to land first.
        tip.enter("nav-channels", 1_950);
        assert_eq!(tip.visible_target(1_950), Some("nav-channels"));
        tip.clear();
        assert_eq!(tip.visible_target(2_000), None);
        tip.enter("nav-chats", 2_000);
        assert_eq!(tip.visible_target(2_499), None, "clear drops the grace too");
    }

    #[test]
    fn spinner_arc_turns_on_the_egui_clock() {
        assert_eq!(spinner_angle(0, true), 0.0);
        assert!((spinner_angle(225, true) - std::f32::consts::FRAC_PI_2).abs() < 0.001);
        assert_eq!(spinner_angle(900, true), 0.0, "one turn per period");
        assert_eq!(spinner_angle(225, false), 0.0, "animation off rests the arc");
        let arc = spinner_arc(16.0, 0.0);
        assert_eq!(arc.len(), 25);
        assert!((arc[0].0 - 14.5).abs() < 0.001 && (arc[0].1 - 8.0).abs() < 0.001);
        // The three-quarter sweep ends a quarter turn short
        // of closing, at the top of the 16 pt box.
        let end = arc[24];
        assert!((end.0 - 8.0).abs() < 0.001 && (end.1 - 1.5).abs() < 0.001);
        assert!(spinner_arc(f32::NAN, 0.0).is_empty());
        assert!(spinner_arc(16.0, f32::INFINITY).is_empty());
        assert!(spinner_arc(0.0, 0.0).is_empty());
    }

    #[test]
    fn primitive_nodes_carry_role_label_and_state() {
        let mut item = MenuItem::new("Mute notifications").disabled().hint("Ctrl+M");
        item.submenu = true;
        let node = menu_item_node(&item, true);
        assert_eq!(node.label.as_deref(), Some("Mute notifications"));
        assert_eq!(node.disabled, Some(true));
        assert_eq!(node.expanded, Some(false));
        assert!(node.active_descendant);
        assert!(node.validate().is_empty(), "{:?}", node.validate());
        assert!(dialog_node("Delete chat?", true).validate().is_empty());
        assert!(dialog_node("About", false).validate().is_empty());
        let mut toasts = ToastState::new();
        toasts.push(ToastKind::Error, "Failed", None, 0);
        let node = toast_node(toasts.current().unwrap());
        assert_eq!(node.label.as_deref(), Some("Failed"));
        assert!(node.validate().is_empty(), "{:?}", node.validate());
        let slider = SliderState::new(0.0, 2.0, 0.05, 1.0);
        let node = slider_node(&slider, "Playback speed");
        assert_eq!(node.label.as_deref(), Some("Playback speed"));
        assert!(node.validate().is_empty(), "{:?}", node.validate());
        // The combobox trigger names the field alone and
        // carries the standing choice as its value, the
        // expanded state following the open list; the
        // label never repeats the choice.
        let options = vec!["Light".to_owned(), "Dark".to_owned()];
        let mut combo = ComboboxState { selected: Some(1), ..ComboboxState::new() };
        let node = combobox_node(&combo, &options, "Theme");
        assert_eq!(node.role, Some(gpui::Role::ComboBox));
        assert_eq!(node.label.as_deref(), Some("Theme"));
        assert_eq!(node.value.as_deref(), Some("Dark"));
        assert_eq!(node.expanded, Some(false));
        assert!(node.validate().is_empty(), "{:?}", node.validate());
        combo.open = true;
        assert_eq!(combobox_node(&combo, &options, "Theme").expanded, Some(true));
        // Filter text stands as the value while typing,
        // and no choice stamps no value at all.
        combo.query = "Li".to_owned();
        assert_eq!(combobox_node(&combo, &options, "Theme").value.as_deref(), Some("Li"));
        combo.query.clear();
        combo.selected = None;
        assert_eq!(combobox_node(&combo, &options, "Theme").value, None);
    }

    #[test]
    fn dialog_card_yields_on_narrow_windows() {
        assert_eq!(DialogState::card_width(1440.0), 400.0);
        assert_eq!(DialogState::card_width(320.0), 288.0);
        assert_eq!(DialogState::card_width(280.0), 248.0);
    }

    #[test]
    fn toast_ttl_and_busy_rules() {
        let mut toasts = ToastState::new();
        toasts.push(ToastKind::Busy, "Downloading", None, 0);
        assert!(!toasts.tick(60_000), "busy never expires");
        assert!(toasts.current().unwrap().dismissible(), "busy carries its close");
        toasts.push(ToastKind::Info, "Saved", None, 60_000);
        assert!(!toasts.current().unwrap().dismissible(), "info dismisses itself");
        assert!(!toasts.tick(64_999));
        assert!(toasts.tick(65_000), "info dismisses at 5 s");
        toasts.push(ToastKind::Error, "Failed", Some("Retry".into()), 0);
        assert!(toasts.current().unwrap().dismissible(), "error carries its close");
        toasts.clear_busy();
        assert!(toasts.current().is_some(), "results survive clear_busy");
        assert!(toasts.tick(10_000), "error dismisses at 10 s");
    }
}

#[cfg(test)]
mod batch11_clamp_origin_tests {
    use super::*;

    #[test]
    fn stray_origin_rests_at_the_margin() {
        let origin = clamp_origin(f32::NAN, f32::INFINITY, 200.0, 100.0, (800.0, 600.0), 8.0);
        assert_eq!(origin, (8.0, 8.0));
        assert_eq!(clamp_origin(700.0, 550.0, 200.0, 100.0, (800.0, 600.0), 8.0), (592.0, 492.0));
        assert_eq!(clamp_origin(10.0, 10.0, 200.0, 100.0, (800.0, 600.0), f32::NAN), (10.0, 10.0));
    }
}

#[cfg(test)]
mod batch12_primitives_width_tests {
    use super::*;

    #[test]
    fn stray_widths_rest() {
        assert_eq!(menu_width(f32::NAN), MENU_MIN_W);
        assert_eq!(menu_width(999.0), MENU_MAX_W);
        assert_eq!(slider_fraction(50.0, 0.0, f32::NAN), 0.0);
    }
}

#[cfg(test)]
mod batch12_combobox_tests {
    use super::*;

    #[test]
    fn huge_highlight_rests_at_last_match() {
        let options = vec!["a".to_owned(), "b".to_owned()];
        let mut state = ComboboxState { highlighted: usize::MAX, ..Default::default() };
        state.move_highlight(&options, 1);
        assert_eq!(state.highlighted, 1);
    }
}

#[cfg(test)]
mod focus_id_index_tests {
    use super::*;

    #[test]
    fn focus_id_index_admits_each_id_once_below_and_past_the_line() {
        // The short seats answer a short collection
        // on their standing lengths and samples and
        // the one table every longer stretch,
        // doubling as it grows:
        // a duplicate never admits twice in any shape
        // and a blank id never admits at all.
        let mut index = FocusIdIndex::new();
        let mut standing: Vec<String> = Vec::new();
        for n in 0..200 {
            let id = format!("stop-{n}");
            assert!(index.admits_at(&id, standing.len(), |seat| standing[seat].as_str()));
            standing.push(id);
            // A duplicate behind a crossing still
            // draining answers duplicate beside the
            // fresh admissions draining it.
            if n % 10 == 9 {
                assert!(!index.admits_at(
                    &format!("stop-{}", n - 1),
                    standing.len(),
                    |seat| standing[seat].as_str()
                ));
            }
        }
        assert!(!index.admits_at("stop-0", standing.len(), |seat| standing[seat].as_str()));
        assert!(!index.admits_at("stop-199", standing.len(), |seat| standing[seat].as_str()));
        assert!(index.admits_at("stop-fresh", standing.len(), |seat| {
            standing[seat].as_str()
        }));
        assert!(!index.admits_at("  ", standing.len(), |seat| standing[seat].as_str()));
        assert!(!index.admits_at("", 0, |seat| standing[seat].as_str()));
        // A short collection answers the same way
        // before any table stands: the first id keeps
        // its seat and the next id admits beside it,
        // on the standing lengths and samples beside
        // the seats, the two ids sharing one length
        // there.
        let mut short = FocusIdIndex::new();
        let standing = ["stop-a".to_owned(), "stop-b".to_owned()];
        assert!(short.admits_at("stop-a", 0, |seat| standing[seat].as_str()));
        assert!(!short.admits_at("stop-a", 1, |seat| standing[seat].as_str()));
        assert!(short.admits_at("stop-b", 1, |seat| standing[seat].as_str()));
        assert!(short.table.is_none(), "a short collection carries no table");
        // A duplicate at either line starts no
        // crossing: at the short seats it opens no
        // table and at a growth line it doubles
        // nothing, and the first fresh id past each
        // line opens the crossing its admission needs
        // and drains one step into it.
        let mut crossing = FocusIdIndex::new();
        let mut standing: Vec<String> = Vec::new();
        for n in 0..FOCUS_ID_SHORT_BELOW {
            let id = format!("cross-{n}");
            assert!(crossing.admits_at(&id, standing.len(), |seat| {
                standing[seat].as_str()
            }));
            standing.push(id);
        }
        assert!(!crossing.admits_at("cross-0", standing.len(), |seat| {
            standing[seat].as_str()
        }));
        assert!(crossing.table.is_none(), "a duplicate opens no table");
        // The first fresh id past the seats opens
        // the table at its first slot count and
        // drains one step of the short seats into
        // it instead of hashing every standing id
        // whole, and a duplicate answers duplicate
        // off the drained seats and the seats not
        // yet drained alike while the drain stands.
        let id = format!("cross-{FOCUS_ID_SHORT_BELOW}");
        assert!(crossing.admits_at(&id, standing.len(), |seat| {
            standing[seat].as_str()
        }));
        standing.push(id);
        assert_eq!(
            crossing.migrate, FOCUS_ID_MIGRATE_SHORT_PER_ADMIT,
            "one drain step stands behind the opening"
        );
        assert!(crossing.old.is_none(), "no old table stands at the opening");
        assert!(!crossing.admits_at("cross-0", standing.len(), |seat| {
            standing[seat].as_str()
        }));
        assert!(!crossing.admits_at("cross-15", standing.len(), |seat| {
            standing[seat].as_str()
        }));
        for n in (FOCUS_ID_SHORT_BELOW + 1)..24 {
            let id = format!("cross-{n}");
            assert!(crossing.admits_at(&id, standing.len(), |seat| {
                standing[seat].as_str()
            }));
            standing.push(id);
        }
        assert_eq!(
            crossing.migrate, FOCUS_ID_SHORT_BELOW,
            "the short seats drained whole ahead of the growth line"
        );
        assert_eq!(
            crossing.table.as_deref().map(<[(u64, u32)]>::len),
            Some(FOCUS_ID_TABLE_FIRST_SLOTS),
            "a fresh id opened the table"
        );
        assert!(!crossing.admits_at("cross-0", standing.len(), |seat| {
            standing[seat].as_str()
        }));
        assert_eq!(
            crossing.table.as_deref().map(<[(u64, u32)]>::len),
            Some(FOCUS_ID_TABLE_FIRST_SLOTS),
            "a duplicate doubles nothing"
        );
        assert!(crossing.admits_at("cross-fresh", standing.len(), |seat| {
            standing[seat].as_str()
        }));
        assert_eq!(
            crossing.table.as_deref().map(<[(u64, u32)]>::len),
            Some(FOCUS_ID_TABLE_FIRST_SLOTS * 2),
            "a fresh id opened the doubled table"
        );
        // The doubling drains in steps instead of
        // whole: the old table stands beside the
        // grown one behind one drain step, a
        // duplicate answers duplicate off either
        // table while the drain stands, and the old
        // table leaves whole behind its last slot.
        assert!(crossing.old.is_some(), "the old table stands draining");
        assert_eq!(
            crossing.migrate, FOCUS_ID_MIGRATE_SLOTS_PER_ADMIT,
            "one drain step stands behind the doubling"
        );
        standing.push("cross-fresh".to_owned());
        assert!(!crossing.admits_at("cross-fresh", standing.len(), |seat| {
            standing[seat].as_str()
        }));
        assert!(!crossing.admits_at("cross-0", standing.len(), |seat| {
            standing[seat].as_str()
        }));
        assert!(!crossing.admits_at("cross-23", standing.len(), |seat| {
            standing[seat].as_str()
        }));
        assert!(crossing.admits_at("cross-drained", standing.len(), |seat| {
            standing[seat].as_str()
        }));
        standing.push("cross-drained".to_owned());
        assert!(crossing.old.is_none(), "the old table drained whole and left");
        // Every id standing before the doubling
        // still answers duplicate behind it, the
        // standing hashes reinserted as they stood.
        for n in 0..24 {
            assert!(!crossing.admits_at(&format!("cross-{n}"), standing.len(), |seat| {
                standing[seat].as_str()
            }));
        }
        // Hashes crafted onto one home and stride
        // of the raw hash scatter by the fold: the
        // same low home bits and high stride bits
        // with different middle bits probe by
        // different strides, and every stride stands
        // odd so the sequence walks every slot.
        let first = 3u64 | (5u64 << 32);
        let second = first | (7u64 << 16);
        let (first_home, first_step) = focus_id_home_step(first, 31);
        let (second_home, second_step) = focus_id_home_step(second, 31);
        assert_eq!(first_home, second_home);
        assert_ne!(first_step, second_step);
        assert_eq!(first_step & 1, 1);
        assert_eq!(second_step & 1, 1);
        // The chunk fold tells ids apart on their
        // last byte alone, short or past one chunk,
        // and stands still on the same id whole, so
        // a duplicate hashes to its standing seat
        // and a neighbour never answers for it.
        assert_ne!(focus_id_hash("stop-0"), focus_id_hash("stop-1"));
        assert_ne!(
            focus_id_hash("media-staged-tile-6401"),
            focus_id_hash("media-staged-tile-6402")
        );
        assert_eq!(
            focus_id_hash("media-staged-caption"),
            focus_id_hash("media-staged-caption")
        );
        // The end sample tells same-length short
        // ids apart at their tails and stands still
        // on the same id, and a short collection
        // admits a same-length neighbour beside the
        // standing id while its duplicate answers
        // duplicate there.
        assert_ne!(
            focus_id_sample(b"staged-remove-6401"),
            focus_id_sample(b"staged-remove-6402")
        );
        assert_eq!(
            focus_id_sample(b"staged-remove-6401"),
            focus_id_sample(b"staged-remove-6401")
        );
        let mut sampled = FocusIdIndex::new();
        let standing = [
            "staged-remove-6401".to_owned(),
            "staged-remove-6402".to_owned(),
        ];
        assert!(sampled.admits_at(&standing[0], 0, |seat| standing[seat].as_str()));
        assert!(!sampled.admits_at(&standing[0], 1, |seat| standing[seat].as_str()));
        assert!(sampled.admits_at(&standing[1], 1, |seat| standing[seat].as_str()));
        assert!(sampled.table.is_none(), "the samples carry no table");
        // A long id hashes its sampled chunks
        // alone: two ids sharing their length and
        // head, middle and tail chunks share the
        // hash and the probe sequence behind the
        // seats, and the standing bytes still tell
        // them apart there, each admitting once
        // and answering duplicate behind the other.
        let long_a = "media-staged-remove-1234567890";
        let long_b = "media-staXed-remove-1234567890";
        assert_eq!(long_a.len(), long_b.len());
        assert_eq!(focus_id_hash(long_a), focus_id_hash(long_b));
        assert_ne!(
            focus_id_hash(long_a),
            focus_id_hash("media-staged-remove-1234567891")
        );
        // Sequential ids sharing one prefix scatter
        // over the home slots under the final mix
        // instead of gathering where their last
        // digits left the fold's low bits, the long
        // sampled ids and the whole short ids alike,
        // while the sampled collision above still
        // shares its hash whole.
        for prefix in ["media-staged-remove-123456789", "media-staged-tile-"] {
            let mut homes = std::collections::HashSet::new();
            for at in 0..96 {
                homes.insert(focus_id_hash(&format!("{prefix}{at}")) & 127);
            }
            assert!(
                homes.len() > 60,
                "sequential {prefix} ids scatter over the home slots"
            );
        }
        let mut long_index = FocusIdIndex::new();
        let mut standing: Vec<String> = Vec::new();
        for n in 0..FOCUS_ID_SHORT_BELOW {
            let id = format!("long-{n}");
            assert!(long_index.admits_at(&id, standing.len(), |seat| {
                standing[seat].as_str()
            }));
            standing.push(id);
        }
        assert!(long_index.admits_at(long_a, standing.len(), |seat| {
            standing[seat].as_str()
        }));
        standing.push(long_a.to_owned());
        assert!(long_index.admits_at(long_b, standing.len(), |seat| {
            standing[seat].as_str()
        }));
        standing.push(long_b.to_owned());
        assert!(!long_index.admits_at(long_a, standing.len(), |seat| {
            standing[seat].as_str()
        }));
        assert!(!long_index.admits_at(long_b, standing.len(), |seat| {
            standing[seat].as_str()
        }));
    }
}
