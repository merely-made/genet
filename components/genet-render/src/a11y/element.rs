use document_session_api::{
    DocumentA11yAction, DocumentA11yAutoComplete as Complete, DocumentA11yCurrent as Current,
    DocumentA11yHasPopup as Popup, DocumentA11yInvalid as Invalid, DocumentA11yLive as Live,
    DocumentA11yOrientation as Orientation, DocumentA11yRole as Role, DocumentA11yState,
    DocumentA11yToggled as Toggled,
};
use layout_dom_api::LayoutDom;

use super::attributes::{Attributes, aria_true, attr, flat, tag};
use super::controls::{
    Numbers, has_tabindex, input_kind, is_focusable, is_native_control, is_refused,
    is_written_into, native_checked, native_numbers, native_selected, picked_value,
    text_control_value,
};
use super::html::{Place, is_first_in};
use super::name::{NamedBy, Names};
use super::roles::document_role;

/// Who says the words in a node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Said {
    #[default]
    ByNobody,
    /// They are part of the name of something around them.
    InAName,
    /// Something around them is read in their place.
    Instead,
}

/// What the elements around a node mean for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Around {
    pub(super) words: Said,
    pub(super) disabled: bool,
    /// The same for the legend of a fieldset, which stays in use when the fieldset is disabled.
    pub(super) legend_disabled: bool,
    pub(super) place: Place,
    /// What the grid it lies in says about its cells.
    pub(super) cells_read_only: Option<bool>,
}

impl Around {
    /// The same for what the names around it leave out.
    pub(super) fn left_out(self) -> Self {
        let words = match self.words {
            Said::InAName => Said::ByNobody,
            words => words,
        };
        Self { words, ..self }
    }

    /// What is around the nodes in an element, whoever says its words.
    pub(super) fn within<D: LayoutDom>(self, dom: &D, node: D::NodeId) -> Self {
        let legend = tag(dom, node) == Some("legend") && is_first_in(dom, node, "fieldset");
        let outside = if legend {
            self.legend_disabled
        } else {
            self.disabled
        };
        let said = outside || aria_true(dom, node, "aria-disabled");
        Self {
            disabled: said || attr(dom, node, "disabled").is_some(),
            legend_disabled: said && tag(dom, node) == Some("fieldset"),
            place: self.place.within(dom, node, document_role(dom, node)),
            ..self
        }
    }
}

/// An element and what is asked about it more than once.
pub(super) struct Element<'a, D: LayoutDom> {
    pub(super) dom: &'a D,
    pub(super) node: D::NodeId,
    pub(super) attrs: Attributes<'a>,
    pub(super) role: Role,
    /// The keyboard and a press reach it without being told to.
    control: bool,
    /// People write into it, though it isn't a field.
    editable: bool,
    tabindex: bool,
}

const TOGGLED: &[(&str, Toggled)] = &[
    ("true", Toggled::On),
    ("false", Toggled::Off),
    ("mixed", Toggled::Mixed),
];
const POPUPS: &[(&str, Popup)] = &[
    ("true", Popup::Menu),
    ("menu", Popup::Menu),
    ("listbox", Popup::ListBox),
    ("tree", Popup::Tree),
    ("grid", Popup::Grid),
    ("dialog", Popup::Dialog),
];
const LIVE: &[(&str, Live)] = &[
    ("off", Live::Off),
    ("polite", Live::Polite),
    ("assertive", Live::Assertive),
];
const ORIENTATIONS: &[(&str, Option<Orientation>)] = &[
    ("horizontal", Some(Orientation::Horizontal)),
    ("vertical", Some(Orientation::Vertical)),
    ("undefined", None),
];
const COMPLETE: &[(&str, Complete)] = &[
    ("inline", Complete::Inline),
    ("list", Complete::List),
    ("both", Complete::Both),
];
const CURRENT: &[(&str, Option<Current>)] = &[
    ("false", None),
    ("page", Some(Current::Page)),
    ("step", Some(Current::Step)),
    ("location", Some(Current::Location)),
    ("date", Some(Current::Date)),
    ("time", Some(Current::Time)),
];
const INVALID: &[(&str, Option<Invalid>)] = &[
    ("false", None),
    ("grammar", Some(Invalid::Grammar)),
    ("spelling", Some(Invalid::Spelling)),
];

