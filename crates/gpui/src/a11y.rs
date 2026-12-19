//! Accessibility facade for the GPUI rewrite: one place that turns
//! a surface's intent (this is a toggle, it is on, it is item 3 of
//! 12) into the GPUI accessibility builders, plus the pure checks
//! that keep the shell honest (WCAG contrast over the theme
//! tokens, touch-target floor, focus order) and the preference
//! resolution for reduced motion and high contrast.
//!
//! API basis: docs.rs/gpui-ce, checked against the crate
//! `Cargo.toml` pins (`gpui = { package = "gpui-ce", version =
//! "0.2" }`) by the compile gate, not just the latest docs.
//! Proven present in the pinned 0.2: `Role`, `Toggled`, and
//! `Orientation` re-exported at the crate root, and on
//! `StatefulInteractiveElement`: `role`, `aria_label`,
//! `aria_description`, `aria_keyshortcuts`,
//! `aria_active_descendant`, `aria_selected`, `aria_expanded`,
//! `aria_toggled`, `aria_numeric_value`,
//! `aria_numeric_value_step`, `aria_value`, `aria_placeholder`,
//! `aria_min_numeric_value`, `aria_max_numeric_value`,
//! `aria_orientation`, `aria_level`, `aria_position_in_set`,
//! and `aria_size_of_set`. Proven absent in 0.2 (the gate
//! rejected each one; the newer 0.3 docs add
//! `accessibility_id` but still list no hidden, disabled,
//! modal, or live builder): `aria_hidden`,
//! `accessibility_id`, `aria_disabled`, `aria_modal`,
//! `aria_live`, `aria_live_atomic`, and a crate-root `Live`
//! type. That state therefore lives only in [`A11y`] itself:
//! constructors set it, [`A11y::validate`] audits it, and
//! [`A11y::apply`] does not stamp it onto the element. Hidden
//! is the one case with a real equivalent: a node is only
//! reported to assistive technology when it has both a stable
//! id and a non-`None` role, so `apply` stamps nothing at all
//! on a hidden node and it stays unreported. For everything
//! else the builders need an `id` first (accessibility nodes
//! are matched across frames by id), so `apply` takes an
//! already-identified element and always sets the role;
//! callers keep owning the id. When the pin moves past 0.2,
//! re-check the absent list before wiring any of it up.
//!
//! The label names the element and the description supplements
//! it, announced after name, role, and value. Helpers below keep
//! that split: state that assistive technology announces itself
//! (selected, toggled, position in set) goes in the state fields,
//! never spelled into the label, so it cannot be announced twice.
//! The one exception is [`chat_row_label`]: unread count, mute,
//! and pin have no AccessKit state, so they ride in the label.
//!
//! OS preference detection stands in the desktop layer:
//! the XDG appearance portal and the GTK settings file on
//! Linux, the accessibility registry values on Windows,
//! and the universal access defaults on macOS feed
//! [`OsHints`], each probe stating only what the desktop
//! said and unknown staying unknown. Still UNVERIFIED: a
//! screen reader run and a full focus order audit on a
//! real device; the nodes, registry and keyboard rules
//! stand tested, the announcement itself does not.
//!
//! Wiring: the shell routes icon buttons and rows through
//! the constructors and rebuilds a [`FocusRegistry`] from
//! the painted destinations and overlays each frame. The
//! in-app choices follow the user through settings: the
//! Advanced animations switch gates motion, and the
//! increase contrast switch beside it paints
//! [`high_contrast_theme`] over the composed theme. An
//! untouched switch follows the system setting through
//! [`effective_switches`]; flipping it records the
//! explicit choice, which then wins in both directions.

use std::time::Duration;

use gpui::{prelude::*, Orientation, Role, Toggled};

use crate::i18n::{self, Locale};
use crate::theme::{Color, Theme};

// ----------------------------------------------------------------
// Roles, labels, and state
// ----------------------------------------------------------------

/// Tri-state toggle value, mapped to GPUI's `Toggled` in
/// [`A11y::apply`]. `Mixed` is the indeterminate checkbox and the
/// partially-applied formatting toggle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TriState {
    /// Off.
    #[default]
    Off,
    /// On.
    On,
    /// Neither, some of the controlled set is on.
    Mixed,
}

impl TriState {
    /// From a plain boolean.
    #[must_use]
    pub const fn from_bool(on: bool) -> Self {
        if on {
            Self::On
        } else {
            Self::Off
        }
    }

    /// Whether the control reads as on. `Mixed` is not on.
    #[must_use]
    pub const fn is_on(self) -> bool {
        matches!(self, Self::On)
    }

    const fn gpui(self) -> Toggled {
        match self {
            Self::Off => Toggled::False,
            Self::On => Toggled::True,
            Self::Mixed => Toggled::Mixed,
        }
    }
}

/// Layout axis for sliders, splitters, tab lists, and toolbars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Left to right.
    Horizontal,
    /// Top to bottom.
    Vertical,
}

impl Axis {
    const fn gpui(self) -> Orientation {
        match self {
            Self::Horizontal => Orientation::Horizontal,
            Self::Vertical => Orientation::Vertical,
        }
    }
}

/// Live-region urgency for toasts and status lines. `Polite`
/// waits for a pause, `Assertive` interrupts; reserve the latter
/// for failures the user must act on. Own state only for now:
/// the pinned gpui-ce 0.2 exports no `Live` type and no
/// `aria_live` builder to stamp it with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveRegion {
    /// Changes are not announced.
    Off,
    /// Announced at the next pause.
    Polite,
    /// Announced immediately, interrupting.
    Assertive,
}

/// One accessibility node as data: role, name, and every state
/// the spike's surfaces need, built by the constructors below and
/// stamped onto an element by [`A11y::apply`]. Keeping it a plain
/// struct means a surface can be audited ([`A11y::validate`]) and
/// unit-tested without a window, and the render code stays a
/// one-liner per control.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct A11y {
    /// AccessKit role. `None` only for the hidden decorative
    /// node and the plain container, neither of which is
    /// reported at all; every reported node carries a role.
    pub role: Option<Role>,
    /// Accessible name. Required for every interactive role.
    pub label: Option<String>,
    /// Supplementary text announced after name, role, and value
    /// (a settings subtitle, a hint). Never repeats the label.
    pub description: Option<String>,
    /// Author identifier for accessibility clients, stable
    /// across runs and unique in the tree. Distinct from the
    /// GPUI element id, which stays internal. Kept as state
    /// only: the pinned gpui-ce 0.2 has no `accessibility_id`
    /// builder, so [`A11y::apply`] cannot stamp it yet.
    pub accessibility_id: Option<String>,
    /// Shortcut assistive technology announces, in the same
    /// spelling the keymap binds. Announces only, binds nothing.
    pub keyshortcuts: Option<String>,
    /// Hide this element from assistive technology: `apply`
    /// stamps nothing, and a role-less node is not reported.
    /// Never set on anything focusable.
    pub hidden: bool,
    /// A plain container around controls that carry their
    /// own nodes: no role, no name, no state, and `apply`
    /// stamps nothing, so assistive technology meets the
    /// children themselves instead of a wrapper that would
    /// nest them inside a third control. Unlike `hidden`
    /// it may still answer pointer taps on the strips its
    /// children do not cover, as long as every action it
    /// answers is also reachable through a named child.
    /// Never focusable, and it must carry nothing else:
    /// [`A11y::validate`] flags a container with a role, a
    /// label, or any state. Build it with
    /// [`A11y::container`], never `A11y::default()`, which
    /// is a broken node, not a container.
    pub container: bool,
    /// Report this node as the focused one while a composite
    /// ancestor (menu, listbox) holds keyboard focus.
    pub active_descendant: bool,
    /// Selected state: list item, tab, option.
    pub selected: Option<bool>,
    /// Expanded state: disclosure, tree node, menu trigger.
    pub expanded: Option<bool>,
    /// Toggled state: checkbox, switch, radio, toggle button.
    pub toggled: Option<TriState>,
    /// Disabled state. Kept as state only: the pinned
    /// gpui-ce 0.2 has no `aria_disabled` builder, so the
    /// control must reject input itself and assistive
    /// technology is not told yet.
    pub disabled: Option<bool>,
    /// Text value: input contents, progress readout.
    pub value: Option<String>,
    /// Placeholder read when a text input is empty. Never
    /// words the label already speaks whole: the
    /// constructors drop that spelling and
    /// [`A11y::validate`] flags it.
    pub placeholder: Option<String>,
    /// Numeric value with its range and step: slider, meter,
    /// progress. All four travel together or not at all.
    pub numeric: Option<NumericValue>,
    /// Layout axis where the role has one.
    pub orientation: Option<Axis>,
    /// Heading level, 1 is top.
    pub level: Option<usize>,
    /// One-based position within its set, with the set size, so
    /// assistive technology can announce "3 of 5".
    pub position_in_set: Option<usize>,
    /// Size of the set `position_in_set` counts into.
    pub size_of_set: Option<usize>,
    /// Modal dialog: the rest of the window is inert. Kept
    /// as state only; gpui-ce 0.2 has no `aria_modal`.
    pub modal: Option<bool>,
    /// Live-region urgency for changing content. Kept as
    /// state only; gpui-ce 0.2 has no `aria_live`.
    pub live: Option<LiveRegion>,
    /// Announce a live change as a whole instead of the diff.
    /// Kept as state only; gpui-ce 0.2 has no
    /// `aria_live_atomic`.
    pub live_atomic: Option<bool>,
}

/// A numeric value and the range it moves in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NumericValue {
    /// Current value.
    pub value: f64,
    /// Smallest value.
    pub min: f64,
    /// Largest value.
    pub max: f64,
    /// Amount one step changes the value, when stepped.
    pub step: Option<f64>,
}

impl A11y {
    /// A node with just a role and a name; chain the `with_`
    /// setters for state, or prefer a constructor below.
    #[must_use]
    pub fn new(role: Role, label: impl Into<String>) -> Self {
        Self { role: Some(role), label: Some(label.into()), ..Self::default() }
    }

    /// Decorative content assistive technology must skip: a
    /// divider glyph, a duplicated avatar initial. The element
    /// still renders and still takes input, so never use this on
    /// anything focusable or clickable.
    #[must_use]
    pub fn decorative() -> Self {
        Self { hidden: true, ..Self::default() }
    }

    /// A plain container whose children carry their own
    /// nodes: a row holding sibling buttons, where giving
    /// the row a role would nest the buttons inside a
    /// third control and naming it would announce the
    /// same action twice. The container itself is not
    /// reported; it may still answer pointer taps on the
    /// padding its children do not cover when a named
    /// child reaches the same action. This is the one
    /// honest role-less, label-less shape beside
    /// [`A11y::decorative`]; a bare `A11y::default()` is
    /// neither and fails [`A11y::validate`].
    #[must_use]
    pub fn container() -> Self {
        Self { container: true, ..Self::default() }
    }

    /// Attach supplementary description text. A blank
    /// description attaches nothing: stamping it would
    /// announce empty supplementary text after the
    /// name, the same double reading the placeholder
    /// rule refuses, and a caller holding an optional
    /// hint should not have to branch on its emptiness
    /// to keep the node clean.
    #[must_use]
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        let description = description.into();
        self.description = (!description.trim().is_empty()).then_some(description);
        self
    }

    /// Attach the stable author identifier. A blank id
    /// attaches nothing: it identifies no node and
    /// every blank id would collide with the next.
    #[must_use]
    pub fn with_accessibility_id(mut self, id: impl Into<String>) -> Self {
        let id = id.into();
        self.accessibility_id = (!id.trim().is_empty()).then_some(id);
        self
    }

    /// Attach the announced keyboard shortcut. A blank
    /// shortcut attaches nothing.
    #[must_use]
    pub fn with_keyshortcuts(mut self, shortcuts: impl Into<String>) -> Self {
        let shortcuts = shortcuts.into();
        self.keyshortcuts = (!shortcuts.trim().is_empty()).then_some(shortcuts);
        self
    }

    /// Mark disabled (or explicitly enabled).
    #[must_use]
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = Some(disabled);
        self
    }

    /// Mark selected (or explicitly not).
    #[must_use]
    pub fn with_selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    /// Mark expanded (or collapsed).
    #[must_use]
    pub fn with_expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }

    /// Set the position within its set: `position` is one-based.
    #[must_use]
    pub fn with_position(mut self, position: usize, size: usize) -> Self {
        // The announcement is one-based inside its set:
        // a stray zero or past-the-end position rests
        // at the nearest real place instead of reading
        // as a place the set does not hold.
        let size = size.max(1);
        self.position_in_set = Some(position.clamp(1, size));
        self.size_of_set = Some(size);
        self
    }

    /// Stamp this node onto an element that already has an id.
    /// The id is the caller's because it also keys GPUI state
    /// between frames; without it the builders have nothing to
    /// match the accessibility node to.
    pub fn apply<E: StatefulInteractiveElement>(&self, element: E) -> E {
        // The pinned gpui-ce 0.2 has no `aria_hidden`, so a
        // hidden node is kept out of the accessibility tree
        // the way the docs describe for role-less nodes: stamp
        // nothing, and without a role it is not reported. A
        // plain container is kept out the same way, so its
        // children stand as the reported nodes themselves.
        if self.hidden || self.container {
            return element;
        }
        let mut element = element;
        if let Some(role) = self.role {
            element = element.role(role);
        }
        // Blank name, description and shortcut stamp
        // nothing: an empty aria value announces
        // emptiness where the painted child or the
        // role alone would have spoken. The text
        // value below is the exception, an empty
        // input value is the state itself.
        if let Some(label) = self.label.as_deref().filter(|label| !label.trim().is_empty()) {
            element = element.aria_label(label.to_owned());
        }
        if let Some(description) =
            self.description.as_deref().filter(|text| !text.trim().is_empty())
        {
            element = element.aria_description(description.to_owned());
        }
        if let Some(shortcuts) =
            self.keyshortcuts.as_deref().filter(|text| !text.trim().is_empty())
        {
            element = element.aria_keyshortcuts(shortcuts.to_owned());
        }
        if self.active_descendant {
            element = element.aria_active_descendant();
        }
        if let Some(selected) = self.selected {
            element = element.aria_selected(selected);
        }
        if let Some(expanded) = self.expanded {
            element = element.aria_expanded(expanded);
        }
        if let Some(toggled) = self.toggled {
            element = element.aria_toggled(toggled.gpui());
        }
        if let Some(value) = &self.value {
            element = element.aria_value(value.clone());
        }
        if let Some(placeholder) =
            self.placeholder.as_deref().filter(|text| !text.trim().is_empty())
        {
            element = element.aria_placeholder(placeholder.to_owned());
        }
        if let Some(numeric) = self.numeric {
            element = element
                .aria_numeric_value(numeric.value)
                .aria_min_numeric_value(numeric.min)
                .aria_max_numeric_value(numeric.max);
            if let Some(step) = numeric.step {
                element = element.aria_numeric_value_step(step);
            }
        }
        if let Some(axis) = self.orientation {
            element = element.aria_orientation(axis.gpui());
        }
        if let Some(level) = self.level {
            element = element.aria_level(level);
        }
        if let Some(position) = self.position_in_set {
            element = element.aria_position_in_set(position);
        }
        if let Some(size) = self.size_of_set {
            element = element.aria_size_of_set(size);
        }
        element
    }

    /// Whether this node can receive keyboard focus by role.
    /// Structural roles (group, list, heading, label) cannot;
    /// the focus registry rejects them so Tab never lands on a
    /// container that does nothing.
    #[must_use]
    pub fn is_focusable_role(&self) -> bool {
        matches!(
            self.role,
            Some(
                Role::Button
                    | Role::DefaultButton
                    | Role::CheckBox
                    | Role::Switch
                    | Role::RadioButton
                    | Role::Link
                    | Role::TextInput
                    | Role::MultilineTextInput
                    | Role::SearchInput
                    | Role::ComboBox
                    | Role::EditableComboBox
                    | Role::Slider
                    | Role::SpinButton
                    | Role::Tab
                    | Role::MenuItem
                    | Role::MenuItemCheckBox
                    | Role::MenuItemRadio
                    | Role::ListBoxOption
                    | Role::ListItem
                    | Role::TreeItem
            )
        )
    }

    /// Audit this node against the rules the constructors are
    /// supposed to keep. Empty means clean. Surfaces run this in
    /// tests; a finding here is a bug in the surface, not a
    /// runtime state to render around.
    #[must_use]
    pub fn validate(&self) -> Vec<A11yIssue> {
        let mut issues = Vec::new();
        if self.container {
            // The container exception is bare or it is not
            // a container: any role, name, or state on it
            // would either nest its children inside a
            // control or be silently dropped by `apply`.
            // Bare is defined by whole-node equality with
            // [`A11y::container`] instead of a hand-listed
            // field enumeration, so a field added later is
            // compared by the derived `PartialEq` the day
            // it lands, with no check here to remember to
            // extend. Explicit off and empty values still
            // count as carried: `Some(false)` and
            // `Some("")` differ from the bare `None`, and
            // `apply` would drop them just as silently as
            // an on value. The one shape equality cannot
            // see is a carried value equal to the field's
            // own default, which is indistinguishable from
            // bare by construction.
            if *self != Self::container() {
                issues.push(A11yIssue::ContainerCarriesState);
            }
            return issues;
        }
        if self.hidden {
            // Bare is the whole exception, as with the
            // container: `apply` stamps nothing on a
            // hidden node, so any role, name or state it
            // carries is dropped silently instead of
            // announced, and the audit says so.
            if *self != Self::decorative() {
                issues.push(A11yIssue::HiddenCarriesState);
            }
            if self.is_focusable_role() {
                issues.push(A11yIssue::HiddenFocusable);
            }
            return issues;
        }
        if self.role.is_none() {
            issues.push(A11yIssue::MissingRole);
        }
        let label = self.label.as_deref().map(str::trim).unwrap_or("");
        if label.is_empty() {
            issues.push(A11yIssue::MissingLabel);
        }
        if let Some(description) = &self.description {
            if !label.is_empty() && description.trim() == label {
                issues.push(A11yIssue::DescriptionRepeatsLabel);
            }
        }
        if let Some(placeholder) = &self.placeholder {
            if !label.is_empty() && label_speaks_whole(label, placeholder) {
                issues.push(A11yIssue::PlaceholderRepeatsLabel);
            }
        }
        if let Some(level) = self.level {
            if !(1..=6).contains(&level) {
                issues.push(A11yIssue::HeadingLevelOutOfRange(level));
            }
        }
        if let (Some(position), Some(size)) = (self.position_in_set, self.size_of_set) {
            if position == 0 || position > size {
                issues.push(A11yIssue::PositionOutOfSet { position, size });
            }
        }
        if self.position_in_set.is_some() != self.size_of_set.is_some() {
            issues.push(A11yIssue::PositionWithoutSize);
        }
        if let Some(numeric) = self.numeric {
            if numeric.min > numeric.max
                || numeric.value < numeric.min
                || numeric.value > numeric.max
                || !numeric.value.is_finite()
                || !numeric.min.is_finite()
                || !numeric.max.is_finite()
            {
                issues.push(A11yIssue::NumericOutOfRange);
            }
            if let Some(step) = numeric.step {
                if step <= 0.0 || !step.is_finite() {
                    issues.push(A11yIssue::NumericStepInvalid);
                }
            }
        }
        if self.toggled.is_some()
            && !matches!(
                self.role,
                Some(
                    Role::CheckBox
                        | Role::Switch
                        | Role::RadioButton
                        | Role::Button
                        | Role::MenuItemCheckBox
                        | Role::MenuItemRadio
                )
            )
        {
            issues.push(A11yIssue::ToggledOnWrongRole);
        }
        if self.selected.is_some()
            && !matches!(
                self.role,
                Some(
                    Role::Tab
                        | Role::ListItem
                        | Role::ListBoxOption
                        | Role::TreeItem
                        | Role::Row
                        | Role::Button
                )
            )
        {
            issues.push(A11yIssue::SelectedOnWrongRole);
        }
        if self.expanded.is_some()
            && !matches!(
                self.role,
                Some(
                    Role::Button
                        | Role::DefaultButton
                        | Role::Link
                        | Role::ComboBox
                        | Role::EditableComboBox
                        | Role::MenuItem
                        | Role::MenuItemCheckBox
                        | Role::MenuItemRadio
                        | Role::TreeItem
                        | Role::ListItem
                        | Role::Row
                )
            )
        {
            issues.push(A11yIssue::ExpandedOnWrongRole);
        }
        if self.numeric.is_some()
            && !matches!(self.role, Some(Role::Slider | Role::ProgressIndicator | Role::SpinButton))
        {
            issues.push(A11yIssue::NumericOnWrongRole);
        }
        if self.level.is_some() && !matches!(self.role, Some(Role::Heading)) {
            issues.push(A11yIssue::LevelOnWrongRole);
        }
        if self.live_atomic == Some(true) && self.live.is_none() {
            issues.push(A11yIssue::LiveAtomicWithoutLive);
        }
        // Blank supplementary text announces emptiness;
        // the `with_` setters drop it, a hand-built
        // node carrying it fails here.
        if self.description.as_deref().is_some_and(|text| text.trim().is_empty()) {
            issues.push(A11yIssue::EmptyDescription);
        }
        if self.keyshortcuts.as_deref().is_some_and(|text| text.trim().is_empty()) {
            issues.push(A11yIssue::EmptyKeyshortcuts);
        }
        if self.accessibility_id.as_deref().is_some_and(|text| text.trim().is_empty()) {
            issues.push(A11yIssue::EmptyAccessibilityId);
        }
        // State on a role that cannot carry it is
        // stamped by `apply` and then announced
        // nowhere, or worse, read as a different
        // control than the one painted. The
        // constructors pin each state to its roles;
        // these arms catch the hand-built pairing.
        if self.orientation.is_some()
            && !matches!(
                self.role,
                Some(
                    Role::Slider
                        | Role::SpinButton
                        | Role::TabList
                        | Role::Menu
                        | Role::Toolbar
                        | Role::ListBox
                        | Role::List
                        | Role::Group
                )
            )
        {
            issues.push(A11yIssue::OrientationOnWrongRole);
        }
        if self.placeholder.is_some()
            && !matches!(
                self.role,
                Some(
                    Role::TextInput
                        | Role::MultilineTextInput
                        | Role::SearchInput
                        | Role::EditableComboBox
                )
            )
        {
            issues.push(A11yIssue::PlaceholderOnWrongRole);
        }
        if self.value.is_some()
            && !matches!(
                self.role,
                Some(
                    Role::TextInput
                        | Role::MultilineTextInput
                        | Role::SearchInput
                        | Role::ComboBox
                        | Role::EditableComboBox
                        | Role::Slider
                        | Role::SpinButton
                        | Role::ProgressIndicator
                )
            )
        {
            issues.push(A11yIssue::ValueOnWrongRole);
        }
        if self.modal.is_some()
            && !matches!(self.role, Some(Role::Dialog | Role::AlertDialog))
        {
            issues.push(A11yIssue::ModalOnWrongRole);
        }
        if self.live.is_some() && !matches!(self.role, Some(Role::Status | Role::Alert)) {
            issues.push(A11yIssue::LiveOnWrongRole);
        }
        if self.active_descendant
            && !matches!(
                self.role,
                Some(
                    Role::ListBoxOption
                        | Role::MenuItem
                        | Role::MenuItemCheckBox
                        | Role::MenuItemRadio
                        | Role::Tab
                        | Role::ListItem
                        | Role::TreeItem
                        | Role::Row
                )
            )
        {
            issues.push(A11yIssue::ActiveDescendantOnWrongRole);
        }
        issues
    }
}

