//! WDS design tokens for the GPUI rewrite, ported 1:1 from the
//! settled egui tables so the two shells cannot drift:
//!
//! * colors: `crates/core/src/theme.rs` (`Tokens::native_dark`,
//!   pixel-measured from WhatsApp Windows, and
//!   `Tokens::native_light`, the WDS light block of WhatsApp Web
//!   corroborated by native light screenshots), plus the derived
//!   floating-surface fills from `crates/ui-kit/src/theme.rs`
//!   (`popup_fill`, `context_menu_fill`, `hairline`,
//!   `modal_backdrop`);
//! * structure: radii, spacing, type ladder and line heights from
//!   `crates/ui-kit/src/theme.rs` and `RadiusTokens::native`.
//!
//! The module is a facade over small token groups ([`Colors`],
//! [`Radius`], [`Spacing`], [`TypeScale`], [`Layout`]). It owns no
//! entity and no state: the caller entity holds a [`Scheme`] and
//! reads `Theme::for_scheme(scheme)` during render, exactly like
//! the egui shell reads `Tokens` per frame.
//!
//! Honesty notes carried over from the source tables: light
//! `bg_search`, `bg_tile` and `bg_tile_alt` have no WDS counterpart
//! and no native light measurement (UNVERIFIED), so a filled
//! shape resting on the app ground or the panel derives its
//! fill with [`Colors::ground_step`] / [`Colors::panel_step`]
//! (the ui-kit derivations) instead of wearing those rungs
//! raw, which vanish on the light cream ground and the white
//! panel. The dark muted text ramp is stepped up for WCAG AA
//! (UNVERIFIED against the
//! native app), and the light accent steps down from the WDS
//! `#1DAA61` to `#16814A` for AA on white while the badge keeps
//! the native bright green. Do not "fix" these back to raw WDS
//! values without re-measuring.

use gpui::{point, px, rgba, BoxShadow, Pixels, Rgba};

/// Which native scheme paints. `Auto` is deliberately absent: the
/// caller resolves the OS preference to one of these, the same
/// contract as `ThemeId::resolve` in core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Scheme {
    /// WhatsApp Windows dark, pixel-measured.
    #[default]
    Dark,
    /// WDS light block, corroborated by native screenshots.
    Light,
}

impl Scheme {
    /// The other scheme, for a theme toggle.
    #[must_use]
    pub const fn toggled(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    /// Whether this is the dark scheme.
    #[must_use]
    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

/// One token color: `0xRRGGBB` plus an alpha byte. Kept as plain
/// integers so the tables stay `const`, diffable against the egui
/// source, and testable without a GPUI app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    /// `0xRRGGBB`.
    pub hex: u32,
    /// 0 transparent, 255 opaque.
    pub alpha: u8,
}

/// Ink on the modal scrim: white in both schemes, because
/// the scrim itself (`modal_backdrop`) is the same dark
/// tint in both. The popup rung is a surface, not this ink.
pub const ON_SCRIM: Color = Color::opaque(0xff_ffff);

impl Color {
    /// No paint at all: the rest colour of a reserved
    /// ring seat, where the border stands in layout
    /// from the first paint and only its colour answers
    /// focus, so the seat never shifts when the ring
    /// lands and no translucent fill doubles under it.
    pub const TRANSPARENT: Self = Self::with_alpha(0x00_0000, 0);

    /// An opaque token color.
    #[must_use]
    pub const fn opaque(hex: u32) -> Self {
        // Mask to the RRGGBB token: stray high bits from
        // a custom theme value must never leak into the
        // paint value or the channel math.
        Self { hex: hex & 0x00ff_ffff, alpha: 255 }
    }

    /// A token color at an explicit alpha (scrims, shadows,
    /// selection washes).
    #[must_use]
    pub const fn with_alpha(hex: u32, alpha: u8) -> Self {
        Self { hex: hex & 0x00ff_ffff, alpha }
    }

    /// The GPUI paint value (`rgba` takes `0xRRGGBBAA`).
    #[must_use]
    pub fn gpui(self) -> Rgba {
        rgba((self.hex << 8) | u32::from(self.alpha))
    }

    /// Linear mix toward `other` by `t` in `0.0..=1.0`, the same
    /// derivation as `core::theme::mix`. Alpha mixes too; a
    /// non-finite `t` rests at `self` instead of painting black.
    #[must_use]
    pub fn mix(self, other: Self, t: f32) -> Self {
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        let channel = |shift: u32| {
            let a = ((self.hex >> shift) & 0xff) as f32;
            let b = ((other.hex >> shift) & 0xff) as f32;
            ((a + (b - a) * t).round() as u32) << shift
        };
        let alpha = (f32::from(self.alpha) + (f32::from(other.alpha) - f32::from(self.alpha)) * t)
            .round() as u8;
        Self { hex: channel(16) | channel(8) | channel(0), alpha }
    }