/// How a role is announced when nobody says so, and whether as a whole.
fn announced(role: Role) -> (Option<Live>, bool) {
    match role {
        Role::Alert => (Some(Live::Assertive), true),
        Role::Status => (Some(Live::Polite), true),
        Role::Log => (Some(Live::Polite), false),
        Role::Marquee | Role::Timer => (Some(Live::Off), false),
        _ => (None, false),
    }
}

fn lies(role: Role) -> Option<Orientation> {
    match role {
        Role::ListBox | Role::Menu | Role::ScrollBar | Role::Tree => Some(Orientation::Vertical),
        Role::MenuBar | Role::Slider | Role::Splitter | Role::TabList | Role::Toolbar => {
            Some(Orientation::Horizontal)
        },
        _ => None,
    }
}

impl<'a, D: LayoutDom> Element<'a, D> {
    pub(super) fn new(dom: &'a D, node: D::NodeId, attrs: Attributes<'a>, role: Role) -> Self {
        let control = is_native_control(dom, node)
            || matches!(
                role,
                Role::Button
                    | Role::CheckBox
                    | Role::RadioButton
                    | Role::Switch
                    | Role::ComboBox
                    | Role::Tab
                    | Role::MenuItem
                    | Role::MenuItemCheckBox
                    | Role::MenuItemRadio
                    | Role::Slider
                    | Role::SpinButton
                    | Role::TextField
                    | Role::SearchBox
                    | Role::Link
            );
        Self {
            dom,
            node,
            attrs,
            role,
            control,
            editable: is_written_into(dom, node),
            tabindex: has_tabindex(dom, node),
        }
    }

    /// Whether HTML lets it have the focus. A role alone doesn't.
    pub(super) fn is_focusable(&self) -> bool {
        is_focusable(self.dom, self.node)
    }

    fn is_used(&self) -> bool {
        self.control || self.editable || self.tabindex
    }

    /// Whether assistive technology gets the element without what is in it.
    pub(super) fn stands_for_its_contents(&self) -> bool {
        matches!(
            self.role,
            Role::Button
                | Role::CheckBox
                | Role::ComboBox
                | Role::Image
                | Role::Link
                | Role::ListBoxOption
                | Role::MenuItem
                | Role::MenuItemCheckBox
                | Role::MenuItemRadio
                | Role::Meter
                | Role::ProgressIndicator
                | Role::RadioButton
                | Role::ScrollBar
                | Role::SearchBox
                | Role::Slider
                | Role::SpinButton
                | Role::Splitter
                | Role::Switch
                | Role::Tab
                | Role::TextField
        )
    }

    fn is_disabled(&self) -> bool {
        self.attrs.is_true("aria-disabled") || self.attrs.has("disabled")
    }

    /// What the element means for the nodes in it.
    pub(super) fn around(&self, outside: Around, named_by: Option<NamedBy>) -> Around {
        let whole = self.stands_for_its_contents();
        let within = outside.within(self.dom, self.node);
        // The names around it take what its author calls it, or what is chosen in it.
        let outside = match named_by == Some(NamedBy::Author) || self.role == Role::ListBox {
            true => outside.left_out(),
            false => outside,
        };
        let words = if whole || self.role == Role::Label {
            Said::Instead
        } else if self.role != Role::Unknown && named_by == Some(NamedBy::Contents) {
            outside.words.max(Said::InAName)
        } else {
            outside.words
        };
        Around {
            words,
            disabled: if whole {
                outside.disabled
            } else {
                within.disabled
            },
            cells_read_only: match self.role {
                Role::Grid | Role::TreeGrid => self.attrs.bool("aria-readonly"),
                _ => outside.cells_read_only,
            },
            ..within
        }
    }