/// One audit finding from [`A11y::validate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum A11yIssue {
    /// No role: the node is never reported to assistive tech.
    MissingRole,
    /// Interactive or named role without an accessible name.
    MissingLabel,
    /// Description repeats the label and would be read twice.
    DescriptionRepeatsLabel,
    /// Placeholder repeats words the label already speaks
    /// whole and would be read twice over an empty field.
    PlaceholderRepeatsLabel,
    /// Hidden node with a focusable role.
    HiddenFocusable,
    /// Plain container carrying a role, a name, or state:
    /// the container exception only holds while it is bare.
    ContainerCarriesState,
    /// Heading level outside 1..=6.
    HeadingLevelOutOfRange(usize),
    /// One-based position outside its set.
    PositionOutOfSet {
        /// The offending position.
        position: usize,
        /// The set size it was counted against.
        size: usize,
    },
    /// Position and size must travel together.
    PositionWithoutSize,
    /// Numeric value outside its range, or non-finite.
    NumericOutOfRange,
    /// Numeric step not positive and finite.
    NumericStepInvalid,
    /// Toggled state on a role that cannot toggle.
    ToggledOnWrongRole,
    /// Selected state on a role that cannot be selected.
    SelectedOnWrongRole,
    /// Expanded state on a role that opens nothing.
    ExpandedOnWrongRole,
    /// Numeric value on a role with no range to announce.
    NumericOnWrongRole,
    /// Heading level on a role that is not a heading.
    LevelOnWrongRole,
    /// Atomic live region without a live region.
    LiveAtomicWithoutLive,
    /// Hidden node carrying a role, a name, or state
    /// `apply` would drop silently.
    HiddenCarriesState,
    /// Description present but blank.
    EmptyDescription,
    /// Keyboard shortcut present but blank.
    EmptyKeyshortcuts,
    /// Accessibility id present but blank.
    EmptyAccessibilityId,
    /// Orientation on a role with no layout axis.
    OrientationOnWrongRole,
    /// Placeholder on a role that takes no text.
    PlaceholderOnWrongRole,
    /// Text value on a role that holds no value.
    ValueOnWrongRole,
    /// Modal state on a role that is not a dialog.
    ModalOnWrongRole,
    /// Live region on a role that announces nothing.
    LiveOnWrongRole,
    /// Active descendant on a role no composite owns.
    ActiveDescendantOnWrongRole,
}

// Constructors for the controls the shell actually has. Each one
// pins the role and the state fields that belong to it, so a call
// site cannot pair a switch with a selected state or forget the
// position on a tab.

/// A plain button. Icon-only buttons live or die by this label:
/// name the action ("Send message"), not the glyph.
#[must_use]
pub fn button(label: impl Into<String>) -> A11y {
    A11y::new(Role::Button, label)
}

/// The default action of a dialog, announced as such.
#[must_use]
pub fn default_button(label: impl Into<String>) -> A11y {
    A11y::new(Role::DefaultButton, label)
}

/// A button that stays pressed: formatting toggles, filter chips
/// that behave as toggles rather than tabs.
#[must_use]
pub fn toggle_button(label: impl Into<String>, pressed: bool) -> A11y {
    let mut node = button(label);
    node.toggled = Some(TriState::from_bool(pressed));
    node
}

/// A disclosure or menu trigger that opens and closes a surface.
#[must_use]
pub fn disclosure_button(label: impl Into<String>, expanded: bool) -> A11y {
    button(label).with_expanded(expanded)
}

/// A settings switch.
#[must_use]
pub fn switch(label: impl Into<String>, on: bool) -> A11y {
    let mut node = A11y::new(Role::Switch, label);
    node.toggled = Some(TriState::from_bool(on));
    node
}

/// A checkbox, tri-state where the surface needs it.
#[must_use]
pub fn checkbox(label: impl Into<String>, state: TriState) -> A11y {
    let mut node = A11y::new(Role::CheckBox, label);
    node.toggled = Some(state);
    node
}

/// One radio in a group, with its place in the group.
#[must_use]
pub fn radio(label: impl Into<String>, checked: bool, position: usize, size: usize) -> A11y {
    let mut node = A11y::new(Role::RadioButton, label).with_position(position, size);
    node.toggled = Some(TriState::from_bool(checked));
    node
}

/// One tab in a tab list, with its place in the list.
#[must_use]
pub fn tab(label: impl Into<String>, selected: bool, position: usize, size: usize) -> A11y {
    A11y::new(Role::Tab, label).with_selected(selected).with_position(position, size)
}

/// The tab list container. Structural: not focusable itself, the
/// selected tab carries focus.
#[must_use]
pub fn tab_list(label: impl Into<String>) -> A11y {
    let mut node = A11y::new(Role::TabList, label);
    node.orientation = Some(Axis::Horizontal);
    node
}

/// A link that opens a URL or jumps in-app.
#[must_use]
pub fn link(label: impl Into<String>) -> A11y {
    A11y::new(Role::Link, label)
}

/// A heading at `level` (1 is top). Section titles in settings
/// and the drawer, so screen-reader users can skim by heading.
#[must_use]
pub fn heading(label: impl Into<String>, level: usize) -> A11y {
    let mut node = A11y::new(Role::Heading, label);
    node.level = Some(level.clamp(1, 6));
    node
}

/// A named group of related controls: a settings section, the
/// formatting toolbar's button cluster.
#[must_use]
pub fn group(label: impl Into<String>) -> A11y {
    A11y::new(Role::Group, label)
}

/// A toolbar. Structural container; its buttons are the stops.
#[must_use]
pub fn toolbar(label: impl Into<String>, axis: Axis) -> A11y {
    let mut node = A11y::new(Role::Toolbar, label);
    node.orientation = Some(axis);
    node
}

/// A navigation region: the rail.
#[must_use]
pub fn navigation(label: impl Into<String>) -> A11y {
    A11y::new(Role::Navigation, label)
}

/// The main region: the conversation pane.
#[must_use]
pub fn main_region(label: impl Into<String>) -> A11y {
    A11y::new(Role::Main, label)
}

/// A list container: the chat list, a settings list.
#[must_use]
pub fn list(label: impl Into<String>) -> A11y {
    A11y::new(Role::List, label)
}

/// One selectable row in a list, with its place in the list.
#[must_use]
pub fn list_item(label: impl Into<String>, selected: bool, position: usize, size: usize) -> A11y {
    A11y::new(Role::ListItem, label).with_selected(selected).with_position(position, size)
}

/// A listbox container: mention suggestions, a picker.
#[must_use]
pub fn list_box(label: impl Into<String>) -> A11y {
    A11y::new(Role::ListBox, label)
}

/// One option in a listbox. `highlighted` is the active
/// descendant while the container holds keyboard focus.
#[must_use]
pub fn list_box_option(
    label: impl Into<String>,
    selected: bool,
    highlighted: bool,
    position: usize,
    size: usize,
) -> A11y {
    let mut node =
        A11y::new(Role::ListBoxOption, label).with_selected(selected).with_position(position, size);
    node.active_descendant = highlighted;
    node
}

/// A menu container.
#[must_use]
pub fn menu(label: impl Into<String>) -> A11y {
    let mut node = A11y::new(Role::Menu, label);
    node.orientation = Some(Axis::Vertical);
    node
}

/// One menu row. The highlighted row is the active descendant.
#[must_use]
pub fn menu_item(label: impl Into<String>, highlighted: bool) -> A11y {
    let mut node = A11y::new(Role::MenuItem, label);
    node.active_descendant = highlighted;
    node
}

/// A checkable menu row.
#[must_use]
pub fn menu_item_checkbox(label: impl Into<String>, state: TriState, highlighted: bool) -> A11y {
    let mut node = A11y::new(Role::MenuItemCheckBox, label);
    node.toggled = Some(state);
    node.active_descendant = highlighted;
    node
}

/// A modal dialog. Focus is trapped inside while it is open;
/// pair with a [`FocusRegistry`] trap group.
#[must_use]
pub fn dialog(label: impl Into<String>) -> A11y {
    let mut node = A11y::new(Role::Dialog, label);
    node.modal = Some(true);
    node
}

/// A destructive confirmation. Assertive by role: assistive
/// technology announces it on open.
#[must_use]
pub fn alert_dialog(label: impl Into<String>) -> A11y {
    let mut node = A11y::new(Role::AlertDialog, label);
    node.modal = Some(true);
    node
}

/// Whether the label already speaks `spoken` whole: as
/// the whole name (the debug log filter names itself by
/// its egui hint alone) or as its closing clause (the
/// empty composer's name ends with the painted hint,
/// "Message composer, empty. Type a message", and the
/// egui language field names itself "App language,
/// English"). Words that are only part of a longer name
/// are not spoken whole and do not repeat. One trailing
/// full stop on either side is punctuation, not wording.
fn label_speaks_whole(label: &str, spoken: &str) -> bool {
    let label = label.trim().trim_end_matches('.');
    let spoken = spoken.trim().trim_end_matches('.');
    if spoken.is_empty() {
        return false;
    }
    let Some(head) = label.strip_suffix(spoken) else {
        return false;
    };
    head.is_empty() || head.ends_with(". ") || head.ends_with(", ")
}

/// One text field node whole. A placeholder the label
/// already speaks is dropped, never stamped, and an
/// empty one with it: stamping either would announce
/// the words twice over the empty field, or announce
/// nothing where a hint was promised, the double
/// reading the description rule already refuses. The
/// painted hint is the surface's own child and stands
/// either way; a placeholder saying more than the name
/// keeps its place.
fn input_node(
    role: Role,
    label: impl Into<String>,
    value: impl Into<String>,
    placeholder: impl Into<String>,
) -> A11y {
    let label = label.into();
    let placeholder = placeholder.into();
    let mut node = A11y::new(role, label.clone());
    node.value = Some(value.into());
    if !placeholder.trim().is_empty() && !label_speaks_whole(&label, &placeholder) {
        node.placeholder = Some(placeholder);
    }
    node
}

/// A single-line text field.
#[must_use]
pub fn text_input(
    label: impl Into<String>,
    value: impl Into<String>,
    placeholder: impl Into<String>,
) -> A11y {
    input_node(Role::TextInput, label, value, placeholder)
}

/// The composer: multi-line, value and placeholder carried so
/// assistive technology reads the draft, not just the name.
#[must_use]
pub fn multiline_input(
    label: impl Into<String>,
    value: impl Into<String>,
    placeholder: impl Into<String>,
) -> A11y {
    input_node(Role::MultilineTextInput, label, value, placeholder)
}

/// The chat-list search pill.
#[must_use]
pub fn search_input(
    label: impl Into<String>,
    value: impl Into<String>,
    placeholder: impl Into<String>,
) -> A11y {
    input_node(Role::SearchInput, label, value, placeholder)
}

/// A combobox field: the egui language and business-hours
/// pickers, a named field whose current choice and open
/// state assistive technology announces, never a plain
/// disclosure button. The choice rides as the value, so
/// the label names the field alone; a label already
/// ending in the choice, the egui "App language,
/// English" spelling, drops the value rather than
/// announcing the choice twice, and an empty choice
/// stamps no value at all.
#[must_use]
pub fn combobox(label: impl Into<String>, value: impl Into<String>, expanded: bool) -> A11y {
    let label = label.into();
    let value = value.into();
    let mut node = A11y::new(Role::ComboBox, label.clone()).with_expanded(expanded);
    if !value.trim().is_empty() && !label_speaks_whole(&label, &value) {
        node.value = Some(value);
    }
    node
}

/// One numeric value held inside its own range, the egui
/// seek rule: `seek_widget_info` clamps the position into
/// the media and a duration-less slider reports disabled
/// at zero with no step declared, where stamping the raw
/// numbers announced a position past the end and a step
/// over an empty range. A finite value clamps to the
/// range the caller named, an inverted range rests at its
/// low end, and a step over an empty range, or one that
/// is not positive and finite, is dropped rather than
/// announced. Non-finite bounds or value stand as given
/// for [`A11y::validate`] to flag, never silently
/// rewritten into a number nothing measured.
fn numeric_in_range(numeric: NumericValue) -> NumericValue {
    if !numeric.min.is_finite() || !numeric.max.is_finite() {
        return numeric;
    }
    let max = numeric.max.max(numeric.min);
    let value = if numeric.value.is_finite() {
        numeric.value.clamp(numeric.min, max)
    } else {
        numeric.value
    };
    let step = numeric.step.filter(|step| max > numeric.min && *step > 0.0 && step.is_finite());
    NumericValue { value, min: numeric.min, max, step }
}

/// A slider with its full range, so the value announces as a
/// proportion, not a bare number. The value stands inside
/// the range, and an empty range (a seek track before its
/// duration lands) reads disabled at the low end with no
/// step, the egui seek slider whole.
#[must_use]
pub fn slider(label: impl Into<String>, numeric: NumericValue, axis: Axis) -> A11y {
    let numeric = numeric_in_range(numeric);
    let mut node = A11y::new(Role::Slider, label);
    if numeric.max <= numeric.min {
        node.disabled = Some(true);
    }
    node.numeric = Some(numeric);
    node.orientation = Some(axis);
    node
}

/// A progress indicator. `None` numeric is indeterminate.
/// A standing value reads inside its range, never past
/// the whole it is a share of.
#[must_use]
pub fn progress(label: impl Into<String>, numeric: Option<NumericValue>) -> A11y {
    let mut node = A11y::new(Role::ProgressIndicator, label);
    node.numeric = numeric.map(numeric_in_range);
    node
}

/// An image with a name: a shared photo, a sticker. Images with
/// no information (avatar next to a named row) are
/// [`A11y::decorative`] instead.
#[must_use]
pub fn image(label: impl Into<String>) -> A11y {
    A11y::new(Role::Image, label)
}

/// A status line or toast announced politely: "Message sent",
/// "Reconnecting". Atomic, so the whole line is read.
#[must_use]
pub fn status(label: impl Into<String>) -> A11y {
    let mut node = A11y::new(Role::Status, label);
    node.live = Some(LiveRegion::Polite);
    node.live_atomic = Some(true);
    node
}

/// An alert announced assertively: a send failure, a dropped
/// session. Interrupt sparingly.
#[must_use]
pub fn alert(label: impl Into<String>) -> A11y {
    let mut node = A11y::new(Role::Alert, label);
    node.live = Some(LiveRegion::Assertive);
    node.live_atomic = Some(true);
    node
}

/// Accessible name for a chat-list row, in the surface's
/// locale: the state words resolve through the catalog
/// (`chats.row_pinned`, `chats.row_muted`, and the
/// `conversation.unread_*` pair), never hardcoded English.
/// Unread count, mute, and pin have no AccessKit state, so
/// they are spelled into the name; selection and position
/// stay in state fields where
/// assistive technology announces them itself. The preview is
/// deliberately not in the name: it changes under the user and
/// belongs in the description if anywhere.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn chat_row_label(
    name: &str,
    unread: u32,
    mentioned: bool,
    muted: bool,
    pinned: bool,
    locale: Locale,
) -> String {
    let mut label = name.trim().to_owned();
    if pinned {
        label.push_str(", ");
        label.push_str(i18n::t("chats.row_pinned", locale));
    }
    if muted {
        label.push_str(", ");
        label.push_str(i18n::t("chats.row_muted", locale));
    }
    if let Some(unread) = unread_badge_label(unread, locale) {
        label.push_str(", ");
        label.push_str(&unread);
    }
    if mentioned {
        label.push_str(", ");
        label.push_str(i18n::t("chats.row_mentioned", locale));
    }
    label
}