    /// WCAG relative luminance, the core derivation anchor:
    /// linearize each sRGB channel, then weight. Alpha is
    /// ignored, as in `core::theme::relative_luminance`.
    fn relative_luminance(self) -> f32 {
        let linear = |shift: u32| {
            let channel = ((self.hex >> shift) & 0xff) as f32 / 255.0;
            if channel <= 0.039_28 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
    }

    /// The readable ink on this fill: black or white,
    /// whichever computes to the higher WCAG contrast
    /// against it (`core::theme::on_color`).
    #[must_use]
    pub fn on_color(self) -> Self {
        let luminance = self.relative_luminance();
        let on_black = (luminance + 0.05) / 0.05;
        let on_white = 1.05 / (luminance + 0.05);
        if on_black >= on_white {
            Self::opaque(0x00_0000)
        } else {
            Self::opaque(0xff_ffff)
        }
    }

    /// The hover step for a filled control: 12 percent toward
    /// white when the fill is dark, 12 percent toward black
    /// when it is light (`core::theme::hover_step`). One
    /// derivation for every scheme, not a token.
    #[must_use]
    pub fn hover_step(self) -> Self {
        if self.relative_luminance() < 0.35 {
            self.mix(Self::opaque(0xff_ffff), 0.12)
        } else {
            self.mix(Self::opaque(0x00_0000), 0.12)
        }
    }
}

/// One default-avatar tint pair: the disc and the mark laid
/// over it, one hue family. Ported from ui-kit
/// `AVATAR_PAIRS_DARK` / `AVATAR_PAIRS_LIGHT`, sampled from
/// the owner's WhatsApp: identity colors, not scheme tokens,
/// so they do not follow the accent. Light slots 2, 5, 6
/// and 7 extend the sampled register and are UNVERIFIED, as
/// is the seed-to-slot assignment itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AvatarPair {
    /// The disc fill.
    pub disc: Color,
    /// The silhouette glyph tone over the disc.
    pub glyph: Color,
}

const fn pair(disc: u32, glyph: u32) -> AvatarPair {
    AvatarPair { disc: Color::opaque(disc), glyph: Color::opaque(glyph) }
}

/// The dark-register pairs, slot order shared with light so
/// an identity keeps its hue family across schemes.
pub const AVATAR_PAIRS_DARK: [AvatarPair; 8] = [
    pair(0x32_1b28, 0xeb_7c9f),
    pair(0x32_231e, 0xf0_9c7c),
    pair(0x1a_3428, 0xd9_f6e3),
    pair(0x2b_2135, 0xc4_a6e8),
    pair(0x1e_2a38, 0x8f_b8e8),
    pair(0x22_331c, 0xa8_d68f),
    pair(0x33_301c, 0xe8_d88f),
    pair(0x1c_3038, 0x8f_d4e8),
];

/// The light-register pairs: pale pastel disc, deep
/// saturated glyph. Slots 0, 1, 3 and 4 are pixel-sampled
/// from the owner's native light chat list.
pub const AVATAR_PAIRS_LIGHT: [AvatarPair; 8] = [
    pair(0xff_dae7, 0xd4_2a66),
    pair(0xfe_e2d8, 0xc4_532d),
    pair(0xd8_f3e5, 0x0e_7a52),
    pair(0xe8_e0ff, 0x5e_47de),
    pair(0xd2_e8fe, 0x00_63cb),
    pair(0xdf_f2cc, 0x55_8b0f),
    pair(0xfc_efc7, 0x9c_7a08),
    pair(0xd0_f0f4, 0x0e_7c96),
];

/// The own account's pair: neutral grays, sampled from the
/// owner's WhatsApp settings home. WhatsApp gives the
/// signed-in account (and channels) no hue.
pub const OWN_AVATAR_PAIR: AvatarPair = pair(0x66_7683, 0xd0_d7dd);

/// Semantic colors. Field names mirror `core::theme::Tokens` so a
/// surface porting from egui keeps its vocabulary; the last group
/// is the floating-surface derivations ui-kit computed per frame,
/// pinned here as values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colors {
    /// Rail and empty right side; full-window shell fill.
    pub bg_app: Color,
    /// Side panels (chat list, settings).
    pub bg_panel: Color,
    /// Alternate panel surface (cards, composer rung).
    pub bg_panel_alt: Color,
    /// Search pill, circular action buttons, selected list row.
    /// Light value UNVERIFIED (see module note).
    pub bg_search: Color,
    /// Empty-state tile rung (Calls). Light UNVERIFIED.
    pub bg_tile: Color,
    /// Second Calls tile rung. Light UNVERIFIED.
    pub bg_tile_alt: Color,
    /// Selected filter chip fill.
    pub chip_active: Color,
    /// Phone bottom bar fill (mobile single-pane mode).
    pub bg_nav_bar: Color,
    /// Phone portrait ground for the panel, conversation
    /// and drawer. Dark is the WhatsApp Android dark ground
    /// measured from the frozen native frame, not the
    /// desktop panel rung; light rests at the light panel
    /// white.
    pub bg_mobile_ground: Color,
    /// Selected tab glyph on the phone bottom bar.
    pub nav_selected_glyph: Color,
    /// Unselected tab glyph and label on the phone bottom
    /// bar. Dark is the near-white ink measured on the
    /// frozen mobile frame, not the desktop secondary
    /// text rung; light keeps the secondary rung.
    pub nav_inactive_ink: Color,
    /// Hairline over the phone bottom bar. Dark is the
    /// faint divider measured on the frozen mobile frame,
    /// not the desktop border rung; light keeps it.
    pub nav_divider: Color,
    /// Count badge and dot fill on the phone bottom bar.
    /// Dark is the lighter green measured on the frozen
    /// mobile frame, not the desktop badge rung; light
    /// keeps the badge rung.
    pub nav_badge_bg: Color,
    /// Chat area ground.
    pub bg_chat: Color,
    /// Primary text.
    pub text_primary: Color,
    /// Secondary text (previews, subtitles).
    pub text_secondary: Color,
    /// Faint text (timestamps).
    pub text_faint: Color,
    /// Brand accent (buttons, links). Light is the AA step.
    pub accent: Color,
    /// Text on the accent fill (WDS content-on-accent).
    pub on_accent: Color,
    /// Incoming bubble.
    pub bubble_in: Color,
    /// Outgoing bubble.
    pub bubble_out: Color,
    /// Unread badge fill.
    pub badge_bg: Color,
    /// Unread badge text.
    pub badge_text: Color,
    /// Subtle borders and separators.
    pub border: Color,
    /// End-to-end encryption notice card surface.
    pub system_chip: Color,
    /// Encryption notice text.
    pub system_text: Color,
    /// Business-platform notice card surface.
    pub notice_business: Color,
    /// Business-platform notice text.
    pub notice_business_text: Color,
    /// Generic official notice card surface.
    pub notice_system: Color,
    /// Generic official notice text.
    pub notice_system_text: Color,
    /// Destructive actions and failure text.
    pub danger: Color,
    /// Text on the danger fill (computed on-color per scheme).
    pub on_danger: Color,
    /// Warning tone (sync-paused triangle family).
    pub warning: Color,
    /// Read ticks.
    pub tick_read: Color,
    /// Keyboard focus ring. Equals the accent in both schemes:
    /// the dark accent and the AA-stepped light accent already
    /// clear 3.5:1 on every resting surface (core `focus_ring`).
    pub focus_ring: Color,
    /// Text selection wash: the accent at alpha 110.
    pub selection: Color,
    /// Floating surfaces (menus, popovers, dialogs): the rail
    /// rung in dark, the WDS elevated white in light.
    pub popup: Color,
    /// Chat-row context menu surface, measured from the native
    /// frame: a rung above every panel tone in dark.
    pub context_menu: Color,
    /// Context menu danger ink (softer than the dialog danger).
    pub context_menu_danger: Color,
    /// Readable hairline on floating surfaces: `border` mixed
    /// 16 percent toward the ink, precomputed per scheme.
    pub hairline: Color,
    /// Modal scrim: the tinted WDS `--modal-backdrop-solid`
    /// family (`#111B21`), alpha 217 dark / 128 light.
    pub modal_backdrop: Color,
    /// Shadow tint shared by every elevation tier (`#0B141A`);
    /// per-tier alpha lives in [`Shadow`].
    pub shadow_tint: Color,
}

impl Colors {
    /// The muted unread-badge pair: the badge fill pulled
    /// most of the way toward the faint ink, with its
    /// on-colour computed so the count stays readable in
    /// both schemes (ui-kit `muted_badge`, the egui chat
    /// row's grey variant). Derived from the standing
    /// badge token, so a custom accent greys the same way.
    #[must_use]
    pub fn muted_badge(self) -> (Color, Color) {
        let fill = self.badge_bg.mix(self.text_faint, 0.58);
        (fill, fill.on_color())
    }

    /// The card-soft fill: the canonical mid-step between
    /// the panel shell and the alt card rung, the alt tone
    /// mixed 52 percent over the panel tone (ui-kit
    /// `card_soft`), for an inner grouping that must read
    /// softer than a full card. The egui date and event
    /// pill wears it on the chat ground. In the dark
    /// scheme the step lands on the app rung (#1D1F1F),
    /// one rung below the alt fill the GPUI system chip
    /// still paints; in the light scheme panel and alt
    /// are both the white surface, so the step rests
    /// white and separates by its border alone.
    #[must_use]
    pub fn card_soft(self) -> Color {
        self.bg_panel.mix(self.bg_panel_alt, 0.52)
    }

    /// Menu row hover wash: the popup surface mixed toward the
    /// search rung, ui-kit's `menu_wash_fill` at full hover.
    #[must_use]
    pub fn menu_hover(self) -> Color {
        self.popup.mix(self.bg_search, 1.0)
    }

    /// Menu row pressed wash: one step past hover.
    #[must_use]
    pub fn menu_pressed(self) -> Color {
        // pressed_step darkens a dark fill 12 percent toward
        // black and lightens a light fill 12 percent toward
        // white; the popup rung decides which side we are on.
        let pole = if self.popup.hex == 0xffffff {
            Color::opaque(0xffffff)
        } else {
            Color::opaque(0x000000)
        };
        self.bg_search.mix(pole, 0.12)
    }