    pub(super) fn state(&self, focus: Option<D::NodeId>, around: Around) -> DocumentA11yState {
        let Self {
            dom,
            node,
            attrs,
            role,
            ..
        } = self;
        let tag = tag(*dom, *node);
        let disabled =
            self.is_disabled() || (around.disabled && (self.is_used() || tag == Some("option")));
        let cells = around
            .cells_read_only
            .filter(|_| *role == Role::GridCell)
            .unwrap_or(false);
        let read_only = attrs.bool("aria-readonly").unwrap_or(cells) || attrs.has("readonly");
        let takes_text = self.editable || text_control_value(*dom, *node).is_some();
        let checked = self.checked();
        let (live, atomic) = announced(*role);
        let popup = (*role == Role::ComboBox).then_some(Popup::ListBox);
        let suggests = *role == Role::ComboBox && tag == Some("input") && attrs.has("list");
        DocumentA11yState {
            disabled,
            selected: native_selected(*dom, *node).or_else(|| attrs.bool("aria-selected")),
            expanded: self
                .is_opened()
                .or_else(|| attrs.bool("aria-expanded"))
                .or((*role == Role::ComboBox).then_some(false)),
            checked: match checked {
                Some(Toggled::On) => Some(true),
                Some(Toggled::Off) => Some(false),
                Some(Toggled::Mixed) | None => None,
            },
            toggled: checked
                .filter(|checked| *checked == Toggled::Mixed || attrs.has("aria-checked"))
                .or_else(|| attrs.one_of("aria-pressed", TOGGLED)),
            focused: focus == Some(*node),
            editable: !disabled && !read_only && takes_text,
            multiline: attrs
                .bool("aria-multiline")
                .unwrap_or(self.editable || tag == Some("textarea")),
            read_only,
            required: attrs.is_true("aria-required") || attrs.has("required"),
            live: attrs.one_of("aria-live", LIVE).or(live),
            orientation: attrs
                .one_of("aria-orientation", ORIENTATIONS)
                .unwrap_or_else(|| lies(*role)),
            has_popup: match attrs.words("aria-haspopup") {
                Some(_) => attrs.one_of("aria-haspopup", POPUPS),
                None => popup,
            },
            atomic: attrs.bool("aria-atomic").unwrap_or(atomic),
            modal: matches!(role, Role::Dialog | Role::AlertDialog) && attrs.is_true("aria-modal"),
            busy: attrs.is_true("aria-busy"),
            multiselectable: attrs.is_true("aria-multiselectable")
                || (tag == Some("select") && attrs.has("multiple")),
            invalid: match attrs.words("aria-invalid") {
                None => (self.control && is_refused(*dom, *node)).then_some(Invalid::True),
                Some(_) => self.anything_but("aria-invalid", INVALID, Invalid::True),
            },
            current: self.anything_but("aria-current", CURRENT, Current::True),
            autocomplete: attrs
                .one_of("aria-autocomplete", COMPLETE)
                .or(suggests.then_some(Complete::List)),
            secret: input_kind(*dom, *node) == Some("password"),
            ..DocumentA11yState::default()
        }
    }

    /// Whether the details that a summary is for are shown.
    fn is_opened(&self) -> Option<bool> {
        let details = self.dom.parent(self.node).filter(|_| {
            tag(self.dom, self.node) == Some("summary")
                && is_first_in(self.dom, self.node, "details")
        })?;
        Some(attr(self.dom, details, "open").is_some())
    }