/// A chat-list row node: name from [`chat_row_label`], preview
/// as description, selection and position as state.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn chat_row(
    name: &str,
    preview: Option<&str>,
    unread: u32,
    mentioned: bool,
    muted: bool,
    pinned: bool,
    selected: bool,
    position: usize,
    size: usize,
    locale: Locale,
) -> A11y {
    let node = list_item(
        chat_row_label(name, unread, mentioned, muted, pinned, locale),
        selected,
        position,
        size,
    );
    match preview.map(str::trim).filter(|p| !p.is_empty()) {
        Some(preview) => node.with_description(preview.to_owned()),
        None => node,
    }
}

/// Accessible name for an unread badge standing alone, for the
/// surfaces where the badge is its own node. `None` at zero:
/// no badge, no node.
#[must_use]
pub fn unread_badge_label(unread: u32, locale: Locale) -> Option<String> {
    match unread {
        0 => None,
        n => Some(i18n::plural(
            "conversation.unread_one",
            "conversation.unread_messages",
            u64::from(n),
            locale,
        )),
    }
}

// ----------------------------------------------------------------
// Focus order registry
// ----------------------------------------------------------------

/// Which region of the shell a focusable control belongs to.
/// Declaration order is Tab order across regions, the painted
/// order: the debug banner strip over the body first while
/// debug mode stands, then the rail, then the panel (the
/// list, or the settings and business panels replacing it),
/// then the conversation and composer, then the drawer.
/// Dialog and menu sort last because they only exist while
/// open, where a trap scopes traversal to them anyway.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FocusGroup {
    /// Debug banner doors and the inspector controls
    /// under them, only while `--debug` stands.
    Debug,
    /// Navigation rail.
    Rail,
    /// Chat list panel, search first.
    ChatList,
    /// Settings panel replacing the list.
    Settings,
    /// Conversation header and message actions.
    Conversation,
    /// Composer and its toolbar.
    Composer,
    /// Info drawer.
    Drawer,
    /// Standing toast action and close, after the
    /// drawer they float over and before any menu.
    Toast,
    /// Open menu or popover. Trapped while present,
    /// under the account switcher and a dialog: Tab
    /// cycles the standing popover's stops and never
    /// walks the surface behind it, the modal rule
    /// the popovers now share.
    Menu,
    /// Open account switcher. Trapped while present,
    /// under a dialog: the switcher stands over the
    /// connect screen and the rail alike, so Tab walks
    /// its rows only and never the controls behind it,
    /// while a modal dialog over it still wins.
    AccountSwitcher,
    /// Open modal dialog. Trapped while present.
    Dialog,
}

/// One registered focus stop. The id is the surface's stable
/// string id, the same one it stamps on the element, so the
/// registry and the element tree cannot disagree about identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusEntry {
    /// Stable control id, interned so a replayed stop
    /// registers by sharing its allocation instead of
    /// cloning the string into the registry each frame.
    pub id: std::rc::Rc<str>,
    /// Accessible name, interned the same way, kept here
    /// so a nameless stop is caught at registration, not
    /// by a screen reader.
    pub label: std::rc::Rc<str>,
    /// Region the control belongs to.
    pub group: FocusGroup,
    /// Order within the group. Lower tabs first; ties keep
    /// registration order.
    pub order: i32,
    /// Disabled stops are skipped, not removed, so re-enabling
    /// restores the exact place in the order.
    pub enabled: bool,
    /// Hidden stops (collapsed section, closed drawer) are
    /// skipped the same way.
    pub visible: bool,
}

impl FocusEntry {
    /// An enabled, visible stop.
    #[must_use]
    pub fn new(
        id: impl Into<std::rc::Rc<str>>,
        label: impl Into<std::rc::Rc<str>>,
        group: FocusGroup,
        order: i32,
    ) -> Self {
        Self { id: id.into(), label: label.into(), group, order, enabled: true, visible: true }
    }

    /// Whether Tab can land here right now.
    #[must_use]
    pub const fn is_reachable(&self) -> bool {
        self.enabled && self.visible
    }
}

/// Why a registration was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FocusError {
    /// Empty or whitespace id.
    EmptyId,
    /// Empty accessible name.
    EmptyLabel,
}

/// The registry maps' hasher: a stop id
/// folds by one rotate, xor and multiply per
/// eight byte chunk instead of the standard
/// hasher's keyed rounds over the same few
/// bytes, so the crossing building the
/// standing map, the first settle building
/// the reachable map and every register,
/// flip and compaction reseat behind them pay
/// arithmetic alone per id, a murmur final mix
/// standing behind the fold so sequential ids
/// sharing one prefix scatter over the map
/// buckets instead of gathering where their
/// last digits left the fold's low bits.
/// Equality never rests on the hash alone, and
/// the ids name stops the shell itself
/// registered, so a
/// crafted collision slows one registry,
/// never another account.
#[derive(Debug, Default)]
pub(crate) struct IdHasher(u64);

impl std::hash::Hasher for IdHasher {
    fn finish(&self) -> u64 {
        // The murmur final mix: every output bit
        // answers on every folded bit, so a
        // sequential id pattern sharing its
        // prefix alone no longer names a narrow
        // run of buckets whole.
        let mut hash = self.0;
        hash ^= hash >> 33;
        hash = hash.wrapping_mul(0xff51_afd7_ed55_8ccd);
        hash ^= hash >> 33;
        hash = hash.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        hash ^ (hash >> 33)
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for chunk in &mut chunks {
            let value = u64::from_le_bytes(chunk.try_into().expect("eight byte chunk"));
            self.0 = (self.0 ^ value)
                .rotate_left(5)
                .wrapping_mul(0x9e37_79b1_85eb_ca87);
        }
        let tail = chunks.remainder();
        if !tail.is_empty() {
            let mut padded = [0u8; 8];
            padded[..tail.len()].copy_from_slice(tail);
            let value = u64::from_le_bytes(padded) ^ (tail.len() as u64) << 56;
            self.0 = (self.0 ^ value)
                .rotate_left(5)
                .wrapping_mul(0x9e37_79b1_85eb_ca87);
        }
    }

    fn write_u8(&mut self, value: u8) {
        self.0 = (self.0 ^ u64::from(value))
            .rotate_left(5)
            .wrapping_mul(0x9e37_79b1_85eb_ca87);
    }

    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0 ^ value)
            .rotate_left(5)
            .wrapping_mul(0x9e37_79b1_85eb_ca87);
    }
}

/// One registry map by stop id, hashing by
/// the chunk fold above.
type IdMap =
    std::collections::HashMap<std::rc::Rc<str>, usize, std::hash::BuildHasherDefault<IdHasher>>;

/// The window's Tab order as data. Surfaces register their stops
/// each frame (registration replaces by id, so re-registering is
/// the update path), and the shell asks for the next or previous
/// stop instead of letting traversal fall out of element order.
/// Pure and window-free: the caller maps the returned id to its
/// focus handle and calls `window.focus`.
#[derive(Debug, Clone, Default)]
pub struct FocusRegistry {
    entries: Vec<FocusEntry>,
    /// Every standing stop's seat by its id,
    /// reachable or not, standing only once the
    /// registry holds enough stops for a lookup
    /// to pay for the map: below the threshold a
    /// register, a reach flip and a standing id
    /// answer by binary search over the sorted
    /// seats standing beside the entries,
    /// hashing and allocating nothing and
    /// cloning no map with the
    /// registry, and the registration that
    /// crosses the threshold builds the map over
    /// the entries standing whole. A compaction
    /// leaving few stops drops the map again
    /// behind a lower line, so a registry
    /// hovering at the threshold rebuilds
    /// nothing per crossing, and one leaving
    /// many stops shrinks a map grown far past
    /// them. Past the threshold the map answers
    /// settled or not, a standing id building
    /// no settle for its answer.
    standing: Option<IdMap>,
    /// The settlement index over the standing
    /// entries, built on the first settle that asks
    /// for it and kept standing through every
    /// mutation behind it, each mutation settling
    /// its own seat into the index instead of
    /// dropping it whole, so the resolve, the dead
    /// ring, a pick click and the Tab step behind
    /// one registry frame answer off the one index
    /// instead of each reading every reachable
    /// entry to the standing end.
    settlement: std::cell::RefCell<Option<FocusSettlement>>,
    /// The entry seats in id order while no
    /// standing map stands, one byte a seat on
    /// the registry itself: a lookup below the
    /// threshold binary-searches these seats
    /// instead of walking the entries linear at
    /// worst, a fresh registration inserts its
    /// one seat byte at the place that search
    /// named, and a compaction leaving no map
    /// standing rebuilds the row over the stops
    /// left. While the map stands the row is
    /// stale and unread, the map answering whole.
    sorted_seats: [u8; STANDING_MAP_MIN],
}

/// The settlement index over one standing registry:
/// the trap the reachable stops settle, their Tab
/// walk in order scoped to that trap and unscoped
/// beside it, each reachable stop by its id, and
/// the first settings stop, so a named home, a
/// ring's liveness and a Tab successor answer by
/// lookup and binary search instead of a pass over
/// the entries. The first settle over a registry
/// builds it in one pass with the walk sorted
/// once; a mutation behind that settle keeps it
/// standing, settling only the seat it moved: a
/// label-only replace, an unreachable stop and a
/// flip that moves no reachable stop touch no walk
/// at all, a reachable stop landing or leaving
/// inserts or removes its one seat, and a removal
/// that compacts the entries remaps the standing
/// seats instead of rebuilding the index whole.
#[derive(Debug, Clone)]
pub(crate) struct FocusSettlement {
    /// The trapping group, while one stands.
    pub(crate) trap: Option<FocusGroup>,
    /// Reachable entry seats in Tab order, scoped
    /// to the trap while one stands.
    pub(crate) walk: Vec<usize>,
    /// Reachable entry seats in Tab order before
    /// the trap scopes them, so a trap landing or
    /// leaving rescopes from the standing walk
    /// instead of sorting the entries again.
    walk_all: Vec<usize>,
    /// Each reachable stop's seat by its id.
    pub(crate) by_id: IdMap,
    /// The first reachable settings stop's seat.
    pub(crate) settings_first: Option<usize>,
    /// Reachable stops standing in each trapping
    /// group, dialog, account switcher and menu in
    /// that order, so the trap a mutation settles
    /// answers from the counts instead of a pass
    /// over the entries.
    trap_counts: [usize; 3],
}

/// The Tab key one seat stands at: group, order
/// and registration seat, the walk's sort whole.
fn tab_key(entry: &FocusEntry, seat: usize) -> (FocusGroup, i32, usize) {
    (entry.group, entry.order, seat)
}

impl FocusSettlement {
    /// Whether the seat stands in the Tab walk:
    /// reachable, and inside the trap while one
    /// stands.
    pub(crate) fn in_walk(&self, registry: &FocusRegistry, seat: usize) -> bool {
        self.trap.is_none_or(|group| registry.entries[seat].group == group)
    }

    /// The trap the standing counts settle: a
    /// dialog first, then the account switcher,
    /// then a menu.
    fn trap_for(counts: [usize; 3]) -> Option<FocusGroup> {
        if counts[0] > 0 {
            Some(FocusGroup::Dialog)
        } else if counts[1] > 0 {
            Some(FocusGroup::AccountSwitcher)
        } else if counts[2] > 0 {
            Some(FocusGroup::Menu)
        } else {
            None
        }
    }

    /// The counts seat one group stands at, while
    /// it traps at all.
    fn trap_seat(group: FocusGroup) -> Option<usize> {
        match group {
            FocusGroup::Dialog => Some(0),
            FocusGroup::AccountSwitcher => Some(1),
            FocusGroup::Menu => Some(2),
            _ => None,
        }
    }

    /// The scoped walk rebuilt from the unscoped
    /// walk standing, the trap move's one pass.
    fn rescope(&mut self, entries: &[FocusEntry]) {
        self.walk = match self.trap {
            None => self.walk_all.clone(),
            Some(group) => self
                .walk_all
                .iter()
                .copied()
                .filter(|&seat| entries[seat].group == group)
                .collect(),
        };
    }

    /// Whether the counts moved the trap, the
    /// scoped walk rescoped behind the move whole.
    fn refresh_trap(&mut self, entries: &[FocusEntry]) -> bool {
        let trap = Self::trap_for(self.trap_counts);
        if trap == self.trap {
            return false;
        }
        self.trap = trap;
        self.rescope(entries);
        true
    }

    /// The first settings seat the unscoped walk
    /// names, read at its group segment: the walk
    /// sorts by group first, so the segment's head
    /// is the least settings stop whole.
    fn settings_head(&self, entries: &[FocusEntry]) -> Option<usize> {
        let at = self
            .walk_all
            .partition_point(|&seat| entries[seat].group < FocusGroup::Settings);
        self.walk_all
            .get(at)
            .copied()
            .filter(|&seat| entries[seat].group == FocusGroup::Settings)
    }

    /// One reachable seat settled into the index:
    /// its id, its trap count and its walk seats
    /// insert where its Tab key stands, the rest
    /// of the walk standing whole around it.
    fn insert_reachable(&mut self, entries: &[FocusEntry], seat: usize) {
        let entry = &entries[seat];
        self.by_id.insert(entry.id.clone(), seat);
        if let Some(count) = Self::trap_seat(entry.group) {
            self.trap_counts[count] += 1;
        }
        let key = tab_key(entry, seat);
        let at = self
            .walk_all
            .binary_search_by(|&standing| tab_key(&entries[standing], standing).cmp(&key))
            .unwrap_or_else(|at| at);
        self.walk_all.insert(at, seat);
        if !self.refresh_trap(entries) && self.trap.is_none_or(|group| group == entry.group) {
            let at = self
                .walk
                .binary_search_by(|&standing| tab_key(&entries[standing], standing).cmp(&key))
                .unwrap_or_else(|at| at);
            self.walk.insert(at, seat);
        }
        if entry.group == FocusGroup::Settings
            && self
                .settings_first
                .is_none_or(|standing| key < tab_key(&entries[standing], standing))
        {
            self.settings_first = Some(seat);
        }
    }

    /// One reachable seat settled out of the index,
    /// its group, order and id read before the
    /// mutation moves them: the walk seats behind
    /// it close over its place and the rest of the
    /// index stands whole.
    fn remove_reachable(
        &mut self,
        entries: &[FocusEntry],
        seat: usize,
        group: FocusGroup,
        order: i32,
        id: &str,
    ) {
        self.by_id.remove(id);
        if let Some(count) = Self::trap_seat(group) {
            self.trap_counts[count] = self.trap_counts[count].saturating_sub(1);
        }
        let key = (group, order, seat);
        if let Ok(at) = self
            .walk_all
            .binary_search_by(|&standing| tab_key(&entries[standing], standing).cmp(&key))
        {
            self.walk_all.remove(at);
        }
        if !self.refresh_trap(entries) && self.trap.is_none_or(|trap| trap == group) {
            if let Ok(at) = self
                .walk
                .binary_search_by(|&standing| tab_key(&entries[standing], standing).cmp(&key))
            {
                self.walk.remove(at);
            }
        }
        if self.settings_first == Some(seat) {
            self.settings_first = self.settings_head(entries);
        }
    }
}

/// The stops a registry must hold before the
/// standing map stands: below it the sorted
/// seats answer a register, a reach flip and
/// a standing id by binary search, cheaper
/// than a hash, an allocation and a map
/// cloned with the registry.
const STANDING_MAP_MIN: usize = 32;

/// The stops a compaction must leave standing
/// for the standing map to stay: below it the
/// map drops and the sorted seats answer
/// again, the line standing under the build
/// threshold so a registry crossing back and
/// forth rebuilds nothing per crossing.
const STANDING_MAP_DROP: usize = 16;

/// Reachable stops in Tab order, borrowed
/// off the settlement walk in place: the
/// iterator holds the settlement borrow
/// beside the entries and answers each seat
/// as it walks, building no ordered buffer
/// and sorting nothing.
pub struct OrderedIter<'a> {
    entries: &'a [FocusEntry],
    settlement: std::cell::Ref<'a, FocusSettlement>,
    at: usize,
}

impl<'a> Iterator for OrderedIter<'a> {
    type Item = &'a FocusEntry;

    fn next(&mut self) -> Option<&'a FocusEntry> {
        let seat = *self.settlement.walk.get(self.at)?;
        self.at += 1;
        Some(&self.entries[seat])
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.settlement.walk.len() - self.at;
        (left, Some(left))
    }
}

impl ExactSizeIterator for OrderedIter<'_> {}

impl FocusRegistry {
    /// An empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The seat one id stands at, reachable or
    /// not: off the standing map by lookup once
    /// it stands, and by binary search over the
    /// sorted seats below its threshold, where
    /// the search hashes and allocates nothing
    /// and reads a logarithmic row of ids at
    /// worst instead of every entry standing.
    fn standing_seat(&self, id: &str) -> Option<usize> {
        self.seat_lookup(id).ok()
    }

    /// The standing seat, or the sorted place a
    /// fresh seat inserts at below the threshold:
    /// the one search a registration pays either
    /// way, so a fresh stop below the threshold
    /// proves its absence and names its sorted
    /// place in the same logarithmic row. Past
    /// the threshold the map answers and the
    /// error place stands unused.
    fn seat_lookup(&self, id: &str) -> Result<usize, usize> {
        match &self.standing {
            Some(standing) => standing.get(id).copied().ok_or(usize::MAX),
            None => self.sorted_seats[..self.entries.len()]
                .binary_search_by(|&seat| (*self.entries[seat as usize].id).cmp(id))
                .map(|at| self.sorted_seats[at] as usize),
        }
    }

    /// The sorted seats rebuilt over the entries
    /// standing, behind a compaction that left
    /// no map standing: the seats fill in
    /// registration order and sort by id in
    /// place, allocating and hashing nothing.
    fn rebuild_sorted_seats(&mut self) {
        let len = self.entries.len();
        debug_assert!(len <= STANDING_MAP_MIN);
        for (at, seat) in self.sorted_seats[..len].iter_mut().enumerate() {
            *seat = at as u8;
        }
        let Self { entries, sorted_seats, .. } = self;
        sorted_seats[..len]
            .sort_unstable_by(|&a, &b| (*entries[a as usize].id).cmp(&entries[b as usize].id));
    }