    /// Context menu row hover wash: the menu fill lightened
    /// 8 percent (toward white in dark, toward panel-alt in
    /// light), measured from the native frame.
    #[must_use]
    pub fn context_menu_hover(self) -> Color {
        let target = if self.context_menu.hex == 0xffffff {
            self.bg_panel_alt
        } else {
            Color::opaque(0xffffff)
        };
        self.context_menu.mix(target, 0.08)
    }

    /// Context menu row pressed wash: the same step at 14 percent.
    #[must_use]
    pub fn context_menu_pressed(self) -> Color {
        let target = if self.context_menu.hex == 0xffffff {
            self.bg_panel_alt
        } else {
            Color::opaque(0xffffff)
        };
        self.context_menu.mix(target, 0.14)
    }

    /// A filled action shape resting on the app ground (the
    /// empty-state shortcut discs, the status share ovals, the
    /// calls tiles): the ground stepped toward the ink by
    /// `step`, then toward the ink again by the hover factor
    /// (ui-kit `ground_step_fill`). Derived from the ground it
    /// sits on, not from the search rung: in the light scheme
    /// the search rung (#F0F2F5) and the cream ground
    /// (#F7F5F3) are the same luminance, so a disc wearing the
    /// search or tile rung vanishes into the pane and only its
    /// glyph shows. The dark steps land on the measured rungs
    /// (0.045 is the tile tone, its full hover the second tile
    /// tone, 0.08 the search tone), so the dark scheme keeps
    /// its measured fills while the light fill separates from
    /// the ground by construction. The light result stays
    /// UNVERIFIED against a native light frame, like the rungs
    /// it replaces.
    #[must_use]
    pub fn ground_step(self, step: f32, hover: f32) -> Color {
        let base = self.bg_app.mix(self.text_primary, step);
        base.mix(self.text_primary, 0.07 * hover)
    }

    /// A filled shape resting on the panel itself (action
    /// discs, media placeholder tiles, hover discs on panel
    /// rows): the panel tone stepped halfway toward its hover
    /// tone (ui-kit `panel_step_rgb`). The alt panel rung
    /// cannot carry these in the light scheme, where it equals
    /// the panel (both #FFFFFF), so a disc or hover wearing it
    /// vanishes and only its glyph shows. The dark step lands
    /// on the measured alt rung (#242626) within one unit per
    /// channel, so the dark scheme keeps its fills; the light
    /// step separates from the white panel by construction
    /// and stays UNVERIFIED against a native light frame.
    #[must_use]
    pub fn panel_step(self) -> Color {
        self.bg_panel.mix(self.bg_panel.hover_step(), 0.5)
    }

    /// The dark search rung derived from the ground it rests
    /// on: the panel tone stepped 11 percent toward the ink.
    /// From the desktop panel (#161717) the step lands on the
    /// measured search rung (#2E2F2F) exactly, the same
    /// derivation the chat list selected wash stands on, so a
    /// caller whose panel rung has moved to another ground
    /// (the portrait phone ground) gets the search tone of
    /// that ground at the desktop step size instead of the
    /// neutral desktop grey slab over it. The derived tone
    /// on any ground but the desktop panel is UNVERIFIED
    /// against a native frame; it is a ground derivation,
    /// not a measurement. Dark only: the light search rung
    /// rests on the same white ground in every shape and
    /// keeps its table value, so light callers must not
    /// re-derive it with this step.
    #[must_use]
    pub fn search_step(self) -> Color {
        self.bg_panel.mix(self.text_primary, 0.11)
    }
}

/// Corner radii, the WDS shape ladder. There is no 20 step in
/// WDS shape; panel was aligned 20 to 16 in wave 0.6.0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Radius {
    /// Panels, cards, menus, popovers (`--card-corner-radius`).
    pub panel: f32,
    /// Centered dialogs (`--dialog-corner-radius`).
    pub dialog: f32,
    /// Bottom sheets and large media (`--bottom-sheet-corner-radius`).
    pub sheet: f32,
    /// Large pill buttons (`--button-corner-radius`).
    pub button: f32,
    /// Medium pill buttons (`--button-corner-radius-medium`).
    pub button_medium: f32,
    /// Small surfaces and controls.
    pub small: f32,
    /// Micro surfaces, menu row washes, message bubbles sit one
    /// step up at `bubble`.
    pub micro: f32,
    /// Message bubbles.
    pub bubble: f32,
    /// Chips, checkboxes, small media corners. Fixed geometry.
    pub tiny: f32,
    /// Progress and segment tracks. Fixed geometry.
    pub hairline: f32,
}

impl Radius {
    /// The native ladder, identical in both schemes.
    pub const NATIVE: Self = Self {
        panel: 16.0,
        dialog: 32.0,
        sheet: 24.0,
        button: 22.0,
        button_medium: 18.0,
        small: 12.0,
        micro: 8.0,
        bubble: 12.0,
        tiny: 4.0,
        hairline: 2.0,
    };
}

/// The spacing ladder: a 4 px scale with named half steps. A gap
/// in the app is one of these steps, never a bare literal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spacing {
    /// Hairline gap inside composite controls (2).
    pub half: f32,
    /// 4.
    pub s1: f32,
    /// 6.
    pub s1_5: f32,
    /// 8.
    pub s2: f32,
    /// 10.
    pub s2_5: f32,
    /// 12.
    pub s3: f32,
    /// 14.
    pub s3_5: f32,
    /// 16. Also the section gap and the popover padding.
    pub s4: f32,
    /// 18.
    pub s4_5: f32,
    /// 20.
    pub s5: f32,
    /// 24. Also the dialog padding.
    pub s6: f32,
}

impl Spacing {
    /// The shared ladder, identical in both schemes.
    pub const NATIVE: Self = Self {
        half: 2.0,
        s1: 4.0,
        s1_5: 6.0,
        s2: 8.0,
        s2_5: 10.0,
        s3: 12.0,
        s3_5: 14.0,
        s4: 16.0,
        s4_5: 18.0,
        s5: 20.0,
        s6: 24.0,
    };
}

/// The WDS type ladder and its line heights. Off-ladder shipped
/// steps (dialog title 20, dialog body 15, menu label 12 medium)
/// are named here so surfaces cannot drift per call site.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypeScale {
    /// Body3 / caption / label.
    pub caption: f32,
    /// Body2.
    pub body2: f32,
    /// Body1.
    pub body: f32,
    /// Dialog body, off the ladder by WDS design.
    pub dialog_body: f32,
    /// Dialog title, off the ladder by WDS design.
    pub dialog_title: f32,
    /// Headline2.
    pub heading: f32,
    /// Headline1.
    pub headline1: f32,
    /// LargeTitle2.
    pub title: f32,
    /// LargeTitle1.
    pub large_title: f32,
    /// Line height for Body1.
    pub leading_body: f32,
    /// Line height for Body2.
    pub leading_body2: f32,
    /// Line height for Body3.
    pub leading_caption: f32,
    /// Line height for LargeTitle.
    pub leading_title: f32,
}

impl TypeScale {
    /// The WDS ladder, identical in both schemes.
    pub const NATIVE: Self = Self {
        caption: 12.0,
        body2: 14.0,
        body: 16.0,
        dialog_body: 15.0,
        dialog_title: 20.0,
        heading: 22.0,
        headline1: 24.0,
        title: 28.0,
        large_title: 32.0,
        leading_body: 24.0,
        leading_body2: 20.0,
        leading_caption: 16.0,
        leading_title: 32.0,
    };
}