    /// A word that isn't among the known ones stands for `otherwise`.
    fn anything_but<T: Copy>(
        &self,
        name: &str,
        words: &[(&str, Option<T>)],
        otherwise: T,
    ) -> Option<T> {
        self.attrs.words(name)?;
        self.attrs.one_of(name, words).unwrap_or(Some(otherwise))
    }

    fn checked(&self) -> Option<Toggled> {
        let halves = !matches!(
            self.role,
            Role::RadioButton | Role::MenuItemRadio | Role::Switch
        );
        native_checked(self.dom, self.node)
            .or_else(|| self.attrs.one_of("aria-checked", TOGGLED))
            .map(|checked| match checked {
                Toggled::Mixed if !halves => Toggled::Off,
                checked => checked,
            })
            .or_else(|| {
                matches!(
                    self.role,
                    Role::CheckBox
                        | Role::MenuItemCheckBox
                        | Role::MenuItemRadio
                        | Role::RadioButton
                        | Role::Switch
                )
                .then_some(Toggled::Off)
            })
    }

    /// `blocked` when it is scrolled, so that nobody knows where to press.
    pub(super) fn actions(
        &self,
        state: DocumentA11yState,
        blocked: bool,
    ) -> Vec<DocumentA11yAction> {
        if state.disabled {
            return Vec::new();
        }
        let pressed = match self.role {
            // Nobody takes a press on one of HTML's own options yet.
            Role::ListBoxOption => tag(self.dom, self.node) != Some("option"),
            Role::TreeItem => true,
            // It takes a value and not a press.
            Role::Slider => false,
            Role::Row | Role::Cell | Role::GridCell | Role::ColumnHeader | Role::RowHeader => {
                self.tabindex
            },
            _ => self.control || self.editable,
        };
        let written = !state.read_only && text_control_value(self.dom, self.node).is_some();
        [
            (blocked, DocumentA11yAction::ScrollIntoView),
            (!blocked && pressed, DocumentA11yAction::Click),
            (self.is_focusable(), DocumentA11yAction::Focus),
            (!blocked && written, DocumentA11yAction::SetValue),
        ]
        .into_iter()
        .filter(|(can, _)| *can)
        .map(|(_, action)| action)
        .collect()
    }

    /// What the element holds, in words.
    pub(super) fn value(&self, names: &Names<'_, D>) -> Option<String> {
        match self.role {
            Role::Meter
            | Role::ProgressIndicator
            | Role::ScrollBar
            | Role::Slider
            | Role::SpinButton
            | Role::Splitter => self.attrs.words("aria-valuetext"),
            Role::ComboBox => names.value(self.node).map(|value| flat(&value)),
            Role::SearchBox | Role::TextField => names
                .value(self.node)
                .or_else(|| picked_value(self.dom, self.node)),
            _ => text_control_value(self.dom, self.node),
        }
    }

    /// Where the element stands in its range. ARIA fills in what a range leaves open.
    pub(super) fn numbers(&self) -> Numbers {
        let measures = matches!(
            self.role,
            Role::Meter | Role::ProgressIndicator | Role::Slider | Role::SpinButton
        );
        if measures && let Some(numbers) = native_numbers(self.dom, self.node) {
            return numbers;
        }
        let [now, least, most] =
            ["aria-valuenow", "aria-valuemin", "aria-valuemax"].map(|name| self.attrs.number(name));
        let from = least.unwrap_or(0.0);
        let to = most.unwrap_or(100.0);
        let step = None;
        let missing = match self.role {
            Role::ProgressIndicator => None,
            Role::Meter => Some(from),
            Role::ScrollBar | Role::Slider => Some(from + (to - from) / 2.0),
            Role::Splitter if self.is_focusable() => Some(from + (to - from) / 2.0),
            _ => {
                return Numbers {
                    now,
                    least,
                    most,
                    step,
                };
            },
        };
        Numbers {
            now: now.or(missing).map(|now| now.max(from).min(to)),
            least: Some(from),
            most: Some(to),
            step,
        }
    }
}