    /// Register or replace a stop. Replacing keeps the original
    /// registration slot, so tie-breaking stays stable across
    /// frames even as labels and enabled state change. The
    /// standing seat answers off the standing map by lookup
    /// once the registry holds enough stops for the map to
    /// stand, settled or not, and by binary search
    /// over the sorted seats below that line, hashing and
    /// allocating nothing there; the reach flips below
    /// answer the same way.
    pub fn register(&mut self, entry: FocusEntry) -> Result<(), FocusError> {
        if entry.id.trim().is_empty() {
            return Err(FocusError::EmptyId);
        }
        if entry.label.trim().is_empty() {
            return Err(FocusError::EmptyLabel);
        }
        match self.seat_lookup(&entry.id) {
            Ok(seat) => {
                // The settlement keeps standing through
                // the replace: only a reachable stop
                // moving its group, order or reach
                // settles its seat out and back in,
                // while a label-only replace and an
                // unreachable stop standing unreachable
                // touch no walk at all.
                let standing = &self.entries[seat];
                let entry_reachable = entry.is_reachable();
                let moved = standing.is_reachable() != entry_reachable
                    || (entry_reachable
                        && (standing.group != entry.group || standing.order != entry.order));
                if moved && standing.is_reachable() {
                    let (group, order, id) =
                        (standing.group, standing.order, standing.id.clone());
                    if let Some(settlement) = self.settlement.get_mut().as_mut() {
                        settlement.remove_reachable(&self.entries, seat, group, order, &id);
                    }
                }
                let slot = &mut self.entries[seat];
                // The standing id allocation stays, and a
                // label that stands unchanged keeps its
                // allocation too, so a replay registers
                // against the interned pair the registry
                // already holds instead of swapping in a
                // fresh copy of the same words.
                if slot.label != entry.label {
                    slot.label = entry.label;
                }
                slot.group = entry.group;
                slot.order = entry.order;
                slot.enabled = entry.enabled;
                slot.visible = entry.visible;
                if moved && entry_reachable {
                    if let Some(settlement) = self.settlement.get_mut().as_mut() {
                        settlement.insert_reachable(&self.entries, seat);
                    }
                }
            }
            Err(sorted_at) => {
                let seat = self.entries.len();
                let reachable = entry.is_reachable();
                self.entries.push(entry);
                if self.standing.is_none() && seat + 1 < STANDING_MAP_MIN {
                    // The fresh seat inserts into the
                    // sorted row at the place the
                    // search named, the bytes behind
                    // it shifting one place whole.
                    self.sorted_seats.copy_within(sorted_at..seat, sorted_at + 1);
                    self.sorted_seats[sorted_at] = seat as u8;
                }
                if let Some(standing) = &mut self.standing {
                    standing.insert(self.entries[seat].id.clone(), seat);
                } else if self.entries.len() >= STANDING_MAP_MIN {
                    self.standing = Some(
                        self.entries
                            .iter()
                            .enumerate()
                            .map(|(seat, entry)| (entry.id.clone(), seat))
                            .collect(),
                    );
                }
                if let Some(settlement) = self.settlement.get_mut().as_mut() {
                    if reachable {
                        settlement.insert_reachable(&self.entries, seat);
                    }
                }
            }
        }
        Ok(())
    }

    /// Drop a stop. Returns whether it was registered.
    /// The seat answers first, off the standing map
    /// or the sorted seats, so naming no standing
    /// stop walks nothing behind that answer and
    /// allocates no remap at any registry width,
    /// and a standing stop drops by its one seat
    /// with no keep walk over the entries ahead of
    /// the settlement pass behind it.
    pub fn unregister(&mut self, id: &str) -> bool {
        let Some(seat) = self.standing_seat(id) else {
            return false;
        };
        self.drop_seats(&[seat]);
        true
    }

    /// Drop every stop in a group: a drawer closing, a dialog
    /// dismissing. Returns how many were dropped. The
    /// group rule is the registry's own and cannot
    /// panic, so it compacts in the one fused pass
    /// with no keep answer walking the entries
    /// ahead of it.
    pub fn clear_group(&mut self, group: FocusGroup) -> usize {
        self.compact_known(|entry| entry.group != group)
    }

    /// Keep only the stops standing in one of
    /// `groups` or naming the id `prefix`: a debug
    /// layer scoping the walk to its own stops and
    /// the export doors beside them. The rule is
    /// the registry's own and cannot panic, so it
    /// compacts in the one fused pass with no keep
    /// answer walking the entries ahead of it,
    /// order and registration slots intact.
    pub fn retain_groups_or_prefix(&mut self, groups: &[FocusGroup], prefix: &str) {
        self.compact_known(|entry| {
            groups.contains(&entry.group) || entry.id.starts_with(prefix)
        });
    }

    /// Keep only the stops `keep` answers for, order and
    /// registration slots intact: a surface standing over
    /// the whole body scopes the walk to its own stops
    /// without rebuilding the registry around it.
    pub fn retain(&mut self, keep: impl Fn(&FocusEntry) -> bool) {
        self.compact(keep);
    }

    /// The entries compacted to the stops `keep`
    /// answers for, the settlement kept standing
    /// through it. `keep` answers whole first, over
    /// every entry in order, recording only the
    /// seats it drops, on the stack while few drop
    /// and in one buffer past them, before any
    /// entry, map, trap count or settings head
    /// moves, so a `keep` panicking mid-answer
    /// leaves the registry exactly as it stood and
    /// a caller may catch that panic and keep
    /// using it, and a compaction dropping nothing
    /// allocates nothing at any registry width
    /// where the whole remap paid its exact buffer
    /// past the stack. Behind that answer the
    /// dropped seats settle in one fused pass, the
    /// entries retaining while each shifted kept
    /// stop reseats in the maps and each leaving
    /// stop drops from them and the trap counts,
    /// and the walks filter and remap in place off
    /// the dropped seats with no hash. A trap move
    /// rescopes the scoped walk from the remapped
    /// unscoped walk into a fresh buffer beside
    /// them. The bound stands honest: the panic
    /// safety still costs the answer pass ahead of
    /// the fused pass for a caller naming its
    /// stops by its own predicate, where the
    /// registry's own group and prefix rules
    /// compact fused with no answer pass, the
    /// dropped seats past
    /// the stack paying their one buffer, and a
    /// walk seat reading its compacted place off
    /// the dropped seats by binary search where
    /// the remap answered in one read; the hashes
    /// left stand in the fused pass alone, a
    /// shifted kept stop into the standing map
    /// while it stands and, reachable, the
    /// reachable map, and a dropped stop out of
    /// both. Returns how many stops dropped.
    fn compact(&mut self, keep: impl Fn(&FocusEntry) -> bool) -> usize {
        // `keep` answers whole before anything
        // moves, recording the dropped seats alone,
        // so a panicking `keep` unwinds past a
        // registry standing exactly as it stood
        // and a keep dropping nothing allocates
        // nothing however wide the registry stands.
        let mut stack = [0usize; STANDING_MAP_MIN];
        let mut heap: Vec<usize> = Vec::new();
        let mut dropped = 0usize;
        for (old, entry) in self.entries.iter().enumerate() {
            if keep(entry) {
                continue;
            }
            if dropped < STANDING_MAP_MIN {
                stack[dropped] = old;
            } else {
                if heap.is_empty() {
                    heap.extend_from_slice(&stack);
                }
                heap.push(old);
            }
            dropped += 1;
        }
        if dropped == 0 {
            return 0;
        }
        let seats: &[usize] = if heap.is_empty() { &stack[..dropped] } else { &heap };
        self.drop_seats(seats);
        dropped
    }

    /// The entries compacted to a rule the
    /// registry itself names, a group or a group
    /// row beside an id prefix: the rule cannot
    /// panic, so no keep answer walks the entries
    /// ahead of the settlement and the one fused
    /// pass retains the entries while the maps,
    /// trap counts and settings head settle beside
    /// each entry it reads, recording the dropped
    /// seats on the stack while few drop and in
    /// one buffer past them for the walks behind
    /// it. A rule dropping nothing allocates
    /// nothing and leaves every index standing.
    /// Returns how many stops dropped.
    fn compact_known(&mut self, keep: impl Fn(&FocusEntry) -> bool) -> usize {
        let mut stack = [0usize; STANDING_MAP_MIN];
        let mut heap: Vec<usize> = Vec::new();
        let mut dropped = 0usize;
        let settings_dropped = self.retain_entries(|seat_old, entry| {
            if keep(entry) {
                return false;
            }
            if dropped < STANDING_MAP_MIN {
                stack[dropped] = seat_old;
            } else {
                if heap.is_empty() {
                    heap.extend_from_slice(&stack);
                }
                heap.push(seat_old);
            }
            dropped += 1;
            true
        });
        if dropped == 0 {
            return 0;
        }
        let seats: &[usize] = if heap.is_empty() { &stack[..dropped] } else { &heap };
        self.finish_drops(seats, settings_dropped);
        dropped
    }

    /// The dropped seats settled out of the
    /// registry whole, ascending and standing:
    /// one fused pass retains the entries while
    /// the maps, trap counts and settings head
    /// settle beside each entry it reads, then
    /// the walks filter and remap in place off
    /// the dropped seats, neither hashing.
    fn drop_seats(&mut self, dropped: &[usize]) {
        let mut at = 0usize;
        let settings_dropped = self.retain_entries(|seat_old, _entry| {
            let drop = dropped.get(at) == Some(&seat_old);
            if drop {
                at += 1;
            }
            drop
        });
        self.finish_drops(dropped, settings_dropped);
    }

    /// The entries retained against the drops
    /// `is_dropped` names in registration order,
    /// the maps, trap counts and settings head
    /// settling beside each entry the one pass
    /// reads: a stop ahead of the first drop
    /// keeping its seat with no map write, a
    /// shifted kept stop reseating in each map
    /// naming it and a dropped stop leaving both
    /// and the trap counts. Answers whether the
    /// settings head dropped, for the finish
    /// behind it. The caller names the drops
    /// panic-free, by seats already answered or
    /// by a rule of the registry's own, so the
    /// pass never unwinds part-settled.
    fn retain_entries(&mut self, mut is_dropped: impl FnMut(usize, &FocusEntry) -> bool) -> bool {
        let mut settings_dropped = false;
        let Self { entries, standing, settlement, .. } = self;
        let settlement = settlement.get_mut();
        let mut old = 0usize;
        let mut dropped = 0usize;
        entries.retain(|entry| {
            let seat_old = old;
            old += 1;
            if is_dropped(seat_old, entry) {
                dropped += 1;
                if let Some(standing) = standing.as_mut() {
                    standing.remove(&*entry.id);
                }
                if let Some(settlement) = settlement.as_mut() {
                    if entry.is_reachable() {
                        settlement.by_id.remove(&*entry.id);
                        if let Some(count) = FocusSettlement::trap_seat(entry.group) {
                            settlement.trap_counts[count] =
                                settlement.trap_counts[count].saturating_sub(1);
                        }
                    }
                    if settlement.settings_first == Some(seat_old) {
                        settlement.settings_first = None;
                        settings_dropped = true;
                    }
                }
                return false;
            }
            if dropped > 0 {
                let seat = seat_old - dropped;
                if let Some(standing) = standing.as_mut() {
                    if let Some(standing_seat) = standing.get_mut(&*entry.id) {
                        *standing_seat = seat;
                    }
                }
                if let Some(settlement) = settlement.as_mut() {
                    if entry.is_reachable() {
                        if let Some(reachable_seat) = settlement.by_id.get_mut(&*entry.id) {
                            *reachable_seat = seat;
                        }
                    }
                    if settlement.settings_first == Some(seat_old) {
                        settlement.settings_first = Some(seat);
                    }
                }
            }
            true
        });
        settings_dropped
    }

    /// The walks, trap, settings head and
    /// standing index settled behind the fused
    /// pass off the dropped seats whole: the
    /// walks filter and remap in place, a dropped
    /// seat leaving the walk and a kept seat
    /// answering its place behind the drops ahead
    /// of it by binary search, neither hashing; a
    /// trap move rescopes the scoped walk from
    /// the remapped unscoped walk into a fresh
    /// buffer beside them; and the standing map
    /// follows the stops left, dropped whole
    /// below its lower line where the sorted
    /// seats rebuild over the stops left and
    /// answer again, and shrunk where it grew far
    /// past the stops standing in it.
    fn finish_drops(&mut self, dropped: &[usize], settings_dropped: bool) {
        let next = self.entries.len();
        // Below the threshold the sorted row
        // stood whole ahead of the compaction,
        // so it remaps in place off the dropped
        // seats, a kept seat answering its place
        // behind the drops ahead of it, instead
        // of sorting the stops left by id again.
        // While the map stood the row stands
        // stale, and the rebuild behind the map
        // dropping below its line answers there.
        let sorted_remapped = if self.standing.is_none() {
            let old_len = next + dropped.len();
            let mut write = 0usize;
            for read in 0..old_len {
                let seat = self.sorted_seats[read] as usize;
                let behind = dropped.partition_point(|&drop| drop < seat);
                if dropped.get(behind) == Some(&seat) {
                    continue;
                }
                self.sorted_seats[write] = (seat - behind) as u8;
                write += 1;
            }
            debug_assert_eq!(write, next);
            true
        } else {
            false
        };
        // The walks filter and remap in place off
        // the dropped seats, hashing nothing; a
        // trap move rescopes the scoped walk from
        // the remapped unscoped walk behind them.
        let trap_moves = self.settlement.get_mut().as_ref().is_some_and(|settlement| {
            FocusSettlement::trap_for(settlement.trap_counts) != settlement.trap
        });
        if let Some(settlement) = self.settlement.get_mut().as_mut() {
            let FocusSettlement { walk, walk_all, .. } = settlement;
            let remap_walk = |seats: &mut Vec<usize>| {
                seats.retain_mut(|seat| {
                    let behind = dropped.partition_point(|&drop| drop < *seat);
                    if dropped.get(behind) == Some(&*seat) {
                        return false;
                    }
                    *seat -= behind;
                    true
                });
            };
            remap_walk(walk_all);
            if !trap_moves {
                remap_walk(walk);
            }
        }
        if let Some(settlement) = self.settlement.get_mut().as_mut() {
            if trap_moves {
                settlement.refresh_trap(&self.entries);
            }
            if settings_dropped || settlement.settings_first.is_none() {
                settlement.settings_first = settlement.settings_head(&self.entries);
            }
        }
        if next < STANDING_MAP_DROP {
            self.standing = None;
        } else if let Some(standing) = &mut self.standing {
            if standing.capacity() > next.saturating_mul(4) {
                standing.shrink_to_fit();
            }
        }
        if self.standing.is_none() && !sorted_remapped {
            self.rebuild_sorted_seats();
        }
    }