/// Shell geometry measured from the native app. The chat list is
/// fixed width (no drag splitter); the only shape variation is
/// the true 9:16 mobile single-pane mode.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    /// Navigation rail width.
    pub rail: f32,
    /// Chat list panel width.
    pub chat_list: f32,
    /// Conversation header height.
    pub header: f32,
    /// Chat list avatar diameter.
    pub avatar_list: f32,
    /// Header avatar diameter.
    pub avatar_header: f32,
    /// Search pill height.
    pub search_pill: f32,
    /// Composer pill height.
    pub composer: f32,
    /// Drawer (info dock) content inset, horizontal.
    pub drawer_inset_x: f32,
    /// Drawer content inset, vertical.
    pub drawer_inset_y: f32,
    /// Popover inner padding (`--popover-padding`).
    pub popover_padding: f32,
    /// Menu frame vertical padding; rows carry their own insets.
    pub menu_pad_y: f32,
    /// Dialog frame padding.
    pub dialog_padding: f32,
    /// Smallest pointer target a compact icon control answers on.
    pub hit_target_min: f32,
    /// Rail destination seat: a 48 pt rounded square in the
    /// 64 pt rail, the shell's measured nav button.
    pub rail_button: f32,
    /// Filter chip height (ui-kit `CHIP_HEIGHT`).
    pub chip_h: f32,
    /// Switch track width (ui-kit `SWITCH_W`).
    pub switch_w: f32,
    /// Switch track height (ui-kit `SWITCH_H`).
    pub switch_h: f32,
    /// Switch thumb diameter, inset 3 pt on every side.
    pub switch_thumb: f32,
    /// Radio ring diameter: a 20 pt ring with a 2 pt stroke.
    pub radio: f32,
    /// Radio centre diameter when selected.
    pub radio_dot: f32,
}

impl Layout {
    /// Measured native geometry, identical in both schemes.
    pub const NATIVE: Self = Self {
        rail: 64.0,
        chat_list: 440.0,
        header: 64.0,
        avatar_list: 49.0,
        avatar_header: 40.0,
        search_pill: 40.0,
        composer: 48.0,
        drawer_inset_x: 16.0,
        drawer_inset_y: 12.0,
        popover_padding: 16.0,
        menu_pad_y: 8.0,
        dialog_padding: 24.0,
        hit_target_min: 32.0,
        rail_button: 48.0,
        chip_h: 28.0,
        switch_w: 46.0,
        switch_h: 26.0,
        switch_thumb: 20.0,
        radio: 20.0,
        radio_dot: 10.0,
    };
}

/// One elevation tier. Resting surfaces carry no shadow (WA is
/// flat; the color ladder separates them). Floating primitives
/// paint these layers whole through [`box_shadows`], never a
/// GPUI preset: the preset large shadow drops 10 pt where the
/// native overlay drops 2.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    /// Vertical offset.
    pub offset_y: f32,
    /// Blur radius.
    pub blur: f32,
    /// Alpha over [`Colors::shadow_tint`].
    pub alpha: u8,
}

impl Shadow {
    /// Menus, popovers, toasts, tooltips: the native dropdown
    /// shadow, both layers whole (0 2px 5px at 26 percent over
    /// 0 2px 10px at 16 percent, the ui-kit `overlay_shadow`
    /// record; egui paints one layer and folds the pair, GPUI
    /// paints the pair itself).
    pub const OVERLAY_LAYERS: [Self; 2] = [
        Self { offset_y: 2.0, blur: 5.0, alpha: 66 },
        Self { offset_y: 2.0, blur: 10.0, alpha: 41 },
    ];

    /// Centered dialogs: the native modal elevation
    /// (0 12px 28px at 20 percent), the ui-kit `modal_shadow`
    /// layer whole.
    pub const MODAL_LAYERS: [Self; 1] = [Self { offset_y: 12.0, blur: 28.0, alpha: 51 }];

    /// Message bubbles: the thin bottom edge (0 1px 1px). Alpha
    /// differs per scheme; see [`Theme::bubble_shadow`].
    pub const BUBBLE_DARK: Self = Self { offset_y: 1.0, blur: 1.0, alpha: 72 };

    /// Message bubbles on the light ground (13 percent).
    pub const BUBBLE_LIGHT: Self = Self { offset_y: 1.0, blur: 1.0, alpha: 33 };
}

/// The GPUI shadow value for one elevation tier: every layer
/// at its native offset and blur, tinted by the scheme's
/// shadow tint at the layer's own alpha, no spread. The
/// native shadow does not follow the scheme, so both schemes
/// paint the same layers over the same tint.
#[must_use]
pub fn box_shadows(layers: &[Shadow], tint: Color) -> Vec<BoxShadow> {
    layers
        .iter()
        .map(|layer| BoxShadow {
            color: gpui::rgb_to_hsla(Color::with_alpha(tint.hex, layer.alpha).gpui()),
            offset: point(px(0.0), px(layer.offset_y)),
            blur_radius: px(layer.blur),
            spread_radius: px(0.0),
            inset: false,
        })
        .collect()
}

/// The full token set for one scheme: the facade every surface
/// reads. Cheap to copy; build it per render from the scheme the
/// caller entity owns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// The scheme these tokens paint.
    pub scheme: Scheme,
    /// Semantic colors.
    pub colors: Colors,
    /// Corner radii.
    pub radius: Radius,
    /// Spacing ladder.
    pub spacing: Spacing,
    /// Type ladder.
    pub type_scale: TypeScale,
    /// Shell geometry.
    pub layout: Layout,
}

impl Theme {
    /// Tokens for a scheme.
    #[must_use]
    pub const fn for_scheme(scheme: Scheme) -> Self {
        match scheme {
            Scheme::Dark => Self::dark(),
            Scheme::Light => Self::light(),
        }
    }

    /// The native dark table (WhatsApp Windows, pixel-measured).
    #[must_use]
    pub const fn dark() -> Self {
        Self {
            scheme: Scheme::Dark,
            colors: Colors {
                bg_app: Color::opaque(0x1d_1f1f),
                bg_panel: Color::opaque(0x16_1717),
                bg_panel_alt: Color::opaque(0x24_2626),
                bg_search: Color::opaque(0x2e_2f2f),
                bg_tile: Color::opaque(0x26_2828),
                bg_tile_alt: Color::opaque(0x34_3636),
                chip_active: Color::opaque(0x10_3529),
                bg_nav_bar: Color::opaque(0x0b_1014),
                bg_mobile_ground: Color::opaque(0x0b_1014),
                nav_selected_glyph: Color::opaque(0xd9_fdd3),
                nav_inactive_ink: Color::opaque(0xf0_f3f6),
                nav_divider: Color::opaque(0x12_151b),
                nav_badge_bg: Color::opaque(0x5e_bc6e),
                bg_chat: Color::opaque(0x16_1717),
                text_primary: Color::opaque(0xed_eded),
                text_secondary: Color::opaque(0xb0_b0b0),
                text_faint: Color::opaque(0x8f_8f8f),
                accent: Color::opaque(0x21_c063),
                on_accent: Color::opaque(0x0a_1014),
                bubble_in: Color::opaque(0x24_2626),
                bubble_out: Color::opaque(0x14_4d37),
                badge_bg: Color::opaque(0x21_c063),
                badge_text: Color::opaque(0x0a_1014),
                border: Color::opaque(0x26_2828),
                system_chip: Color::opaque(0x1d_1f1f),
                system_text: Color::opaque(0xff_d279),
                notice_business: Color::opaque(0x1d_1f1f),
                notice_business_text: Color::opaque(0x06_cf9c),
                notice_system: Color::opaque(0x1d_1f1f),
                notice_system_text: Color::opaque(0xa5_a5a5),
                danger: Color::opaque(0xf1_5c6d),
                on_danger: Color::opaque(0x000000),
                warning: Color::opaque(0xff_c531),
                tick_read: Color::opaque(0x53_bdeb),
                focus_ring: Color::opaque(0x21_c063),
                selection: Color::with_alpha(0x21_c063, 110),
                popup: Color::opaque(0x1d_1f1f),
                context_menu: Color::opaque(0x30_3b41),
                context_menu_danger: Color::opaque(0xea_5a5a),
                hairline: Color::opaque(0x46_4846),
                modal_backdrop: Color::with_alpha(0x11_1b21, 217),
                shadow_tint: Color::opaque(0x0b_141a),
            },
            radius: Radius::NATIVE,
            spacing: Spacing::NATIVE,
            type_scale: TypeScale::NATIVE,
            layout: Layout::NATIVE,
        }
    }

    /// The native light table (WDS light block, corroborated by
    /// native light screenshots).
    #[must_use]
    pub const fn light() -> Self {
        Self {
            scheme: Scheme::Light,
            colors: Colors {
                bg_app: Color::opaque(0xf7_f5f3),
                bg_panel: Color::opaque(0xffffff),
                bg_panel_alt: Color::opaque(0xffffff),
                bg_search: Color::opaque(0xf0_f2f5),
                bg_tile: Color::opaque(0xf0_f2f5),
                bg_tile_alt: Color::opaque(0xf0_f2f5),
                chip_active: Color::opaque(0xd9_fdd3),
                bg_nav_bar: Color::opaque(0xffffff),
                bg_mobile_ground: Color::opaque(0xffffff),
                nav_selected_glyph: Color::opaque(0x05_7e66),
                nav_inactive_ink: Color::opaque(0x66_6666),
                nav_divider: Color::opaque(0xe6_e6e6),
                nav_badge_bg: Color::opaque(0x25_d366),
                bg_chat: Color::opaque(0xf5_f1eb),
                text_primary: Color::opaque(0x0a_0a0a),
                text_secondary: Color::opaque(0x66_6666),
                text_faint: Color::opaque(0x66_7781),
                accent: Color::opaque(0x16_814a),
                on_accent: Color::opaque(0xffffff),
                bubble_in: Color::opaque(0xffffff),
                bubble_out: Color::opaque(0xd9_fdd3),
                badge_bg: Color::opaque(0x25_d366),
                badge_text: Color::opaque(0x000000),
                border: Color::opaque(0xe6_e6e6),
                system_chip: Color::opaque(0xff_f0d4),
                system_text: Color::opaque(0x11_1b21),
                notice_business: Color::opaque(0xd5_fded),
                notice_business_text: Color::opaque(0x11_1b21),
                notice_system: Color::opaque(0xffffff),
                notice_system_text: Color::opaque(0x11_1b21),
                danger: Color::opaque(0xea_0038),
                on_danger: Color::opaque(0xffffff),
                warning: Color::opaque(0xf0_b429),
                tick_read: Color::opaque(0x007bfc),
                focus_ring: Color::opaque(0x16_814a),
                selection: Color::with_alpha(0x16_814a, 110),
                popup: Color::opaque(0xffffff),
                context_menu: Color::opaque(0xffffff),
                context_menu_danger: Color::opaque(0xea_0038),
                hairline: Color::opaque(0xc3_c3c3),
                modal_backdrop: Color::with_alpha(0x11_1b21, 128),
                shadow_tint: Color::opaque(0x0b_141a),
            },
            radius: Radius::NATIVE,
            spacing: Spacing::NATIVE,
            type_scale: TypeScale::NATIVE,
            layout: Layout::NATIVE,
        }
    }

    /// This theme at an interface scale factor, the
    /// Advanced render scale. GPUI in the pinned
    /// gpui-ce has no zoom factor the way egui does, so
    /// the token ladders themselves scale: radii,
    /// spacing, type and component geometry. The shell
    /// geometry pair (rail, chat list) stays at the
    /// measured native widths the shell layout math
    /// stands on, and literal sizes a surface paints
    /// outside the tokens do not move; both bounds are
    /// recorded in PARITY.md. A non-finite or
    /// non-positive factor rests at the native table.
    #[must_use]
    pub fn scaled(mut self, factor: f32) -> Self {
        if !factor.is_finite() || factor <= 0.0 || (factor - 1.0).abs() < f32::EPSILON {
            return self;
        }
        // The offered render scales bound the ladder: a
        // stray factor rests at the nearest offered end
        // instead of blowing the tokens past the window.
        let factor = factor.clamp(0.75, 1.5);
        let radius = &mut self.radius;
        for value in [
            &mut radius.panel,
            &mut radius.dialog,
            &mut radius.sheet,
            &mut radius.button,
            &mut radius.button_medium,
            &mut radius.small,
            &mut radius.micro,
            &mut radius.bubble,
            &mut radius.tiny,
            &mut radius.hairline,
        ] {
            *value *= factor;
        }
        let spacing = &mut self.spacing;
        for value in [
            &mut spacing.half,
            &mut spacing.s1,
            &mut spacing.s1_5,
            &mut spacing.s2,
            &mut spacing.s2_5,
            &mut spacing.s3,
            &mut spacing.s3_5,
            &mut spacing.s4,
            &mut spacing.s4_5,
            &mut spacing.s5,
            &mut spacing.s6,
        ] {
            *value *= factor;
        }
        let type_scale = &mut self.type_scale;
        for value in [
            &mut type_scale.caption,
            &mut type_scale.body2,
            &mut type_scale.body,
            &mut type_scale.dialog_body,
            &mut type_scale.dialog_title,
            &mut type_scale.heading,
            &mut type_scale.headline1,
            &mut type_scale.title,
            &mut type_scale.large_title,
            &mut type_scale.leading_body,
            &mut type_scale.leading_body2,
            &mut type_scale.leading_caption,
            &mut type_scale.leading_title,
        ] {
            *value *= factor;
        }
        let layout = &mut self.layout;
        for value in [
            &mut layout.header,
            &mut layout.avatar_list,
            &mut layout.avatar_header,
            &mut layout.search_pill,
            &mut layout.composer,
            &mut layout.drawer_inset_x,
            &mut layout.drawer_inset_y,
            &mut layout.popover_padding,
            &mut layout.menu_pad_y,
            &mut layout.dialog_padding,
            &mut layout.hit_target_min,
            &mut layout.rail_button,
            &mut layout.chip_h,
            &mut layout.switch_w,
            &mut layout.switch_h,
            &mut layout.switch_thumb,
            &mut layout.radio,
            &mut layout.radio_dot,
        ] {
            *value *= factor;
        }
        self
    }