    /// Flip enabled state without disturbing order. Returns
    /// whether the id was registered.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> bool {
        self.set_reachable_leg(id, |entry| entry.enabled = enabled)
    }

    /// Flip visible state without disturbing order.
    pub fn set_visible(&mut self, id: &str, visible: bool) -> bool {
        self.set_reachable_leg(id, |entry| entry.visible = visible)
    }

    /// One reach leg flipped in place, the
    /// settlement kept standing through it: a flip
    /// that moves no reachable stop (the leg
    /// standing already, or the other leg holding
    /// the stop unreachable) touches no walk, and a
    /// flip that lands or lifts reach settles that
    /// one seat in or out.
    fn set_reachable_leg(&mut self, id: &str, flip: impl Fn(&mut FocusEntry)) -> bool {
        let Some(seat) = self.standing_seat(id) else {
            return false;
        };
        let was = self.entries[seat].is_reachable();
        flip(&mut self.entries[seat]);
        let now = self.entries[seat].is_reachable();
        if was != now {
            if let Some(settlement) = self.settlement.get_mut().as_mut() {
                if now {
                    settlement.insert_reachable(&self.entries, seat);
                } else {
                    let entry = &self.entries[seat];
                    let (group, order, id) = (entry.group, entry.order, entry.id.clone());
                    settlement.remove_reachable(&self.entries, seat, group, order, &id);
                }
            }
        }
        true
    }

    /// The group trapping traversal, when one stands: a
    /// modal dialog first, then the account switcher
    /// under it, then an open menu or popover under
    /// both. Any of them makes the rest of the window
    /// inert for Tab while it stands open. A caller
    /// naming several homes against one standing
    /// registry reads the trap once here and hands it
    /// to each [`FocusRegistry::ordered_find_with_trap`],
    /// so no candidate rescans the entries for a trap
    /// the last candidate already settled.
    #[must_use]
    pub fn trap_group(&self) -> Option<FocusGroup> {
        // The settlement counts answer the trap
        // whole: the first read over a registry
        // builds the index in its one pass, and a
        // mutation behind it keeps the counts
        // standing instead of rescanning the entries
        // for a trap the last settle already named.
        self.settlement().trap
    }

    /// The standing entry's interned id for `id`, when
    /// the registry holds one, reachable or not: a
    /// caller naming a home the last frame registered
    /// (the emptied tray parking on the composer)
    /// shares that allocation instead of allocating a
    /// fresh copy of the literal.
    #[must_use]
    pub fn standing_id(&self, id: &str) -> Option<std::rc::Rc<str>> {
        // The standing seat answers by lookup
        // once the map stands and by the sorted
        // seats below its threshold, reachable or
        // not and settled or not either way, and
        // the entry the seat names shares its
        // allocation whole, no settle built for it.
        let seat = self.standing_seat(id)?;
        Some(self.entries[seat].id.clone())
    }

    /// Whether a reachable stop stands registered under
    /// this id, trap or no trap: a captured focus return
    /// naming a stop behind a modal viewer is live even
    /// though Tab cannot walk to it until the modal
    /// closes, so liveness reads every entry while
    /// traversal reads `ordered`.
    #[must_use]
    pub fn contains_reachable(&self, id: &str) -> bool {
        // Liveness is the settlement reachable map
        // whole: a stop behind a trap stands in it,
        // an unreachable or absent stop does not.
        self.settlement().by_id.contains_key(id)
    }

    /// Reachable stops in Tab order: group, then order, then
    /// registration. When a trapping group has reachable
    /// stops only its stops are returned, because a modal
    /// makes the rest of the window inert.
    #[must_use]
    pub fn ordered(&self) -> Vec<&FocusEntry> {
        self.ordered_iter().collect()
    }

    /// Reachable stops in Tab order, borrowed
    /// in place off the settlement walk: a
    /// caller reading the walk whole builds no
    /// ordered buffer and sorts nothing, the
    /// walk standing sorted and scoped already.
    pub fn ordered_iter(&self) -> OrderedIter<'_> {
        OrderedIter {
            entries: &self.entries,
            settlement: self.settlement(),
            at: 0,
        }
    }

    /// The first stop in Tab order answering `pred`,
    /// the stop `ordered` would hand its first match:
    /// reachable, inside the trapping group while one
    /// stands, and least by group, order and
    /// registration. The settlement walk reads in
    /// Tab order in place, so a caller naming one
    /// home or pick builds no ordered buffer and
    /// sorts nothing; the find stops at its match.
    #[must_use]
    pub fn ordered_find(&self, pred: impl Fn(&FocusEntry) -> bool) -> Option<&FocusEntry> {
        self.ordered_find_with_trap(self.trap_group(), pred)
    }

    /// The first stop in Tab order answering `pred`
    /// inside a trap the caller already read from this
    /// registry with [`FocusRegistry::trap_group`]:
    /// the [`FocusRegistry::ordered_find`] answer with
    /// the trap already read, so a caller trying
    /// several homes in turn pays the find walk alone
    /// per candidate. The trap must name this
    /// registry as it stands; a trap read before a
    /// registration moved scopes the find to the
    /// registry that was, not the one that stands.
    #[must_use]
    pub fn ordered_find_with_trap(
        &self,
        trap: Option<FocusGroup>,
        pred: impl Fn(&FocusEntry) -> bool,
    ) -> Option<&FocusEntry> {
        // The settlement walk answers in Tab order:
        // the scoped walk while the caller's trap
        // stands as settled, the unscoped walk
        // filtered to the caller's trap behind a
        // trap read the registry has since moved
        // past, either way stopping at the match.
        let settlement = self.settlement();
        let seats = if trap == settlement.trap {
            &settlement.walk
        } else {
            &settlement.walk_all
        };
        seats
            .iter()
            .map(|&seat| &self.entries[seat])
            .find(|entry| trap.is_none_or(|group| entry.group == group) && pred(entry))
    }

    /// Ids in Tab order, the shape tests and debug dumps want.
    #[must_use]
    pub fn ordered_ids(&self) -> Vec<&str> {
        // The walk seats answer direct: no
        // ordered entry buffer stands between
        // the walk and the ids it names.
        let settlement = self.settlement();
        settlement
            .walk
            .iter()
            .map(|&seat| &*self.entries[seat].id)
            .collect()
    }

    /// Every registered stop in registration order, trap
    /// or no trap, borrowed whole: a rebuild reusing the
    /// standing allocations reads them here instead of
    /// cloning each id into an ordered list, and only the
    /// stop a resolve lands on ever clones its refcount.
    #[must_use]
    pub fn entries(&self) -> &[FocusEntry] {
        &self.entries
    }

    /// The settlement index over the standing
    /// entries, built on the first settle that asks
    /// and kept standing through every mutation
    /// behind it: the trap, the Tab walk scoped to
    /// it, each reachable and standing stop by id
    /// and the first settings stop answer the
    /// resolve, the dead ring, a pick click, the
    /// trap, ordered, first, last, liveness and
    /// standing-id reads and the Tab step behind
    /// one frame without each reading every
    /// reachable entry to the standing end.
    pub(crate) fn settlement(&self) -> std::cell::Ref<'_, FocusSettlement> {
        if self.settlement.borrow().is_none() {
            let mut by_id = IdMap::with_capacity_and_hasher(
                self.entries.len(),
                std::hash::BuildHasherDefault::default(),
            );
            let mut trap_counts = [0usize; 3];
            let mut walk_all: Vec<usize> = Vec::with_capacity(self.entries.len());
            for (index, entry) in self.entries.iter().enumerate() {
                if !entry.is_reachable() {
                    continue;
                }
                if let Some(count) = FocusSettlement::trap_seat(entry.group) {
                    trap_counts[count] += 1;
                }
                by_id.insert(entry.id.clone(), index);
                walk_all.push(index);
            }
            walk_all.sort_by_key(|&index| tab_key(&self.entries[index], index));
            let trap = FocusSettlement::trap_for(trap_counts);
            let mut settlement = FocusSettlement {
                trap,
                walk: Vec::new(),
                walk_all,
                by_id,
                settings_first: None,
                trap_counts,
            };
            settlement.settings_first = settlement.settings_head(&self.entries);
            settlement.rescope(&self.entries);
            *self.settlement.borrow_mut() = Some(settlement);
        }
        std::cell::Ref::map(self.settlement.borrow(), |standing| {
            standing.as_ref().expect("the settlement stands built")
        })
    }

    /// First reachable stop, where focus lands when a surface
    /// opens: the settlement walk's head whole, no
    /// ordered buffer built and nothing sorted.
    #[must_use]
    pub fn first(&self) -> Option<&FocusEntry> {
        let settlement = self.settlement();
        settlement.walk.first().map(|&seat| &self.entries[seat])
    }

    /// Last reachable stop, the settlement walk's
    /// tail read the same way.
    #[must_use]
    pub fn last(&self) -> Option<&FocusEntry> {
        let settlement = self.settlement();
        settlement.walk.last().map(|&seat| &self.entries[seat])
    }

    /// The stop after `current`, wrapping at the end. An unknown
    /// or unreachable `current` (focus was on a control that just
    /// closed) resolves to the first stop, never to nothing,
    /// while any stop exists. The trap, the seat, the
    /// wrap target and the successor settle off the
    /// settlement index, by Tab key, group, order and
    /// registration: the first settle over the
    /// registry builds the index in one pass, and the
    /// Tab step behind it binary-searches the walk,
    /// so pre-seat stops straddling the seat in Tab
    /// order answer in the one settlement with no
    /// second borrowed pass behind the seat.
    #[must_use]
    pub fn next(&self, current: Option<&str>) -> Option<&FocusEntry> {
        let settlement = self.settlement();
        let first = settlement.walk.first().map(|&index| &self.entries[index]);
        let Some(seat) = current.and_then(|id| settlement.by_id.get(id).copied()) else {
            return first;
        };
        if !settlement.in_walk(self, seat) {
            return first;
        }
        // The seat stands in the walk, so its Tab key
        // binary-searches the walk whole: pre-seat
        // stops straddling the seat in Tab order
        // answer from the sorted walk in the one
        // settlement, with no second borrowed pass
        // behind the seat.
        let entry = &self.entries[seat];
        let key = (entry.group, entry.order, seat);
        let at = settlement
            .walk
            .binary_search_by(|&index| {
                let standing = &self.entries[index];
                (standing.group, standing.order, index).cmp(&key)
            })
            .expect("the seat stands in its walk");
        settlement
            .walk
            .get(at + 1)
            .map(|&index| &self.entries[index])
            .or(first)
    }

    /// The stop before `current`, wrapping at the start. An
    /// unknown `current` resolves to the last stop, matching
    /// Shift+Tab entering a surface from below, read
    /// off the borrowed entries the [`Self::next`]
    /// way, mirrored.
    #[must_use]
    pub fn previous(&self, current: Option<&str>) -> Option<&FocusEntry> {
        let settlement = self.settlement();
        let last = settlement.walk.last().map(|&index| &self.entries[index]);
        let Some(seat) = current.and_then(|id| settlement.by_id.get(id).copied()) else {
            return last;
        };
        if !settlement.in_walk(self, seat) {
            return last;
        }
        let entry = &self.entries[seat];
        let key = (entry.group, entry.order, seat);
        let at = settlement
            .walk
            .binary_search_by(|&index| {
                let standing = &self.entries[index];
                (standing.group, standing.order, index).cmp(&key)
            })
            .expect("the seat stands in its walk");
        at.checked_sub(1)
            .and_then(|before| settlement.walk.get(before))
            .map(|&index| &self.entries[index])
            .or(last)
    }

    /// Whether a modal trap is currently in force.
    #[must_use]
    pub fn is_trapped(&self) -> bool {
        self.trap_group().is_some()
    }

    /// Registered stop count, reachable or not.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether nothing is registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

// ----------------------------------------------------------------
// WCAG contrast over the theme tokens
// ----------------------------------------------------------------

/// WCAG 2.x AA ratio for normal text.
pub const CONTRAST_AA_TEXT: f32 = 4.5;
/// WCAG 2.x AA ratio for large text (18 pt, or 14 pt bold).
pub const CONTRAST_AA_LARGE_TEXT: f32 = 3.0;
/// WCAG 2.x AAA ratio for normal text.
pub const CONTRAST_AAA_TEXT: f32 = 7.0;
/// WCAG 2.x AAA ratio for large text.
pub const CONTRAST_AAA_LARGE_TEXT: f32 = 4.5;
/// WCAG 2.x non-text ratio for control boundaries, focus
/// indicators, and meaningful graphics.
pub const CONTRAST_NON_TEXT: f32 = 3.0;

/// Relative luminance of a token color, WCAG 2.x definition:
/// linearize each sRGB channel, then weight. Alpha is ignored;
/// composite first with [`composite_over`] when it matters.
#[must_use]
pub fn relative_luminance(color: Color) -> f32 {
    let channel = |shift: u32| {
        let srgb = ((color.hex >> shift) & 0xff) as f32 / 255.0;
        if srgb <= 0.03928 {
            srgb / 12.92
        } else {
            ((srgb + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

/// A translucent color painted over an opaque ground, the
/// effective color a contrast check must judge: the selection
/// wash and the modal scrim are judged this way, not raw.
#[must_use]
pub fn composite_over(foreground: Color, background: Color) -> Color {
    if foreground.alpha == 255 {
        return Color::opaque(foreground.hex);
    }
    let alpha = f32::from(foreground.alpha) / 255.0;
    let channel = |shift: u32| {
        let fg = ((foreground.hex >> shift) & 0xff) as f32;
        let bg = ((background.hex >> shift) & 0xff) as f32;
        ((fg * alpha + bg * (1.0 - alpha)).round() as u32) << shift
    };
    Color::opaque(channel(16) | channel(8) | channel(0))
}

/// Contrast ratio between a foreground and the ground it sits
/// on, 1.0 (identical) to 21.0 (black on white). A translucent
/// foreground is composited over the ground first.
#[must_use]
pub fn contrast_ratio(foreground: Color, background: Color) -> f32 {
    let fg = relative_luminance(composite_over(foreground, background));
    let bg = relative_luminance(background);
    let (lighter, darker) = if fg >= bg { (fg, bg) } else { (bg, fg) };
    (lighter + 0.05) / (darker + 0.05)
}

/// The strongest WCAG level a ratio reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WcagLevel {
    /// Below AA even for large text.
    Fail,
    /// AA for large text and non-text only.
    AaLarge,
    /// AA for normal text.
    Aa,
    /// AAA for normal text.
    Aaa,
}

impl WcagLevel {
    /// Classify a ratio. `large_text` selects the large-text
    /// thresholds; non-text checks pass `true` because their
    /// floor is the same 3.0.
    #[must_use]
    pub fn of(ratio: f32, large_text: bool) -> Self {
        let (aa, aaa) = if large_text {
            (CONTRAST_AA_LARGE_TEXT, CONTRAST_AAA_LARGE_TEXT)
        } else {
            (CONTRAST_AA_TEXT, CONTRAST_AAA_TEXT)
        };
        if ratio >= aaa {
            Self::Aaa
        } else if ratio >= aa {
            Self::Aa
        } else if ratio >= CONTRAST_AA_LARGE_TEXT {
            Self::AaLarge
        } else {
            Self::Fail
        }
    }
}

/// What a contrast pair is judged as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContrastKind {
    /// Normal text: AA floor 4.5.
    Text,
    /// Large text: AA floor 3.0.
    LargeText,
    /// Focus ring, tick, meaningful icon: floor 3.0.
    NonText,
}

impl ContrastKind {
    /// The AA floor for this kind.
    #[must_use]
    pub const fn required(self) -> f32 {
        match self {
            Self::Text => CONTRAST_AA_TEXT,
            Self::LargeText => CONTRAST_AA_LARGE_TEXT,
            Self::NonText => CONTRAST_NON_TEXT,
        }
    }
}

/// One judged foreground-on-ground pair from the theme.
#[derive(Debug, Clone, PartialEq)]
pub struct ContrastFinding {
    /// Pair name, `foreground on ground` in token vocabulary.
    pub pair: &'static str,
    /// Measured ratio.
    pub ratio: f32,
    /// AA floor the pair is judged against.
    pub required: f32,
    /// Kind the pair was judged as.
    pub kind: ContrastKind,
}

impl ContrastFinding {
    /// Whether the pair clears its AA floor.
    #[must_use]
    pub fn passes(&self) -> bool {
        self.ratio >= self.required
    }

    /// Strongest level reached, for reporting headroom.
    #[must_use]
    pub fn level(&self) -> WcagLevel {
        WcagLevel::of(self.ratio, self.kind != ContrastKind::Text)
    }
}

/// Judge every text and indicator pairing the shell paints, in
/// either scheme. Decorative hairlines and borders are excluded
/// on purpose: they separate surfaces that already differ, carry
/// no information, and sit near 1.2:1 in the native tables by
/// design. Two listed pairings are known native failures, kept
/// in the audit so they stay visible instead of being edited
/// around: faint timestamp text on the outgoing bubble measures
/// about 3.0:1 dark and 4.2:1 light, and the destructive
/// context-menu text on its menu ground measures about 3.3:1
/// dark while clearing the floor in light, both below the 4.5
/// text floor where they fail. The test suite pins exactly
/// those failures per scheme, and [`high_contrast_theme`]
/// clears them. Every other pairing must clear AA; a token
/// edit that drops one fails the suite.
#[must_use]
pub fn audit_theme_contrast(theme: Theme) -> Vec<ContrastFinding> {
    let c = theme.colors;
    let pairs: [(&'static str, Color, Color, ContrastKind); 25] = [
        ("text_primary on bg_panel", c.text_primary, c.bg_panel, ContrastKind::Text),
        ("text_primary on bg_app", c.text_primary, c.bg_app, ContrastKind::Text),
        ("text_primary on bg_chat", c.text_primary, c.bg_chat, ContrastKind::Text),
        ("text_primary on bubble_in", c.text_primary, c.bubble_in, ContrastKind::Text),
        ("text_primary on bubble_out", c.text_primary, c.bubble_out, ContrastKind::Text),
        ("text_primary on popup", c.text_primary, c.popup, ContrastKind::Text),
        ("text_primary on context_menu", c.text_primary, c.context_menu, ContrastKind::Text),
        ("text_secondary on bg_panel", c.text_secondary, c.bg_panel, ContrastKind::Text),
        ("text_secondary on bg_chat", c.text_secondary, c.bg_chat, ContrastKind::Text),
        ("text_secondary on popup", c.text_secondary, c.popup, ContrastKind::Text),
        ("text_faint on bg_panel", c.text_faint, c.bg_panel, ContrastKind::Text),
        // Known native failure, see the audit doc comment.
        ("text_faint on bubble_out", c.text_faint, c.bubble_out, ContrastKind::Text),
        ("accent on bg_panel", c.accent, c.bg_panel, ContrastKind::Text),
        ("on_accent on accent", c.on_accent, c.accent, ContrastKind::Text),
        ("badge_text on badge_bg", c.badge_text, c.badge_bg, ContrastKind::Text),
        ("danger on popup", c.danger, c.popup, ContrastKind::Text),
        // Known native failure in dark, see the audit doc comment.
        (
            "context_menu_danger on context_menu",
            c.context_menu_danger,
            c.context_menu,
            ContrastKind::Text,
        ),
        ("danger on bg_panel", c.danger, c.bg_panel, ContrastKind::Text),
        ("on_danger on danger", c.on_danger, c.danger, ContrastKind::Text),
        ("system_text on system_chip", c.system_text, c.system_chip, ContrastKind::Text),
        (
            "notice_business_text on notice_business",
            c.notice_business_text,
            c.notice_business,
            ContrastKind::Text,
        ),
        (
            "notice_system_text on notice_system",
            c.notice_system_text,
            c.notice_system,
            ContrastKind::Text,
        ),
        ("focus_ring on bg_panel", c.focus_ring, c.bg_panel, ContrastKind::NonText),
        ("focus_ring on bg_app", c.focus_ring, c.bg_app, ContrastKind::NonText),
        ("tick_read on bubble_out", c.tick_read, c.bubble_out, ContrastKind::NonText),
    ];
    pairs
        .into_iter()
        .map(|(pair, fg, bg, kind)| ContrastFinding {
            pair,
            ratio: contrast_ratio(fg, bg),
            required: kind.required(),
            kind,
        })
        .collect()
}

/// The failing pairs of a theme audit, empty when the theme is
/// clean. The shape a settings or debug surface reports.
#[must_use]
pub fn contrast_failures(theme: Theme) -> Vec<ContrastFinding> {
    audit_theme_contrast(theme).into_iter().filter(|f| !f.passes()).collect()
}

// ----------------------------------------------------------------
// Touch targets
// ----------------------------------------------------------------

/// Smallest hit area a control may answer on, in logical
/// pixels, per dimension. The rail buttons and header avatar
/// already sit at 40; anything smaller grows its hit area to
/// this floor even when the painted glyph stays compact. WCAG
/// 2.5.8 AA asks 24 and 2.5.5 AAA asks 44; 40 is the floor the
/// native geometry already meets, so it is the floor enforced.
pub const TOUCH_TARGET_MIN: f32 = 40.0;

/// One control's painted size, audited against the floor.
#[derive(Debug, Clone, PartialEq)]
pub struct TouchTarget {
    /// Stable control id.
    pub id: String,
    /// Accessible name, so a finding reads as a control, not a
    /// rectangle.
    pub label: String,
    /// Painted width in logical pixels.
    pub width: f32,
    /// Painted height in logical pixels.
    pub height: f32,
}

impl TouchTarget {
    /// A target at a painted size.
    #[must_use]
    pub fn new(id: impl Into<String>, label: impl Into<String>, width: f32, height: f32) -> Self {
        Self { id: id.into(), label: label.into(), width, height }
    }

    /// Whether both dimensions clear the floor. Non-finite sizes
    /// never clear it.
    #[must_use]
    pub fn passes(&self) -> bool {
        self.width.is_finite()
            && self.height.is_finite()
            && self.width >= TOUCH_TARGET_MIN
            && self.height >= TOUCH_TARGET_MIN
    }

    /// The hit area to actually answer on: painted size grown to
    /// the floor per dimension. The glyph does not move; padding
    /// or an expanded hitbox absorbs the difference.
    #[must_use]
    pub fn hit_area(&self) -> (f32, f32) {
        (grow_to_floor(self.width), grow_to_floor(self.height))
    }

    /// Padding to add per side so the hit area reaches the
    /// floor, `(horizontal, vertical)`. Zero when already there.
    #[must_use]
    pub fn padding_to_floor(&self) -> (f32, f32) {
        let (w, h) = self.hit_area();
        ((w - sane(self.width)) / 2.0, (h - sane(self.height)) / 2.0)
    }
}

fn sane(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value.min(16_384.0)
    } else {
        0.0
    }
}

fn grow_to_floor(value: f32) -> f32 {
    sane(value).max(TOUCH_TARGET_MIN)
}

/// One undersized control from [`audit_touch_targets`].
#[derive(Debug, Clone, PartialEq)]
pub struct TouchTargetFinding {
    /// The offending target.
    pub target: TouchTarget,
    /// Hit area it must grow to.
    pub required_hit_area: (f32, f32),
}

/// Audit a surface's controls against the 40 floor. Returns
/// only the failures; an empty result is the pass condition a
/// surface test asserts.
#[must_use]
pub fn audit_touch_targets(targets: &[TouchTarget]) -> Vec<TouchTargetFinding> {
    targets
        .iter()
        .filter(|t| !t.passes())
        .map(|t| TouchTargetFinding { target: t.clone(), required_hit_area: t.hit_area() })
        .collect()
}

// ----------------------------------------------------------------
// Reduced motion and high contrast preferences
// ----------------------------------------------------------------

/// What the platform reports about the user's system settings.
/// `None` is unknown, not off: the platform layer fills these
/// when it learns them, and resolution treats unknown as no
/// opinion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OsHints {
    /// System reduced-motion setting.
    pub reduced_motion: Option<bool>,
    /// System high-contrast setting.
    pub high_contrast: Option<bool>,
}

/// The in-app accessibility settings. `None` follows the system;
/// an explicit choice always wins over the system hint, in both
/// directions, because a user who turned motion back on in-app
/// meant it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct A11yOverrides {
    /// In-app reduced-motion choice.
    pub reduced_motion: Option<bool>,
    /// In-app high-contrast choice.
    pub high_contrast: Option<bool>,
}

/// Resolved preferences the shell renders with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct A11yPrefs {
    /// Suppress non-essential animation: transitions jump to
    /// their end state, stagger collapses, looping motion stops.
    pub reduced_motion: bool,
    /// Strengthen text, borders, and the focus ring past the
    /// native tables via [`high_contrast_theme`].
    pub high_contrast: bool,
}

impl A11yPrefs {
    /// Resolve overrides over system hints over defaults (off).
    #[must_use]
    pub const fn resolve(overrides: A11yOverrides, os: OsHints) -> Self {
        Self {
            reduced_motion: pick(overrides.reduced_motion, os.reduced_motion),
            high_contrast: pick(overrides.high_contrast, os.high_contrast),
        }
    }