    /// The portrait ground derivation: the panel rung takes
    /// `bg_mobile_ground` (the measured WhatsApp Android
    /// dark ground; the light panel white), and in the dark
    /// scheme the chat ground moves with it while the raised
    /// rung (`bg_panel_alt`) and the search rung re-derive
    /// from that ground at the desktop step sizes
    /// (`Colors::panel_step` and `Colors::search_step`), the
    /// incoming bubble wearing the raised rung. Those
    /// derived rungs are a ground derivation UNVERIFIED
    /// against a native phone frame, not a measurement, and
    /// no native value is claimed for them. The measured
    /// rungs past the ground are the selected chip fill and
    /// the text inks: the frozen Android frame paints the
    /// chip #1A3429, over the desktop chip token, and the
    /// portrait bottom bar pill wears the same fill, while
    /// its primary text stands at #FCFEFF and its secondary
    /// text, the search hint among that text, at the
    /// blue-grey #989CA0, over the
    /// desktop table's neutral #EDEDED primary and its
    /// #B0B0B0 / #8F8F8F muted ramp. Only the native dark
    /// tokens take the measured inks: a custom accent's
    /// derived chip fill and a custom text token stand
    /// untouched, and the desktop dark table keeps its
    /// measured rungs whole. Light keeps its
    /// rungs exactly: its ground is the panel white in both
    /// shapes, so they already rest on it. The caller decides
    /// when the portrait ground applies (the true 9:16 mode,
    /// or a dark panel already standing on the mobile
    /// ground); re-applying derives the same rungs again,
    /// never a second step.
    #[must_use]
    pub fn portrait_ground(mut self) -> Self {
        // A theme already standing on the mobile ground
        // with a derived search rung keeps that rung: the
        // search step mixes toward the primary ink, which
        // the portrait text below brightens, so deriving
        // again on re-apply would step the rung a second
        // time. A desktop search rung still derives, even
        // on a panel already standing on the mobile ground.
        let search_derived = self.colors.bg_panel == self.colors.bg_mobile_ground
            && self.colors.bg_search.hex != 0x2e_2f2f;
        self.colors.bg_panel = self.colors.bg_mobile_ground;
        if self.scheme == Scheme::Dark {
            self.colors.bg_chat = self.colors.bg_mobile_ground;
            self.colors.bg_panel_alt = self.colors.panel_step();
            if !search_derived {
                self.colors.bg_search = self.colors.search_step();
            }
            self.colors.bubble_in = self.colors.bg_panel_alt;
            if self.colors.chip_active.hex == 0x10_3529 {
                self.colors.chip_active = Color::opaque(0x1a_3429);
            }
            // The measured Android inks, native tokens
            // only, after the rung derivations above so
            // the search fill keeps the tone it painted.
            if self.colors.text_primary.hex == 0xed_eded {
                self.colors.text_primary = Color::opaque(0xfc_feff);
            }
            if self.colors.text_secondary.hex == 0xb0_b0b0 {
                self.colors.text_secondary = Color::opaque(0x98_9ca0);
            }
            if self.colors.text_faint.hex == 0x8f_8f8f {
                self.colors.text_faint = Color::opaque(0x98_9ca0);
            }
        }
        self
    }

    /// Whether this theme paints the dark scheme.
    #[must_use]
    pub const fn is_dark(self) -> bool {
        self.scheme.is_dark()
    }

    /// The bubble shadow tier for this scheme.
    #[must_use]
    pub const fn bubble_shadow(self) -> Shadow {
        match self.scheme {
            Scheme::Dark => Shadow::BUBBLE_DARK,
            Scheme::Light => Shadow::BUBBLE_LIGHT,
        }
    }

    /// The default-avatar tint pair for an identity seed in
    /// this scheme's register; the slot is the seed modulo
    /// the eight hue families.
    #[must_use]
    pub const fn avatar_pair(self, seed: u8) -> AvatarPair {
        match self.scheme {
            Scheme::Dark => AVATAR_PAIRS_DARK[(seed % 8) as usize],
            Scheme::Light => AVATAR_PAIRS_LIGHT[(seed % 8) as usize],
        }
    }

    /// The neutral pair the own account, channels and Meta
    /// AI paint in, identical in both schemes.
    #[must_use]
    pub const fn own_avatar_pair(self) -> AvatarPair {
        OWN_AVATAR_PAIR
    }

    /// The filter chip's inset ring: the panel mixed toward
    /// the ink, 10 percent in dark and 20 in light (ui-kit
    /// chip). Selected and resting chips both carry it; the
    /// fill alone never separates a resting chip from the
    /// panel.
    #[must_use]
    pub fn chip_ring(self) -> Color {
        let step = if self.is_dark() { 0.10 } else { 0.20 };
        self.colors.bg_panel.mix(self.colors.text_primary, step)
    }

    /// The switch track while off: a tone step, never an
    /// outline (ui-kit `switch_paint` mixes the alt panel
    /// toward the faint tone at 30 percent). The search
    /// rung reads as a search field, not a switch track.
    #[must_use]
    pub fn switch_off_track(self) -> Color {
        self.colors.bg_panel_alt.mix(self.colors.text_faint, 0.30)
    }

    /// The switch thumb while off: the scheme's light pole,
    /// near-white on dark and the white shell surface on
    /// light, so the thumb separates from the grey track in
    /// both schemes. While on it takes `on_accent`.
    #[must_use]
    pub fn switch_off_thumb(self) -> Color {
        if self.is_dark() {
            self.colors.text_primary.mix(self.colors.bg_panel, 0.12)
        } else {
            self.colors.bg_panel
        }
    }
}