    /// Duration an animation actually runs for. Reduced motion
    /// is zero, not merely faster: a shortened slide is still a
    /// slide. Essential motion (a progress indicator) does not
    /// go through here.
    #[must_use]
    pub fn motion_duration(&self, base: Duration) -> Duration {
        if self.reduced_motion {
            Duration::ZERO
        } else {
            base
        }
    }

    /// Delay before item `index` of a staggered entrance.
    /// Reduced motion removes the stagger entirely.
    #[must_use]
    pub fn stagger_delay(&self, index: usize, step: Duration) -> Duration {
        if self.reduced_motion {
            Duration::ZERO
        } else {
            step.saturating_mul(u32::try_from(index).unwrap_or(u32::MAX))
        }
    }

    /// Whether a decorative or looping animation may run at all.
    #[must_use]
    pub const fn allows_decorative_motion(&self) -> bool {
        !self.reduced_motion
    }

    /// The theme to paint with: the native table, or its
    /// high-contrast strengthening when requested.
    #[must_use]
    pub fn theme(&self, theme: Theme) -> Theme {
        if self.high_contrast {
            high_contrast_theme(theme)
        } else {
            theme
        }
    }

    /// Focus ring geometry. High contrast thickens the ring;
    /// the color already clears the non-text floor in both
    /// schemes and the strengthening keeps it that way.
    #[must_use]
    pub fn focus_ring(&self, theme: Theme) -> FocusRingSpec {
        FocusRingSpec {
            width: if self.high_contrast { 3.0 } else { 2.0 },
            color: self.theme(theme).colors.focus_ring,
            offset: 2.0,
        }
    }
}

/// The effective Advanced switch values the shell
/// paints: animations on unless the explicit choice or
/// the system reduced-motion setting says otherwise,
/// increase contrast off unless the explicit choice or
/// the system high-contrast setting asks for it. The
/// choices are the persisted overrides; `None` follows
/// the system, and an explicit choice always wins.
#[must_use]
pub const fn effective_switches(
    animations_choice: Option<bool>,
    high_contrast_choice: Option<bool>,
    os: OsHints,
) -> (bool, bool) {
    let prefs = A11yPrefs::resolve(
        A11yOverrides {
            reduced_motion: match animations_choice {
                Some(on) => Some(!on),
                None => None,
            },
            high_contrast: high_contrast_choice,
        },
        os,
    );
    (!prefs.reduced_motion, prefs.high_contrast)
}

const fn pick(override_value: Option<bool>, os_value: Option<bool>) -> bool {
    match override_value {
        Some(value) => value,
        None => match os_value {
            Some(value) => value,
            None => false,
        },
    }
}

/// Focus indicator geometry for a control.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FocusRingSpec {
    /// Ring thickness in logical pixels.
    pub width: f32,
    /// Ring color from the (possibly strengthened) theme.
    pub color: Color,
    /// Gap between control edge and ring.
    pub offset: f32,
}

/// The high-contrast strengthening of a native theme: secondary
/// and faint text and the destructive context-menu ink step
/// toward primary, borders and hairlines
/// become visible structure instead of decoration, the selection
/// wash deepens, and the focus ring steps toward primary so it
/// separates from the accent fills it can land on. Surfaces and
/// bubbles keep their native values; only ink and structure
/// move, so the layout reads as the same app, louder.
#[must_use]
pub fn high_contrast_theme(theme: Theme) -> Theme {
    let mut theme = theme;
    let primary = theme.colors.text_primary;
    let c = &mut theme.colors;
    c.text_secondary = c.text_secondary.mix(primary, 0.45);
    c.context_menu_danger = c.context_menu_danger.mix(primary, 0.45);
    c.text_faint = c.text_faint.mix(primary, 0.55);
    c.border = c.border.mix(primary, 0.35);
    c.hairline = c.hairline.mix(primary, 0.35);
    c.focus_ring = c.focus_ring.mix(primary, 0.25);
    c.selection = Color::with_alpha(c.selection.hex, 160);
    theme
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Scheme;

    #[test]
    fn constructors_pin_role_and_state() {
        let node = switch("Notifications", true);
        assert!(matches!(node.role, Some(Role::Switch)));
        assert_eq!(node.toggled, Some(TriState::On));
        assert!(node.validate().is_empty());

        let node = tab("Chats", true, 1, 4);
        assert!(matches!(node.role, Some(Role::Tab)));
        assert_eq!(node.selected, Some(true));
        assert_eq!(node.position_in_set, Some(1));
        assert_eq!(node.size_of_set, Some(4));
        assert!(node.validate().is_empty());
        let node = tab("Chats", true, 0, 0);
        assert_eq!(node.position_in_set, Some(1));
        assert_eq!(node.size_of_set, Some(1));
        assert!(node.validate().is_empty());

        let node = checkbox("Select all", TriState::Mixed);
        assert_eq!(node.toggled, Some(TriState::Mixed));
        assert!(node.validate().is_empty());

        // The debug surfaces' nodes: a severity choice
        // carries its pressed state, the export dialog's
        // primary action reads as the default button,
        // and the inspector title as a level one heading.
        let node = toggle_button("Warn+", true);
        assert!(matches!(node.role, Some(Role::Button)));
        assert_eq!(node.toggled, Some(TriState::On));
        assert!(node.validate().is_empty());
        assert_eq!(toggle_button("All", false).toggled, Some(TriState::Off));

        let node = default_button("Export bundle");
        assert!(matches!(node.role, Some(Role::DefaultButton)));
        assert!(node.validate().is_empty());

        let node = heading("Debug inspector", 1);
        assert!(matches!(node.role, Some(Role::Heading)));
        assert_eq!(node.level, Some(1));
        assert!(node.validate().is_empty());

        assert!(dialog("Delete chat?").modal == Some(true));
        assert!(status("Message sent").live == Some(LiveRegion::Polite));
        assert!(alert("Message failed").live == Some(LiveRegion::Assertive));
        assert!(A11y::decorative().hidden);
        assert!(!group("Privacy").is_focusable_role());
        assert!(button("Send message").is_focusable_role());
    }

    #[test]
    fn validate_catches_the_real_mistakes() {
        let mut node = button("  ");
        assert_eq!(node.validate(), vec![A11yIssue::MissingLabel]);

        node = button("Save").with_description("Save");
        assert_eq!(node.validate(), vec![A11yIssue::DescriptionRepeatsLabel]);

        // A placeholder repeating the name reads twice
        // over the empty field: the constructors drop it
        // (the debug log filter names itself by its egui
        // hint alone), a placeholder saying more keeps
        // its place, and a hand-built node carrying the
        // repeat fails the audit the constructors pass.
        let node = search_input("filter module or text", "", "filter module or text");
        assert_eq!(node.placeholder, None);
        assert!(node.validate().is_empty());
        let node = text_input("Name", "", " Name ");
        assert_eq!(node.placeholder, None);
        let node = multiline_input("Message", "", "Type a message");
        assert_eq!(node.placeholder.as_deref(), Some("Type a message"));
        assert!(node.validate().is_empty());
        let mut node = search_input("Search", "", "Search chats");
        node.placeholder = Some("Search".to_owned());
        assert_eq!(node.validate(), vec![A11yIssue::PlaceholderRepeatsLabel]);

        node = A11y::decorative();
        node.role = Some(Role::Button);
        assert_eq!(
            node.validate(),
            vec![A11yIssue::HiddenCarriesState, A11yIssue::HiddenFocusable]
        );
        // A hidden node carrying only a name drops it
        // just as silently.
        node = A11y::decorative();
        node.label = Some("Emoji".to_owned());
        assert_eq!(node.validate(), vec![A11yIssue::HiddenCarriesState]);
        assert!(A11y::decorative().validate().is_empty());

        node = heading("Privacy", 9);
        assert!(node.validate().is_empty(), "constructor clamps the level");
        node.level = Some(9);
        assert_eq!(node.validate(), vec![A11yIssue::HeadingLevelOutOfRange(9)]);

        node = tab("Calls", false, 5, 4);
        assert_eq!(node.position_in_set, Some(4), "constructor clamps the position");
        assert!(node.validate().is_empty(), "constructor clamps the position");
        node.position_in_set = Some(5);
        assert_eq!(node.validate(), vec![A11yIssue::PositionOutOfSet { position: 5, size: 4 }]);

        // The constructors hold a value inside its range
        // (the slider test below), so only a hand-built
        // node still carries an out-of-range or
        // non-finite numeric into the audit.
        node = slider(
            "Volume",
            NumericValue { value: 5.0, min: 0.0, max: 10.0, step: Some(1.0) },
            Axis::Horizontal,
        );
        node.numeric = Some(NumericValue { value: 11.0, min: 0.0, max: 10.0, step: Some(1.0) });
        assert_eq!(node.validate(), vec![A11yIssue::NumericOutOfRange]);
        node.numeric = Some(NumericValue { value: 5.0, min: f64::NAN, max: 10.0, step: None });
        assert_eq!(node.validate(), vec![A11yIssue::NumericOutOfRange]);

        node = A11y::new(Role::Label, "Chats");
        node.toggled = Some(TriState::On);
        assert_eq!(node.validate(), vec![A11yIssue::ToggledOnWrongRole]);

        // Blank supplementary text: the setters drop
        // it, a hand-built node fails the audit.
        assert_eq!(button("Save").with_description("  ").description, None);
        assert_eq!(button("Save").with_keyshortcuts("").keyshortcuts, None);
        assert_eq!(button("Save").with_accessibility_id(" ").accessibility_id, None);
        node = button("Save");
        node.description = Some(" ".to_owned());
        assert_eq!(node.validate(), vec![A11yIssue::EmptyDescription]);
        node = button("Save");
        node.keyshortcuts = Some(String::new());
        assert_eq!(node.validate(), vec![A11yIssue::EmptyKeyshortcuts]);
        node = button("Save");
        node.accessibility_id = Some(String::new());
        assert_eq!(node.validate(), vec![A11yIssue::EmptyAccessibilityId]);

        // State pinned to the wrong role, one case per
        // arm, beside the constructor shapes that pass.
        node = button("Save");
        node.orientation = Some(Axis::Horizontal);
        assert_eq!(node.validate(), vec![A11yIssue::OrientationOnWrongRole]);
        node = button("Save");
        node.placeholder = Some("Name".to_owned());
        assert_eq!(node.validate(), vec![A11yIssue::PlaceholderOnWrongRole]);
        node = button("Save");
        node.value = Some("English".to_owned());
        assert_eq!(node.validate(), vec![A11yIssue::ValueOnWrongRole]);
        node = button("Save");
        node.modal = Some(true);
        assert_eq!(node.validate(), vec![A11yIssue::ModalOnWrongRole]);
        node = button("Save");
        node.live = Some(LiveRegion::Polite);
        assert_eq!(node.validate(), vec![A11yIssue::LiveOnWrongRole]);
        node = button("Save");
        node.active_descendant = true;
        assert_eq!(node.validate(), vec![A11yIssue::ActiveDescendantOnWrongRole]);
        assert!(toolbar("Formatting", Axis::Horizontal).validate().is_empty());
        assert!(dialog("Delete chat?").validate().is_empty());
        assert!(status("Message sent").validate().is_empty());
        assert!(menu_item("Reply", true).validate().is_empty());
    }

    #[test]
    fn plain_container_is_the_bare_role_less_exception() {
        // A row holding sibling buttons stamps a plain
        // container: no role, no name, not hidden, and
        // clean under the audit, so assistive technology
        // meets the buttons themselves. A bare default is
        // not that exception; it is a broken node and the
        // audit says so.
        let node = A11y::container();
        assert!(node.container);
        assert_eq!(node.role, None);
        assert_eq!(node.label, None);
        assert!(!node.hidden);
        assert!(!node.is_focusable_role());
        assert!(node.validate().is_empty());
        assert_eq!(
            A11y::default().validate(),
            vec![A11yIssue::MissingRole, A11yIssue::MissingLabel]
        );

        // The exception holds only while the container is
        // bare: a role would nest its children inside a
        // control, and any name or state would be dropped
        // silently because `apply` stamps nothing on it.
        // Every field besides `container` itself gets its
        // own case below. Explicit off and empty values
        // count as carried state too: `apply` would drop
        // them just as silently as an on value.
        //
        // The registry is the census, and it is structural,
        // not a list of names: each entry is one field
        // ident, and the macro derives both the case name
        // (`stringify!`) and the carry closure
        // (`node.<field> = ...`) from that same ident, so
        // a name cannot claim a field its closure does not
        // touch. The macro also destructures the node
        // exhaustively over the exempt `container` plus
        // every registered field, with no `..`, so a field
        // added to `A11y` without a registry entry fails
        // to compile here instead of slipping through with
        // the suite green; registering it means writing
        // its carry value in the same entry, and there is
        // no separate name list to let go stale.
        // `validate` comparing the whole node against the
        // bare container stays the runtime half: carried
        // state on any field is flagged even before its
        // case exists.
        macro_rules! carry_cases {
            ($node:ident, exempt $exempt:ident, $($field:ident => $carry:expr),+ $(,)?) => {{
                fn registry_covers_every_field(node: $node) {
                    let $node { $exempt: _, $($field: _),+ } = node;
                }
                registry_covers_every_field($node::default());
                [$(
                    (
                        stringify!($field),
                        (|node: &mut $node| node.$field = $carry) as fn(&mut $node),
                    )
                ),+]
            }};
        }
        let bare = A11y::container();
        assert!(bare.validate().is_empty());
        let cases = carry_cases!(
            A11y,
            exempt container,
            role => Some(Role::Button),
            label => Some(String::new()),
            description => Some(String::new()),
            accessibility_id => Some(String::new()),
            keyshortcuts => Some(String::new()),
            hidden => true,
            active_descendant => true,
            selected => Some(false),
            expanded => Some(false),
            toggled => Some(TriState::Off),
            disabled => Some(false),
            value => Some(String::new()),
            placeholder => Some(String::new()),
            numeric => Some(NumericValue { value: 0.0, min: 0.0, max: 0.0, step: None }),
            orientation => Some(Axis::Horizontal),
            level => Some(0),
            position_in_set => Some(0),
            size_of_set => Some(0),
            modal => Some(false),
            live => Some(LiveRegion::Off),
            live_atomic => Some(false)
        );
        for (field, carry) in cases {
            let mut node = bare.clone();
            carry(&mut node);
            assert_eq!(
                node.validate(),
                vec![A11yIssue::ContainerCarriesState],
                "container carrying {field}"
            );
        }

        // The same registry on a struct grown by one
        // field: the new field is named by its own entry
        // and its closure carries exactly that field.
        // Leaving `future_state` out of this registry is
        // the compile error the exhaustive destructure
        // raises, the failure an unregistered `A11y`
        // field trips above.
        #[derive(Debug, Default, PartialEq)]
        struct Grown {
            container: bool,
            known: Option<bool>,
            future_state: Option<bool>,
        }
        let grown = carry_cases!(
            Grown,
            exempt container,
            known => Some(false),
            future_state => Some(false)
        );
        assert_eq!(grown.map(|(field, _)| field), ["known", "future_state"]);
        for (field, carry) in grown {
            let mut node = Grown { container: true, ..Grown::default() };
            carry(&mut node);
            assert_ne!(
                node,
                Grown { container: true, ..Grown::default() },
                "grown carrying {field}"
            );
        }
    }

    #[test]
    fn composer_empty_field_speaks_its_placeholder_once() {
        // The empty composer's name already ends with the
        // painted hint, so the node must not stamp it a
        // second time as the placeholder.
        let node = multiline_input("Message composer, empty. Type a message", "", "Type a message");
        assert_eq!(node.label.as_deref(), Some("Message composer, empty. Type a message"));
        assert_eq!(node.value.as_deref(), Some(""));
        assert_eq!(node.placeholder, None);
        assert!(node.validate().is_empty());

        // A trailing full stop is punctuation, and a
        // comma clause speaks the words just as whole.
        let node =
            multiline_input("Message composer, empty. Type a message.", "", "Type a message");
        assert_eq!(node.placeholder, None);
        let node = text_input("Caption, Add a caption", "", "Add a caption");
        assert_eq!(node.placeholder, None);

        // Once the draft stands, the name no longer
        // carries the hint and the placeholder keeps its
        // place; a word inside a longer name is not the
        // placeholder spoken whole either.
        let node = multiline_input("Message composer, 5 characters", "hello", "Type a message");
        assert_eq!(node.placeholder.as_deref(), Some("Type a message"));
        let node = search_input("Search chats", "", "Search");
        assert_eq!(node.placeholder.as_deref(), Some("Search"));

        // An empty placeholder stamps nothing, and a
        // hand-built node carrying the repeated clause
        // fails the audit the constructors pass.
        assert_eq!(text_input("Name", "", "  ").placeholder, None);
        let mut node = multiline_input("Message composer, 5 characters", "hello", "Type a message");
        node.label = Some("Message composer, empty. Type a message".to_owned());
        assert_eq!(node.validate(), vec![A11yIssue::PlaceholderRepeatsLabel]);
    }

    #[test]
    fn combobox_announces_choice_and_open_state_once() {
        // The egui language field as a combobox whole:
        // name, current choice as value, open state.
        let node = combobox("App language", "English", false);
        assert!(matches!(node.role, Some(Role::ComboBox)));
        assert_eq!(node.value.as_deref(), Some("English"));
        assert_eq!(node.expanded, Some(false));
        assert!(node.is_focusable_role());
        assert!(node.validate().is_empty());
        assert_eq!(combobox("App language", "English", true).expanded, Some(true));

        // The egui spelling folds the choice into the
        // name; stamping it as the value too would read
        // the choice twice, so it drops. An empty choice
        // stamps nothing.
        let node = combobox("App language, English", "English", false);
        assert_eq!(node.value, None);
        assert!(node.validate().is_empty());
        assert_eq!(combobox("App language", "  ", false).value, None);

        // State on a role that cannot carry it fails the
        // audit the constructors pass: expanded opens
        // nothing on a switch, a numeric range announces
        // nowhere on a button, a level heads nothing
        // there either.
        assert_eq!(
            switch("Notifications", true).with_expanded(true).validate(),
            vec![A11yIssue::ExpandedOnWrongRole]
        );
        let mut node = button("Seek");
        node.numeric = Some(NumericValue { value: 1.0, min: 0.0, max: 2.0, step: None });
        assert_eq!(node.validate(), vec![A11yIssue::NumericOnWrongRole]);
        node = button("Privacy");
        node.level = Some(2);
        assert_eq!(node.validate(), vec![A11yIssue::LevelOnWrongRole]);
    }

    #[test]
    fn slider_and_progress_announce_inside_their_range() {
        // A position past either end reads at the end it
        // passed, the egui seek clamp, its step standing
        // while the range does.
        let node = slider(
            "Seek",
            NumericValue { value: 90.0, min: 0.0, max: 60.0, step: Some(3.0) },
            Axis::Horizontal,
        );
        assert_eq!(
            node.numeric,
            Some(NumericValue { value: 60.0, min: 0.0, max: 60.0, step: Some(3.0) })
        );
        assert_eq!(node.disabled, None);
        assert!(node.validate().is_empty());
        let node = slider(
            "Seek",
            NumericValue { value: -5.0, min: 0.0, max: 60.0, step: Some(3.0) },
            Axis::Horizontal,
        );
        assert_eq!(node.numeric.map(|numeric| numeric.value), Some(0.0));

        // A duration-less seek track reads disabled at
        // zero with no step over its empty range, never
        // an enabled slider stepping nowhere.
        let node = slider(
            "Seek",
            NumericValue { value: 10.0, min: 0.0, max: 0.0, step: Some(1.0) },
            Axis::Horizontal,
        );
        assert_eq!(node.numeric, Some(NumericValue { value: 0.0, min: 0.0, max: 0.0, step: None }));
        assert_eq!(node.disabled, Some(true));
        assert!(node.validate().is_empty());

        // An inverted range rests at its low end and an
        // invalid step drops instead of announcing.
        let node = slider(
            "Volume",
            NumericValue { value: 5.0, min: 10.0, max: 0.0, step: Some(0.0) },
            Axis::Horizontal,
        );
        assert_eq!(
            node.numeric,
            Some(NumericValue { value: 10.0, min: 10.0, max: 10.0, step: None })
        );
        assert_eq!(node.disabled, Some(true));

        // Progress reads as a share of its whole, and
        // indeterminate stays indeterminate.
        let node = progress(
            "1 of 3",
            Some(NumericValue { value: 140.0, min: 0.0, max: 100.0, step: None }),
        );
        assert_eq!(node.numeric.map(|numeric| numeric.value), Some(100.0));
        assert_eq!(node.disabled, None);
        assert!(node.validate().is_empty());
        assert_eq!(progress("Loading", None).numeric, None);
    }

    #[test]
    fn chat_row_label_spells_only_what_state_cannot() {
        assert_eq!(chat_row_label("Ana", 0, false, false, false, Locale::En), "Ana");
        assert_eq!(
            chat_row_label("Ana", 1, false, false, false, Locale::En),
            "Ana, 1 unread message"
        );
        assert_eq!(
            chat_row_label("Ana", 3, false, true, true, Locale::En),
            "Ana, pinned, muted, 3 unread messages"
        );
        // The Indonesian name carries no English state word.
        assert_eq!(
            chat_row_label("Ana", 3, false, true, true, Locale::Id),
            "Ana, disematkan, dibisukan, 3 pesan belum dibaca"
        );
        assert_eq!(
            chat_row_label("Ana", 1, false, false, false, Locale::Id),
            "Ana, 1 pesan belum dibaca"
        );
        assert_eq!(unread_badge_label(0, Locale::En), None);
        assert_eq!(unread_badge_label(2, Locale::En).as_deref(), Some("2 unread messages"));
        assert_eq!(unread_badge_label(2, Locale::Id).as_deref(), Some("2 pesan belum dibaca"));

        let row = chat_row(
            "Ana",
            Some("See you at nine"),
            2,
            true,
            false,
            false,
            true,
            1,
            10,
            Locale::En,
        );
        assert_eq!(row.label.as_deref(), Some("Ana, 2 unread messages, mentioned"));
        assert_eq!(row.description.as_deref(), Some("See you at nine"));
        assert_eq!(row.selected, Some(true));
        assert!(row.validate().is_empty());
    }

    fn registry() -> FocusRegistry {
        let mut registry = FocusRegistry::new();
        for entry in [
            FocusEntry::new("composer", "Message composer", FocusGroup::Composer, 0),
            FocusEntry::new("rail-chats", "Chats", FocusGroup::Rail, 0),
            FocusEntry::new("search", "Search chats", FocusGroup::ChatList, 0),
            FocusEntry::new("rail-settings", "Settings", FocusGroup::Rail, 1),
            FocusEntry::new("chat-ana", "Ana", FocusGroup::ChatList, 1),
        ] {
            registry.register(entry).expect("valid entry");
        }
        registry
    }

    #[test]
    fn focus_order_is_group_then_order_then_registration() {
        let registry = registry();
        assert_eq!(
            registry.ordered_ids(),
            vec!["rail-chats", "rail-settings", "search", "chat-ana", "composer"]
        );
        assert_eq!(registry.next(Some("rail-settings")).map(|e| &*e.id), Some("search"));
        assert_eq!(registry.next(Some("composer")).map(|e| &*e.id), Some("rail-chats"));
        assert_eq!(registry.previous(Some("rail-chats")).map(|e| &*e.id), Some("composer"));
        // The borrowed walk answers by Tab key, not
        // registration: the composer's predecessor and
        // the chat row's successor stand registered
        // ahead of their seats, and the first and last
        // stops read the same keys whole.
        assert_eq!(registry.first().map(|e| &*e.id), Some("rail-chats"));
        assert_eq!(registry.last().map(|e| &*e.id), Some("composer"));
        assert_eq!(registry.next(Some("chat-ana")).map(|e| &*e.id), Some("composer"));
        assert_eq!(registry.previous(Some("composer")).map(|e| &*e.id), Some("chat-ana"));
        // Focus was on something that closed: land somewhere real.
        assert_eq!(registry.next(Some("gone")).map(|e| &*e.id), Some("rail-chats"));
        assert_eq!(registry.previous(None).map(|e| &*e.id), Some("composer"));
        // Pre-seat stops straddling the seat in Tab
        // order still name its successor and
        // predecessor whole, and a seat behind a trap
        // that settles behind it in registration
        // lands on the trap's first stop.
        let mut straddled = FocusRegistry::new();
        for entry in [
            FocusEntry::new("first", "First", FocusGroup::ChatList, 0),
            FocusEntry::new("last", "Last", FocusGroup::ChatList, 20),
            FocusEntry::new("seat", "Seat", FocusGroup::ChatList, 10),
        ] {
            straddled.register(entry).expect("valid entry");
        }
        assert_eq!(straddled.next(Some("seat")).map(|e| &*e.id), Some("last"));
        assert_eq!(straddled.previous(Some("seat")).map(|e| &*e.id), Some("first"));
        straddled
            .register(FocusEntry::new("dialog-close", "Close", FocusGroup::Dialog, 0))
            .expect("valid entry");
        assert_eq!(straddled.next(Some("seat")).map(|e| &*e.id), Some("dialog-close"));
        assert_eq!(straddled.previous(Some("seat")).map(|e| &*e.id), Some("dialog-close"));
        assert_eq!(straddled.next(Some("dialog-close")).map(|e| &*e.id), Some("dialog-close"));
        // Every mutation keeps the settlement
        // standing and settles its own seat: the walk
        // behind a dropped trap, a disabled successor
        // and a hidden predecessor answers the
        // standing registry, never the index the last
        // settle built.
        assert!(straddled.unregister("dialog-close"));
        assert_eq!(straddled.next(Some("seat")).map(|e| &*e.id), Some("last"));
        assert!(straddled.set_enabled("last", false));
        assert_eq!(straddled.next(Some("seat")).map(|e| &*e.id), Some("first"));
        assert!(straddled.set_visible("first", false));
        assert_eq!(straddled.previous(Some("seat")).map(|e| &*e.id), Some("seat"));
        straddled.retain(|entry| &*entry.id != "seat");
        assert_eq!(straddled.next(Some("seat")), None);
    }

    #[test]
    fn ordered_find_names_the_first_walk_match() {
        // The borrowed find answers the stop the
        // ordered walk would hand its first match:
        // group before registration, order before
        // registration, and registration breaking the
        // tie two stops in one seat leave.
        let mut registry = registry();
        assert_eq!(registry.ordered_find(|_| true).map(|e| &*e.id), Some("rail-chats"));
        assert_eq!(
            registry.ordered_find(|e| e.group == FocusGroup::ChatList).map(|e| &*e.id),
            Some("search")
        );
        for id in ["chat-b", "chat-a"] {
            registry
                .register(FocusEntry::new(id, id, FocusGroup::ChatList, 5))
                .expect("valid entry");
        }
        assert_eq!(
            registry
                .ordered_find(|e| e.group == FocusGroup::ChatList && e.order == 5)
                .map(|e| &*e.id),
            Some("chat-b"),
            "the earlier registration wins the tie"
        );
        // An unreachable stop never answers, and a
        // standing trap scopes the find to its own
        // stops, the switcher over the menu and a
        // dialog over both.
        registry.set_enabled("search", false);
        assert_eq!(
            registry.ordered_find(|e| e.group == FocusGroup::ChatList).map(|e| &*e.id),
            Some("chat-ana")
        );
        registry
            .register(FocusEntry::new("menu-row", "Row", FocusGroup::Menu, 0))
            .expect("valid entry");
        assert_eq!(registry.ordered_find(|_| true).map(|e| &*e.id), Some("menu-row"));
        assert_eq!(registry.ordered_find(|e| &*e.id == "composer"), None);
        registry
            .register(FocusEntry::new("account-quit", "Quit", FocusGroup::AccountSwitcher, 0))
            .expect("valid entry");
        assert_eq!(registry.ordered_find(|_| true).map(|e| &*e.id), Some("account-quit"));
        registry
            .register(FocusEntry::new("dialog-close", "Close", FocusGroup::Dialog, 0))
            .expect("valid entry");
        assert_eq!(registry.ordered_find(|_| true).map(|e| &*e.id), Some("dialog-close"));
        // One trap read scopes every candidate a caller
        // tries in turn: each find under the shared
        // trap answers what its own trap read would,
        // the dialog stop for a home inside the trap
        // and nothing for a home behind it.
        let trap = registry.trap_group();
        assert_eq!(trap, Some(FocusGroup::Dialog));
        assert_eq!(
            registry.ordered_find_with_trap(trap, |_| true).map(|e| &*e.id),
            Some("dialog-close")
        );
        assert_eq!(registry.ordered_find_with_trap(trap, |e| &*e.id == "composer"), None);
        assert_eq!(
            registry
                .ordered_find_with_trap(trap, |e| e.group == FocusGroup::Dialog)
                .map(|e| &*e.id),
            registry.ordered_find(|e| e.group == FocusGroup::Dialog).map(|e| &*e.id)
        );
    }

    #[test]
    fn settlement_keeps_standing_through_mutations() {
        // The first settle builds the index; a
        // label-only replace, an unreachable stop
        // landing and a flip moving no reachable
        // stop keep its walk allocation standing,
        // while a reachable stop landing behind the
        // settle (the toast behind the resolve),
        // a trap landing and leaving, a reach flip
        // and a compacting removal settle their own
        // seats into the standing index, and the
        // trap, ordered, first, last, liveness and
        // standing-id reads answer off it whole.
        let mut registry = registry();
        assert_eq!(registry.first().map(|e| &*e.id), Some("rail-chats"));
        let walk = registry
            .settlement
            .borrow()
            .as_ref()
            .expect("settled")
            .walk_all
            .as_ptr();
        registry
            .register(FocusEntry::new("search", "Search or start a chat", FocusGroup::ChatList, 0))
            .expect("label replace");
        let mut hidden = FocusEntry::new("hidden", "Hidden", FocusGroup::ChatList, 2);
        hidden.visible = false;
        registry.register(hidden).expect("unreachable landing");
        assert!(registry.set_visible("hidden", false), "the leg stands already");
        assert!(registry.set_enabled("hidden", false), "reach still held");
        assert_eq!(
            registry.settlement.borrow().as_ref().expect("standing").walk_all.as_ptr(),
            walk,
            "no reachable stop moved, the walk stands"
        );
        assert_eq!(registry.standing_id("hidden").as_deref(), Some("hidden"));
        assert!(!registry.contains_reachable("hidden"));
        assert_eq!(registry.trap_group(), None);
        // A reachable toast landing behind the
        // settle inserts its seat in Tab order.
        registry
            .register(FocusEntry::new("toast-close", "Close", FocusGroup::Toast, 1))
            .expect("toast landing");
        assert_eq!(
            registry.ordered_ids(),
            vec!["rail-chats", "rail-settings", "search", "chat-ana", "composer", "toast-close"]
        );
        assert_eq!(registry.last().map(|e| &*e.id), Some("toast-close"));
        assert!(registry.contains_reachable("toast-close"));
        // Reach flips settle in and out in place.
        assert!(registry.set_visible("hidden", true));
        assert!(!registry.contains_reachable("hidden"), "still disabled");
        assert!(registry.set_enabled("hidden", true));
        assert_eq!(
            registry
                .ordered_find(|e| e.group == FocusGroup::ChatList && e.order == 2)
                .map(|e| &*e.id),
            Some("hidden")
        );
        assert!(registry.set_enabled("hidden", false));
        assert!(!registry.contains_reachable("hidden"));
        // A trap landing scopes the standing walk
        // and leaving rescopes it whole.
        registry
            .register(FocusEntry::new("dialog-close", "Close", FocusGroup::Dialog, 0))
            .expect("dialog landing");
        assert_eq!(registry.trap_group(), Some(FocusGroup::Dialog));
        assert_eq!(registry.ordered_ids(), vec!["dialog-close"]);
        assert!(registry.contains_reachable("composer"), "liveness reads past the trap");
        assert!(registry.unregister("dialog-close"));
        assert_eq!(registry.trap_group(), None);
        assert_eq!(registry.first().map(|e| &*e.id), Some("rail-chats"));
        // A compacting removal remaps the standing
        // seats: the stops behind the dropped rail
        // stop answer at their compacted seats.
        assert!(registry.unregister("rail-chats"));
        assert_eq!(
            registry.ordered_ids(),
            vec!["rail-settings", "search", "chat-ana", "composer", "toast-close"]
        );
        assert_eq!(registry.standing_id("composer").as_deref(), Some("composer"));
        assert_eq!(registry.next(Some("chat-ana")).map(|e| &*e.id), Some("composer"));
        registry.retain(|entry| entry.group != FocusGroup::Toast);
        assert_eq!(registry.last().map(|e| &*e.id), Some("composer"));
        assert_eq!(registry.standing_id("toast-close"), None);
    }

    #[test]
    fn standing_map_answers_before_and_through_compaction() {
        // Register, a replace, the reach flips and
        // a standing id answer before any settle
        // stands, and a compacting removal behind
        // no settlement reseats the standing stops
        // whole with no index built for it.
        let mut registry = registry();
        assert!(registry.settlement.borrow().is_none(), "nothing settled yet");
        assert_eq!(registry.standing_id("composer").as_deref(), Some("composer"));
        assert!(registry.settlement.borrow().is_none(), "a standing id settles nothing");
        registry
            .register(FocusEntry::new("search", "Search or start a chat", FocusGroup::ChatList, 0))
            .expect("replace before the settle");
        assert_eq!(registry.len(), 5, "the replace kept its seat");
        assert!(registry.set_enabled("search", false));
        assert!(!registry.set_visible("gone", false), "no standing stop, no flip");
        assert!(registry.unregister("rail-chats"));
        assert!(registry.settlement.borrow().is_none(), "the compaction settled nothing");
        assert_eq!(registry.standing_id("rail-chats"), None);
        assert_eq!(registry.standing_id("composer").as_deref(), Some("composer"));
        assert_eq!(
            registry.ordered_ids(),
            vec!["rail-settings", "chat-ana", "composer"],
            "the disabled search and the dropped rail stop leave the walk"
        );
        assert!(registry.set_enabled("search", true));
        assert_eq!(
            registry.ordered_ids(),
            vec!["rail-settings", "search", "chat-ana", "composer"]
        );
        // A compacting removal dropping the trap and
        // the settings head together rescopes the
        // walk and reseats the head behind it.
        registry
            .register(FocusEntry::new("settings-home", "Settings home", FocusGroup::Settings, 0))
            .expect("settings landing");
        registry
            .register(FocusEntry::new("dialog-close", "Close", FocusGroup::Dialog, 0))
            .expect("dialog landing");
        assert_eq!(registry.ordered_ids(), vec!["dialog-close"]);
        registry.retain(|entry| {
            !matches!(entry.group, FocusGroup::Dialog | FocusGroup::Settings)
        });
        assert_eq!(registry.trap_group(), None);
        assert_eq!(
            registry.ordered_ids(),
            vec!["rail-settings", "search", "chat-ana", "composer"]
        );
        assert_eq!(registry.standing_id("settings-home"), None);
        assert_eq!(registry.next(Some("chat-ana")).map(|e| &*e.id), Some("composer"));
    }

    #[test]
    fn compaction_keep_panic_leaves_the_registry_standing() {
        // A `keep` panicking mid-answer leaves
        // the entries, maps, trap counts and
        // settings head exactly as they stood:
        // the answer lands whole in the remap
        // before anything moves, so the registry
        // answers whole behind the caught panic
        // and compacts clean behind it.
        let mut registry = registry();
        registry
            .register(FocusEntry::new("dialog-close", "Close", FocusGroup::Dialog, 0))
            .expect("dialog landing");
        assert_eq!(registry.ordered_ids(), vec!["dialog-close"]);
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            registry.retain(|entry| {
                assert_ne!(&*entry.id, "search", "the keep panics mid-answer");
                &*entry.id != "dialog-close" && &*entry.id != "rail-chats"
            });
        }));
        assert!(caught.is_err(), "the keep panic stands caught");
        assert_eq!(registry.len(), 6, "no entry dropped behind the panic");
        assert_eq!(registry.trap_group(), Some(FocusGroup::Dialog));
        assert_eq!(registry.ordered_ids(), vec!["dialog-close"]);
        assert_eq!(registry.standing_id("composer").as_deref(), Some("composer"));
        assert!(registry.contains_reachable("rail-chats"));
        // The same compaction answers clean
        // behind the panic, trap and all.
        registry.retain(|entry| &*entry.id != "dialog-close" && &*entry.id != "rail-chats");
        assert_eq!(registry.trap_group(), None);
        assert_eq!(
            registry.ordered_ids(),
            vec!["rail-settings", "search", "chat-ana", "composer"]
        );
        assert_eq!(registry.standing_id("dialog-close"), None);
    }

    #[test]
    fn standing_map_stands_only_past_its_threshold() {
        // Below the threshold no map stands and
        // register, a replace, the flips and a
        // standing id answer by the sorted seats;
        // the registration crossing it
        // builds the map whole, and a compaction
        // leaving few stops drops it again with
        // every answer standing.
        let mut registry = registry();
        assert!(registry.standing.is_none(), "few stops, no map");
        assert_eq!(registry.standing_id("composer").as_deref(), Some("composer"));
        assert!(registry.set_enabled("search", false));
        assert!(registry.set_enabled("search", true));
        for at in 0..(STANDING_MAP_MIN + 1 - registry.len()) {
            let id = format!("stop-{at}");
            registry
                .register(FocusEntry::new(id.clone(), id, FocusGroup::ChatList, at as i32))
                .expect("filler landing");
        }
        assert_eq!(registry.len(), STANDING_MAP_MIN + 1);
        assert!(registry.standing.is_some(), "the crossing built the map");
        assert_eq!(registry.standing_id("composer").as_deref(), Some("composer"));
        let last = format!("stop-{}", STANDING_MAP_MIN - 5);
        assert_eq!(registry.standing_id(&last).as_deref(), Some(last.as_str()));
        registry
            .register(FocusEntry::new("composer", "Message composer", FocusGroup::Composer, 0))
            .expect("replace past the threshold");
        assert_eq!(registry.len(), STANDING_MAP_MIN + 1, "the replace kept its seat");
        registry.retain(|entry| !entry.id.starts_with("stop-"));
        assert_eq!(registry.len(), 5);
        assert!(registry.standing.is_none(), "few stops left, the map dropped");
        assert_eq!(
            registry.ordered_ids(),
            vec!["rail-chats", "rail-settings", "search", "chat-ana", "composer"]
        );
        assert_eq!(registry.standing_id("composer").as_deref(), Some("composer"));
    }

    #[test]
    fn sorted_seats_answer_below_the_threshold_and_known_rules_compact_fused() {
        // Stops registering out of id order below
        // the threshold stand in the sorted row in
        // id order beside their registration seats:
        // a replace out of standing order, a reach
        // flip and a standing id answer off that
        // row whole, and an unregister rebuilds it
        // over the stops left.
        let mut registry = registry();
        let sorted_ids = |registry: &FocusRegistry| {
            registry.sorted_seats[..registry.len()]
                .iter()
                .map(|&seat| registry.entries[seat as usize].id.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            sorted_ids(&registry),
            vec!["chat-ana", "composer", "rail-chats", "rail-settings", "search"]
        );
        registry
            .register(FocusEntry::new("search", "Search chats", FocusGroup::ChatList, 0))
            .expect("replace out of standing order");
        assert_eq!(registry.len(), 5, "the replace kept its seat");
        assert!(registry.set_visible("chat-ana", false));
        assert_eq!(registry.standing_id("chat-ana").as_deref(), Some("chat-ana"));
        assert!(!registry.contains_reachable("chat-ana"));
        assert!(registry.set_visible("chat-ana", true));
        assert!(registry.unregister("rail-chats"));
        assert_eq!(
            sorted_ids(&registry),
            vec!["chat-ana", "composer", "rail-settings", "search"]
        );
        assert_eq!(registry.standing_id("rail-chats"), None);
        // The registry's own rules compact fused:
        // a group clear drops its stops whole, and
        // the group-or-prefix rule keeps its groups
        // and its prefixed doors while the rest
        // leaves, trap and walk settled behind it.
        registry
            .register(FocusEntry::new("dialog-close", "Close", FocusGroup::Dialog, 0))
            .expect("dialog landing");
        registry
            .register(FocusEntry::new("debug-export-confirm", "Export", FocusGroup::Dialog, 1))
            .expect("export landing");
        assert_eq!(registry.trap_group(), Some(FocusGroup::Dialog));
        assert_eq!(registry.clear_group(FocusGroup::Rail), 1);
        assert_eq!(registry.standing_id("rail-settings"), None);
        registry.retain_groups_or_prefix(
            &[FocusGroup::Debug, FocusGroup::Toast],
            "debug-export-",
        );
        assert_eq!(registry.ordered_ids(), vec!["debug-export-confirm"]);
        assert_eq!(registry.trap_group(), Some(FocusGroup::Dialog));
        assert_eq!(sorted_ids(&registry), vec!["debug-export-confirm"]);
        // A known rule dropping nothing leaves the
        // registry standing whole.
        assert_eq!(registry.clear_group(FocusGroup::Rail), 0);
        assert_eq!(registry.ordered_ids(), vec!["debug-export-confirm"]);
    }

    #[test]
    fn sorted_row_remaps_below_the_threshold_and_ordered_iter_walks_in_place() {
        // Below the threshold a compaction
        // remaps the sorted row off the dropped
        // seats whole, the stops left answering
        // by that row, and the ordered iterator
        // walks the settlement seats in Tab
        // order beside the ordered ids.
        let mut registry = FocusRegistry::new();
        for at in (0..31).rev() {
            let id = format!("stop-{at:02}");
            registry
                .register(FocusEntry::new(id.clone(), id, FocusGroup::ChatList, at))
                .expect("filler landing");
        }
        assert!(registry.standing.is_none(), "below the threshold, no map");
        assert_eq!(
            registry
                .ordered_iter()
                .map(|entry| entry.id.to_string())
                .collect::<Vec<_>>(),
            registry.ordered_ids()
        );
        assert_eq!(registry.ordered_iter().len(), 31);
        assert!(registry.unregister("stop-00"));
        assert!(registry.unregister("stop-15"));
        assert!(registry.unregister("stop-30"));
        assert_eq!(registry.len(), 28);
        assert!(registry.standing.is_none());
        let sorted_ids: Vec<String> = registry.sorted_seats[..registry.len()]
            .iter()
            .map(|&seat| registry.entries[seat as usize].id.to_string())
            .collect();
        let mut expected: Vec<String> = (1..30)
            .filter(|at| *at != 15)
            .map(|at| format!("stop-{at:02}"))
            .collect();
        expected.sort();
        assert_eq!(sorted_ids, expected);
        assert_eq!(registry.standing_id("stop-15"), None);
        assert_eq!(registry.standing_id("stop-16").as_deref(), Some("stop-16"));
    }

    #[test]
    fn unregister_names_its_seat_and_drops_past_the_stack_settle() {
        // An unregister naming no standing stop
        // answers false and leaves a wide registry
        // whole, a standing stop drops by its one
        // seat with the stops behind it reseated,
        // and a compaction dropping more seats
        // than the stack records settles the maps,
        // walks and settings head whole behind it.
        let mut registry = registry();
        for at in 0..40 {
            let id = format!("stop-{at}");
            registry
                .register(FocusEntry::new(id.clone(), id, FocusGroup::ChatList, at))
                .expect("filler landing");
        }
        assert_eq!(registry.ordered_ids().len(), 45);
        assert!(!registry.unregister("gone"), "no standing stop, no drop");
        assert_eq!(registry.len(), 45, "the wide registry stands whole");
        assert!(registry.unregister("rail-chats"));
        assert_eq!(registry.standing_id("composer").as_deref(), Some("composer"));
        assert_eq!(registry.ordered_ids()[0], "rail-settings");
        registry.retain(|entry| !entry.id.starts_with("stop-"));
        assert_eq!(
            registry.ordered_ids(),
            vec!["rail-settings", "search", "chat-ana", "composer"]
        );
        assert_eq!(registry.standing_id("stop-39"), None);
        assert!(registry.standing.is_none(), "few stops left, the map dropped");
        // A replayed registration in standing
        // order below the threshold replaces each
        // stop at its own seat whole, and a lookup
        // off the sorted seats names its stop.
        for (id, label, group, order) in [
            ("composer", "Message composer", FocusGroup::Composer, 0),
            ("search", "Search", FocusGroup::ChatList, 0),
            ("rail-settings", "Settings", FocusGroup::Rail, 1),
            ("chat-ana", "Ana", FocusGroup::ChatList, 1),
        ] {
            registry
                .register(FocusEntry::new(id, label, group, order))
                .expect("replay replace");
        }
        assert_eq!(registry.len(), 4, "the replay kept every seat");
        assert_eq!(registry.standing_id("rail-settings").as_deref(), Some("rail-settings"));
        assert!(registry.set_enabled("composer", false));
        assert!(!registry.contains_reachable("composer"));
        assert!(registry.set_enabled("composer", true));
        assert_eq!(
            registry.ordered_ids(),
            vec!["rail-settings", "search", "chat-ana", "composer"]
        );
    }

    #[test]
    fn focus_registry_skips_unreachable_and_traps_dialogs() {
        let mut registry = registry();
        registry.set_enabled("search", false);
        registry.set_visible("chat-ana", false);
        assert_eq!(registry.ordered_ids(), vec!["rail-chats", "rail-settings", "composer"]);

        registry
            .register(FocusEntry::new("dialog-cancel", "Cancel", FocusGroup::Dialog, 0))
            .expect("valid entry");
        registry
            .register(FocusEntry::new("dialog-delete", "Delete", FocusGroup::Dialog, 1))
            .expect("valid entry");
        assert!(registry.is_trapped());
        assert_eq!(registry.ordered_ids(), vec!["dialog-cancel", "dialog-delete"]);
        // Liveness reads past the trap: the stops behind
        // the dialog stand registered, the unreachable
        // ones do not.
        assert!(registry.contains_reachable("composer"));
        assert!(!registry.contains_reachable("search"));
        assert!(!registry.contains_reachable("gone"));
        assert_eq!(
            registry.next(Some("dialog-delete")).map(|e| &*e.id),
            Some("dialog-cancel"),
            "trap wraps inside the dialog"
        );

        assert_eq!(registry.clear_group(FocusGroup::Dialog), 2);
        assert!(!registry.is_trapped());
        assert_eq!(registry.first().map(|e| &*e.id), Some("rail-chats"));

        // The account switcher traps under a dialog: its
        // rows alone walk while it stands over the connect
        // screen, and a dialog over it wins the trap.
        registry
            .register(FocusEntry::new(
                "account-switch-gpui-2",
                "Work",
                FocusGroup::AccountSwitcher,
                0,
            ))
            .expect("valid entry");
        registry
            .register(FocusEntry::new("account-quit", "Quit", FocusGroup::AccountSwitcher, 1))
            .expect("valid entry");
        assert!(registry.is_trapped());
        assert_eq!(registry.ordered_ids(), vec!["account-switch-gpui-2", "account-quit"]);
        registry
            .register(FocusEntry::new("crash-close", "Close", FocusGroup::Dialog, 0))
            .expect("valid entry");
        assert_eq!(registry.ordered_ids(), vec!["crash-close"], "the dialog trap wins");

        // An open popover traps under both: its stops
        // alone walk while it stands, Tab wraps inside
        // it, and the account switcher over it wins.
        let mut popover = self::registry();
        for entry in [
            FocusEntry::new("media-picker-tab-0", "Emoji", FocusGroup::Menu, 0),
            FocusEntry::new("media-picker-search", "Search emoji", FocusGroup::Menu, 1),
        ] {
            popover.register(entry).expect("valid entry");
        }
        assert!(popover.is_trapped());
        assert_eq!(popover.ordered_ids(), vec!["media-picker-tab-0", "media-picker-search"]);
        assert_eq!(
            popover.next(Some("media-picker-search")).map(|e| &*e.id),
            Some("media-picker-tab-0"),
            "trap wraps inside the popover"
        );
        assert_eq!(
            popover.previous(Some("media-picker-tab-0")).map(|e| &*e.id),
            Some("media-picker-search"),
            "Shift+Tab wraps back inside the popover"
        );
        popover
            .register(FocusEntry::new("account-quit", "Quit", FocusGroup::AccountSwitcher, 0))
            .expect("valid entry");
        assert_eq!(popover.ordered_ids(), vec!["account-quit"], "the switcher trap wins");
    }

    #[test]
    fn focus_registration_replaces_and_refuses_nameless_stops() {
        let mut registry = registry();
        registry
            .register(FocusEntry::new("search", "Search or start a chat", FocusGroup::ChatList, 0))
            .expect("replace is an update");
        assert_eq!(registry.len(), 5);
        assert_eq!(&*registry.ordered()[2].label, "Search or start a chat");
        // A replay of the standing stop keeps the
        // interned id and label allocations the registry
        // already holds, so registering it again clones
        // no string into the registry.
        let standing_id = registry.ordered()[2].id.clone();
        let standing_label = registry.ordered()[2].label.clone();
        registry
            .register(FocusEntry::new("search", "Search or start a chat", FocusGroup::ChatList, 0))
            .expect("replay is an update");
        assert!(std::rc::Rc::ptr_eq(&standing_id, &registry.ordered()[2].id));
        assert!(std::rc::Rc::ptr_eq(&standing_label, &registry.ordered()[2].label));

        assert_eq!(
            registry.register(FocusEntry::new("", "Chats", FocusGroup::Rail, 0)),
            Err(FocusError::EmptyId)
        );
        assert_eq!(
            registry.register(FocusEntry::new("rail-x", " ", FocusGroup::Rail, 0)),
            Err(FocusError::EmptyLabel)
        );
        assert!(registry.unregister("search"));
        assert!(!registry.unregister("search"));
    }

    #[test]
    fn contrast_math_matches_wcag_reference_points() {
        let black = Color::opaque(0x000000);
        let white = Color::opaque(0xffffff);
        assert!((contrast_ratio(black, white) - 21.0).abs() < 0.01);
        assert!((contrast_ratio(white, white) - 1.0).abs() < 0.001);
        assert!((relative_luminance(white) - 1.0).abs() < 0.001);
        assert!(relative_luminance(black).abs() < 0.001);
        // Order does not matter.
        assert!((contrast_ratio(black, white) - contrast_ratio(white, black)).abs() < 0.001);
        // A translucent wash is judged composited, not raw.
        let wash = Color::with_alpha(0x000000, 128);
        let ratio = contrast_ratio(wash, white);
        assert!(ratio > 3.0 && ratio < 5.0, "half-black on white, got {ratio}");

        assert_eq!(WcagLevel::of(4.5, false), WcagLevel::Aa);
        assert_eq!(WcagLevel::of(7.0, false), WcagLevel::Aaa);
        assert_eq!(WcagLevel::of(3.0, false), WcagLevel::AaLarge);
        assert_eq!(WcagLevel::of(2.9, true), WcagLevel::Fail);
    }

    #[test]
    fn native_schemes_clear_aa_except_the_known_native_pairs() {
        for scheme in [Scheme::Dark, Scheme::Light] {
            let theme = Theme::for_scheme(scheme);
            let findings = audit_theme_contrast(theme);
            assert_eq!(findings.len(), 25);
            let failures = contrast_failures(theme);
            // The faint timestamp pair fails in both schemes;
            // the destructive context-menu text fails only on
            // the dark menu ground and clears AA in light.
            let expected: &[&str] = match scheme {
                Scheme::Dark => {
                    &["text_faint on bubble_out", "context_menu_danger on context_menu"]
                }
                Scheme::Light => &["text_faint on bubble_out"],
            };
            assert_eq!(
                failures.iter().map(|f| f.pair).collect::<Vec<_>>(),
                expected,
                "{scheme:?} failures: {failures:?}"
            );
            assert!(failures.iter().all(|f| f.ratio < CONTRAST_AA_TEXT));
        }
        // The tightest native pairing is light faint text; pin
        // its headroom so a token drift is visible, not silent.
        let light = Theme::light().colors;
        let faint = contrast_ratio(light.text_faint, light.bg_panel);
        assert!((CONTRAST_AA_TEXT..5.0).contains(&faint), "faint on panel {faint}");
    }

    #[test]
    fn touch_targets_enforce_the_forty_floor() {
        let rail = TouchTarget::new("rail-chats", "Chats", 40.0, 40.0);
        assert!(rail.passes());
        assert_eq!(rail.padding_to_floor(), (0.0, 0.0));

        let icon = TouchTarget::new("composer-emoji", "Emoji", 24.0, 24.0);
        assert!(!icon.passes());
        assert_eq!(icon.hit_area(), (40.0, 40.0));
        assert_eq!(icon.padding_to_floor(), (8.0, 8.0));

        // Wide but short still fails: both dimensions count.
        let chip = TouchTarget::new("filter-unread", "Unread", 72.0, 32.0);
        assert!(!chip.passes());
        assert_eq!(chip.hit_area(), (72.0, 40.0));

        let broken = TouchTarget::new("broken", "Broken", f32::NAN, 40.0);
        assert!(!broken.passes());
        assert_eq!(broken.hit_area(), (40.0, 40.0));

        let findings = audit_touch_targets(&[rail, icon, chip]);
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].target.id, "composer-emoji");
    }

    #[test]
    fn prefs_resolve_override_over_os_over_default() {
        let os = OsHints { reduced_motion: Some(true), high_contrast: None };
        let prefs = A11yPrefs::resolve(A11yOverrides::default(), os);
        assert!(prefs.reduced_motion);
        assert!(!prefs.high_contrast);

        // An explicit in-app choice beats the system, both ways.
        let overrides = A11yOverrides { reduced_motion: Some(false), high_contrast: Some(true) };
        let prefs = A11yPrefs::resolve(overrides, os);
        assert!(!prefs.reduced_motion);
        assert!(prefs.high_contrast);

        let prefs = A11yPrefs::resolve(A11yOverrides::default(), OsHints::default());
        assert_eq!(prefs, A11yPrefs::default());

        // The Advanced switches: untouched follows the
        // system, an explicit choice wins both ways, and
        // no opinion anywhere rests animations on and
        // increase contrast off.
        let calm = OsHints { reduced_motion: Some(true), high_contrast: Some(true) };
        assert_eq!(effective_switches(None, None, calm), (false, true));
        assert_eq!(effective_switches(Some(true), Some(false), calm), (true, false));
        assert_eq!(effective_switches(Some(false), Some(true), OsHints::default()), (false, true));
        assert_eq!(effective_switches(None, None, OsHints::default()), (true, false));
    }

    #[test]
    fn reduced_motion_zeroes_animation_not_just_speeds_it() {
        let calm = A11yPrefs { reduced_motion: true, high_contrast: false };
        assert_eq!(calm.motion_duration(Duration::from_millis(300)), Duration::ZERO);
        assert_eq!(calm.stagger_delay(5, Duration::from_millis(40)), Duration::ZERO);
        assert!(!calm.allows_decorative_motion());

        let full = A11yPrefs::default();
        assert_eq!(full.motion_duration(Duration::from_millis(300)), Duration::from_millis(300));
        assert_eq!(full.stagger_delay(3, Duration::from_millis(40)), Duration::from_millis(120));
        assert!(full.allows_decorative_motion());
    }

    #[test]
    fn high_contrast_strengthens_ink_and_keeps_aa() {
        for scheme in [Scheme::Dark, Scheme::Light] {
            let base = Theme::for_scheme(scheme);
            let strong = high_contrast_theme(base);
            // Surfaces stay native; ink and structure move.
            assert_eq!(strong.colors.bg_panel, base.colors.bg_panel);
            assert_eq!(strong.colors.bubble_out, base.colors.bubble_out);
            assert_ne!(strong.colors.text_faint, base.colors.text_faint);
            assert_ne!(strong.colors.context_menu_danger, base.colors.context_menu_danger);
            assert_ne!(strong.colors.border, base.colors.border);
            assert_eq!(strong.colors.selection.alpha, 160);

            let before = contrast_ratio(base.colors.text_faint, base.colors.bg_panel);
            let after = contrast_ratio(strong.colors.text_faint, strong.colors.bg_panel);
            assert!(after > before, "{scheme:?} faint {before} to {after}");
            let border = contrast_ratio(strong.colors.border, strong.colors.bg_panel);
            assert!(border > contrast_ratio(base.colors.border, base.colors.bg_panel));
            assert!(contrast_failures(strong).is_empty(), "{scheme:?} strengthened");
        }

        let prefs = A11yPrefs { reduced_motion: false, high_contrast: true };
        assert_eq!(prefs.focus_ring(Theme::dark()).width, 3.0);
        assert_eq!(A11yPrefs::default().focus_ring(Theme::dark()).width, 2.0);
        assert_eq!(prefs.theme(Theme::dark()), high_contrast_theme(Theme::dark()));
    }

    #[test]
    fn id_hasher_scatters_sequential_stop_ids() {
        // Sequential ids sharing one prefix scatter
        // over the map buckets under the final mix
        // instead of gathering where their last
        // digits left the fold's low bits, the
        // emoji cells, the privacy rows and the
        // contact rows alike.
        use std::hash::{Hash as _, Hasher as _};
        for prefix in ["media-emoji-cell-", "settings-privacy-", "media-contact-row-"] {
            let mut buckets = std::collections::HashSet::new();
            for at in 0..96 {
                let id: std::rc::Rc<str> = format!("{prefix}{at}").into();
                let mut hasher = IdHasher::default();
                id.hash(&mut hasher);
                buckets.insert(hasher.finish() & 127);
            }
            assert!(
                buckets.len() > 60,
                "sequential {prefix} ids scatter over the buckets"
            );
        }
    }
}