/// Shorthand for a token length as GPUI pixels, so render code
/// reads `px_of(theme.radius.panel)` instead of repeating `px()`
/// casts. Plain `px(value)` works too; this exists for call sites
/// that pass token fields around as `f32`.
#[must_use]
pub fn px_of(value: f32) -> Pixels {
    // A stray token rests finite instead of painting
    // at NaN or unbounded geometry.
    px(if value.is_finite() { value.clamp(-16_384.0, 16_384.0) } else { 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_table_pins_the_measured_native_rungs() {
        let t = Theme::dark();
        assert_eq!(t.colors.bg_panel.hex, 0x16_1717);
        assert_eq!(t.colors.bg_app.hex, 0x1d_1f1f);
        assert_eq!(t.colors.accent.hex, 0x21_c063);
        assert_eq!(t.colors.bubble_out.hex, 0x14_4d37);
        assert_eq!(t.colors.chip_active.hex, 0x10_3529);
        assert_eq!(t.colors.context_menu.hex, 0x30_3b41);
        assert_eq!(t.colors.modal_backdrop.alpha, 217);
    }

    #[test]
    fn light_table_pins_the_wds_light_block() {
        let t = Theme::light();
        assert_eq!(t.colors.bg_panel.hex, 0xffffff);
        assert_eq!(t.colors.bg_chat.hex, 0xf5_f1eb);
        assert_eq!(t.colors.bubble_out.hex, 0xd9_fdd3);
        assert_eq!(t.colors.badge_bg.hex, 0x25_d366);
        // The search and tile rungs keep the egui family tone,
        // UNVERIFIED: no WDS counterpart, no native light
        // measurement, so they must not drift silently.
        assert_eq!(t.colors.bg_search.hex, 0xf0_f2f5);
        assert_eq!(t.colors.bg_tile.hex, 0xf0_f2f5);
        assert_eq!(t.colors.bg_tile_alt.hex, 0xf0_f2f5);
        assert_eq!(t.colors.danger.hex, 0xea_0038);
        assert_eq!(t.colors.modal_backdrop.alpha, 128);
    }

    #[test]
    fn elevation_layers_pin_the_native_shadow_pair() {
        // The ui-kit frame record whole: the dropdown pair
        // 0 2px 5px at 26 percent over 0 2px 10px at 16
        // percent, and the modal 0 12px 28px at 20 percent,
        // over the shared #0B141A tint in both schemes. A
        // preset shadow drops far deeper, so the layers
        // themselves are the pin.
        assert_eq!(
            Shadow::OVERLAY_LAYERS,
            [
                Shadow { offset_y: 2.0, blur: 5.0, alpha: 66 },
                Shadow { offset_y: 2.0, blur: 10.0, alpha: 41 },
            ]
        );
        assert_eq!(Shadow::MODAL_LAYERS, [Shadow { offset_y: 12.0, blur: 28.0, alpha: 51 }]);
        for theme in [Theme::dark(), Theme::light()] {
            assert_eq!(theme.colors.shadow_tint.hex, 0x0b_141a);
            let painted = box_shadows(&Shadow::OVERLAY_LAYERS, theme.colors.shadow_tint);
            assert_eq!(painted.len(), 2);
            assert_eq!(painted[0].offset.y, px(2.0));
            assert_eq!(painted[0].blur_radius, px(5.0));
            assert_eq!(painted[1].blur_radius, px(10.0));
            assert_eq!(painted[0].spread_radius, px(0.0));
        }
    }

    #[test]
    fn muted_badge_greys_the_badge_fill_like_ui_kit() {
        // ui-kit `muted_badge`: badge_bg mixed 58 percent
        // toward text_faint, ink the fill's on-colour. Dark
        // stands on the measured accent badge (#21C063 over
        // the #161717 panel), light on the native bright
        // green badge; neither wears the raw faint ink as
        // its fill nor the panel as its text.
        let dark = Theme::dark().colors;
        assert_eq!(dark.badge_bg, dark.accent);
        assert_eq!(dark.muted_badge(), (Color::opaque(0x61_a47d), Color::opaque(0x00_0000)));
        let light = Theme::light().colors;
        assert_eq!(light.muted_badge(), (Color::opaque(0x4b_9e76), Color::opaque(0x00_0000)));
        // The on-colour rule itself, both poles.
        assert_eq!(dark.bg_panel.on_color(), Color::opaque(0xff_ffff));
        assert_eq!(light.bg_panel.on_color(), Color::opaque(0x00_0000));
    }

    #[test]
    fn structure_ladders_are_the_wds_steps() {
        let t = Theme::dark();
        assert_eq!(t.radius.panel, 16.0);
        assert_eq!(t.radius.dialog, 32.0);
        assert_eq!(t.radius.sheet, 24.0);
        assert_eq!(t.spacing.s4, 16.0);
        assert_eq!(t.type_scale.body, 16.0);
        assert_eq!(t.layout.rail, 64.0);
        assert_eq!(t.layout.chat_list, 440.0);
        assert_eq!(t.layout.rail_button, 48.0);
        assert_eq!(t.layout.chip_h, 28.0);
        // The switch thumb insets 3 pt on every side of the
        // 46 by 26 track, so its travel is pure translation.
        assert_eq!(t.layout.switch_w, 46.0);
        assert_eq!(t.layout.switch_h, t.layout.switch_thumb + 6.0);
        assert_eq!(t.layout.radio, 20.0);
        assert_eq!(t.layout.radio_dot, 10.0);
        // Structure never follows the scheme.
        assert_eq!(Theme::light().radius, t.radius);
        assert_eq!(Theme::light().layout, t.layout);
    }

    #[test]
    fn mix_and_washes_stay_on_their_surfaces() {
        let dark = Theme::dark().colors;
        assert_eq!(dark.menu_hover(), dark.bg_search);
        assert_ne!(dark.menu_pressed(), dark.menu_hover());
        assert_ne!(dark.context_menu_hover(), dark.context_menu);
        let light = Theme::light().colors;
        // The light hover wash must separate from the white popup,
        // the bug the ui-kit wash derivation fixed.
        assert_ne!(light.menu_hover(), light.popup);
        assert_eq!(
            Color::opaque(0x000000).mix(Color::opaque(0xffffff), f32::NAN),
            Color::opaque(0x000000)
        );
    }

    #[test]
    fn card_soft_is_the_panel_alt_mid_step_in_both_schemes() {
        // ui-kit `card_soft`: the alt rung mixed 52 percent
        // over the panel. Dark lands on the app rung, a
        // full step below the alt fill; light rests white
        // because panel and alt share the white surface.
        let dark = Theme::dark().colors;
        assert_eq!(dark.card_soft().hex, 0x1d_1f1f);
        assert_eq!(dark.card_soft(), dark.bg_app);
        assert_ne!(dark.card_soft(), dark.bg_panel);
        assert_ne!(dark.card_soft(), dark.bg_panel_alt);
        let light = Theme::light().colors;
        assert_eq!(light.card_soft().hex, 0xffffff);
        assert_eq!(light.card_soft(), light.bg_panel);
        assert_eq!(light.card_soft(), light.bg_panel_alt);
        // On the portrait ground the step follows the
        // re-derived rungs and stays between them.
        let portrait = Theme::dark().portrait_ground().colors;
        for shift in [16, 8, 0] {
            let panel = (portrait.bg_panel.hex >> shift) & 0xff;
            let soft = (portrait.card_soft().hex >> shift) & 0xff;
            let alt = (portrait.bg_panel_alt.hex >> shift) & 0xff;
            assert!(panel < soft && soft < alt, "soft step between rungs");
        }
    }

    #[test]
    fn chip_ring_and_switch_steps_follow_the_settled_derivations() {
        for theme in [Theme::dark(), Theme::light()] {
            // The ring separates from both chip fills, and
            // the off track separates from the panel and
            // from the thumb riding it.
            assert_ne!(theme.chip_ring(), theme.colors.bg_panel);
            assert_ne!(theme.chip_ring(), theme.colors.chip_active);
            assert_ne!(theme.switch_off_track(), theme.colors.bg_panel);
            assert_ne!(theme.switch_off_track(), theme.switch_off_thumb());
            assert_ne!(theme.switch_off_track(), theme.colors.bg_search);
        }
        // Light rests the thumb on the white shell surface.
        assert_eq!(Theme::light().switch_off_thumb(), Theme::light().colors.bg_panel);
    }

    #[test]
    fn ground_and_panel_steps_keep_dark_rungs_and_separate_in_light() {
        let dark = Theme::dark().colors;
        // The dark steps land on the measured rungs exactly:
        // the tile tone, its full hover the second tile tone,
        // and the search tone.
        assert_eq!(dark.ground_step(0.045, 0.0), dark.bg_tile);
        assert_eq!(dark.ground_step(0.045, 1.0), dark.bg_tile_alt);
        assert_eq!(dark.ground_step(0.08, 0.0), dark.bg_search);
        // The dark panel step lands on the measured alt rung
        // within one unit per channel.
        let dark_step = dark.panel_step().hex;
        for shift in [16, 8, 0] {
            let stepped = (dark_step >> shift) & 0xff;
            let measured = (dark.bg_panel_alt.hex >> shift) & 0xff;
            assert!(stepped.abs_diff(measured) <= 1);
        }
        let light = Theme::light().colors;
        // The unverified light search and tile rungs rest at
        // the ground luminance; the derived fills separate
        // from the cream ground and the white panel instead,
        // and hover moves each one further from its ground.
        assert_eq!(light.ground_step(0.045, 0.0).hex, 0xec_eae9);
        assert_eq!(light.ground_step(0.08, 0.0).hex, 0xe4_e2e0);
        assert_ne!(light.ground_step(0.045, 0.0), light.bg_app);
        assert_ne!(light.ground_step(0.045, 1.0), light.ground_step(0.045, 0.0));
        assert_eq!(light.panel_step().hex, 0xf0_f0f0);
        assert_ne!(light.panel_step(), light.bg_panel);
        assert_ne!(light.panel_step(), light.bg_panel_alt);
        // A non-finite step rests on the ground, never black.
        assert_eq!(light.ground_step(f32::NAN, 0.0), light.bg_app);
    }

    #[test]
    fn search_step_reproduces_the_desktop_rung_and_follows_the_ground() {
        let dark = Theme::dark().colors;
        // From the desktop panel the step is the measured
        // search rung exactly, so deriving it there moves
        // nothing.
        assert_eq!(dark.search_step(), dark.bg_search);
        assert_eq!(dark.search_step().hex, 0x2e_2f2f);
        // From the measured mobile ground the raised and
        // search steps keep the desktop step sizes (about
        // 15 then 10 units per channel) and the ground hue,
        // instead of the neutral desktop tones. Derived,
        // UNVERIFIED against a native phone frame.
        let mut mobile = dark;
        mobile.bg_panel = mobile.bg_mobile_ground;
        assert_eq!(mobile.panel_step().hex, 0x1a_1f22);
        assert_eq!(mobile.search_step().hex, 0x24_282c);
        assert_ne!(mobile.panel_step(), dark.bg_panel_alt);
        assert_ne!(mobile.search_step(), dark.bg_search);
        for shift in [16, 8, 0] {
            let ground = (mobile.bg_panel.hex >> shift) & 0xff;
            let raised = (mobile.panel_step().hex >> shift) & 0xff;
            let search = (mobile.search_step().hex >> shift) & 0xff;
            assert!(ground < raised && raised < search, "rungs ascend per channel");
        }
    }

    #[test]
    fn portrait_ground_derives_the_rungs_the_call_sites_painted() {
        // The five rungs the duplicated derivations moved,
        // pinned at the values they painted before the move:
        // panel, chat, raised, search and the incoming
        // bubble. The raised, search and bubble tones are
        // ground derivations, UNVERIFIED against a native
        // phone frame.
        let rungs = |theme: Theme| {
            (
                theme.colors.bg_panel.hex,
                theme.colors.bg_chat.hex,
                theme.colors.bg_panel_alt.hex,
                theme.colors.bg_search.hex,
                theme.colors.bubble_in.hex,
            )
        };
        let portrait = Theme::dark().portrait_ground();
        assert_eq!(rungs(portrait), (0x0b_1014, 0x0b_1014, 0x1a_1f22, 0x24_282c, 0x1a_1f22));
        // The portrait text inks are the frozen Android
        // frame's measured tones, and the desktop dark
        // table keeps its neutral ramp whole.
        assert_eq!(portrait.colors.text_primary.hex, 0xfc_feff);
        assert_eq!(portrait.colors.text_secondary.hex, 0x98_9ca0);
        assert_eq!(portrait.colors.text_faint.hex, 0x98_9ca0);
        assert_eq!(Theme::dark().colors.text_primary.hex, 0xed_eded);
        assert_eq!(Theme::dark().colors.text_secondary.hex, 0xb0_b0b0);
        assert_eq!(Theme::dark().colors.text_faint.hex, 0x8f_8f8f);
        // A custom text token stands untouched on the
        // portrait ground, token by token.
        let mut custom = Theme::dark();
        custom.colors.text_primary = Color::opaque(0x53_bdeb);
        custom.colors.text_secondary = Color::opaque(0xa0_a0a0);
        custom.colors.text_faint = Color::opaque(0x70_7070);
        let custom = custom.portrait_ground();
        assert_eq!(custom.colors.text_primary.hex, 0x53_bdeb);
        assert_eq!(custom.colors.text_secondary.hex, 0xa0_a0a0);
        assert_eq!(custom.colors.text_faint.hex, 0x70_7070);
        // Re-applying derives the same rungs, never a second
        // step, and no rung outside the five moves.
        assert_eq!(portrait.portrait_ground().colors, portrait.colors);
        assert_eq!(portrait.colors.bg_app, Theme::dark().colors.bg_app);
        assert_eq!(portrait.colors.bubble_out, Theme::dark().colors.bubble_out);
        // Light keeps its table exactly, and the non-color
        // tokens ride through untouched.
        assert_eq!(Theme::light().portrait_ground().colors, Theme::light().colors);
        let scaled = Theme::dark().scaled(1.25);
        assert_eq!(scaled.portrait_ground().spacing, scaled.spacing);
        assert_eq!(scaled.portrait_ground().radius, scaled.radius);
    }

    #[test]
    fn step_fills_have_call_sites_on_the_named_shapes() {
        // The derivations above only separate the light fills
        // where a shape actually wears them. Guard the migrated
        // call sites so a refactor cannot quietly return those
        // discs to the raw rungs that vanish in the light
        // scheme: the status audience disc (rest and hover),
        // the calls reaction disc (mine and hover), and the
        // business identity circle on the panel.
        // The file names ride concat! so they do not read as
        // dotted lookup keys to the i18n literal guard.
        let status = include_str!(concat!("status", ".rs"));
        let calls = include_str!(concat!("calls", ".rs"));
        let info_dock = include_str!(concat!("info_dock", ".rs"));
        assert!(status.matches(".ground_step(").count() >= 2);
        assert!(calls.matches(".ground_step(").count() >= 2);
        assert!(info_dock.matches(".panel_step(").count() >= 1);
    }

    #[test]
    fn scheme_toggles_and_resolves() {
        assert_eq!(Scheme::Dark.toggled(), Scheme::Light);
        assert_eq!(Theme::for_scheme(Scheme::Light).scheme, Scheme::Light);
        assert!(Theme::dark().is_dark());
    }

    #[test]
    fn render_scale_scales_tokens_and_keeps_shell_geometry() {
        let native = Theme::dark();
        let scaled = native.scaled(1.25);
        assert_eq!(scaled.type_scale.body, native.type_scale.body * 1.25);
        assert_eq!(scaled.spacing.s4, native.spacing.s4 * 1.25);
        assert_eq!(scaled.radius.panel, native.radius.panel * 1.25);
        assert_eq!(scaled.layout.composer, native.layout.composer * 1.25);
        // The shell geometry pair stands native, and the
        // colors never move.
        assert_eq!(scaled.layout.rail, native.layout.rail);
        assert_eq!(scaled.layout.chat_list, native.layout.chat_list);
        assert_eq!(scaled.colors, native.colors);
        assert_eq!(native.scaled(1.0), native);
        assert_eq!(native.scaled(f32::NAN), native);
        assert_eq!(native.scaled(0.0), native);
        assert_eq!(native.scaled(10.0), native.scaled(1.5));
        assert_eq!(native.scaled(0.1), native.scaled(0.75));
    }

    #[test]
    fn audited_token_provenance_stands_pinned() {
        // Batch 10 audit against the frozen WDS blocks: the
        // dark accent and panel match WDS exactly, the mobile
        // ground is the measured Android dark value, and the
        // light accent is the documented AA step, not raw WDS.
        assert_eq!(Theme::dark().colors.accent.hex, 0x21_c063);
        assert_eq!(Theme::dark().colors.bg_panel.hex, 0x16_1717);
        assert_eq!(Theme::dark().colors.bg_mobile_ground.hex, 0x0b_1014);
        // The phone bottom bar tokens stand on the frozen
        // mobile frame measure: near-white unselected ink,
        // the faint divider and the lighter badge green,
        // each apart from its desktop rung.
        let dark = Theme::dark().colors;
        assert_eq!(dark.nav_inactive_ink.hex, 0xf0_f3f6);
        assert_eq!(dark.nav_divider.hex, 0x12_151b);
        assert_eq!(dark.nav_badge_bg.hex, 0x5e_bc6e);
        let light = Theme::light().colors;
        assert_eq!(light.nav_inactive_ink.hex, light.text_secondary.hex);
        assert_eq!(light.nav_divider.hex, light.border.hex);
        assert_eq!(light.nav_badge_bg.hex, light.badge_bg.hex);
        assert_eq!(Theme::dark().colors.bubble_out.hex, 0x14_4d37);
        assert_eq!(Theme::light().colors.accent.hex, 0x16_814a);
        assert_eq!(Theme::light().colors.badge_bg.hex, 0x25_d366);
    }
}
