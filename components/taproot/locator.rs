//! Names a control by what is published of it: its role, its name and its state.
//!
//! A script writes `button "Save" [disabled] in dialog "Settings"`. A name in quotes is the whole
//! name, `~"save"` a part of it in any case. What stands in brackets has to be so: `[checked]`,
//! `[checked=mixed]`, `[pressed]`, `[selected=false]`, `[expanded]`, `[disabled]`, `[focused]`,
//! `[level=2]`, `[value="Medium"]`, `[key=save]`. `[nth=2]` takes the second that fits.
use std::borrow::Cow;
use std::fmt::{self, Display, Formatter};

use document_session_api::DocumentA11yRole;

use crate::{SemanticNode, SemanticState, Toggled};

mod parse;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameMatch {
    /// Ignores case.
    Contains(String),
    Exact(String),
}

/// What has to be published of a control's state. What isn't named can be anything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StateFilter {
    pub checked: Option<Toggled>,
    pub pressed: Option<Toggled>,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    pub disabled: Option<bool>,
    pub focused: Option<bool>,
    pub level: Option<usize>,
    pub value: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Locator {
    pub surface: Option<String>,
    pub role: Option<String>,
    pub name: Option<NameMatch>,
    pub key: Option<String>,
    pub states: StateFilter,
    pub within: Option<Box<Locator>>,
    /// Which of those that fit, counted from 1 in reading order.
    pub nth: Option<usize>,
}

/// Without white space around it, and with a single space where there is more.
fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl NameMatch {
    fn fits(&self, name: &str) -> bool {
        match self {
            Self::Contains(part) => {
                let (name, part) = (plain(name).to_lowercase(), plain(part).to_lowercase());
                name.contains(&part)
            },
            Self::Exact(whole) => plain(name) == plain(whole),
        }
    }

    fn text(&self) -> &str {
        match self {
            Self::Contains(text) | Self::Exact(text) => text,
        }
    }
}

impl StateFilter {
    fn fits(&self, state: &SemanticState<'_>) -> bool {
        fn so<T: PartialEq>(wanted: Option<T>, is: Option<T>) -> bool {
            wanted.is_none() || wanted == is
        }
        so(self.checked, state.checked)
            && so(self.pressed, state.pressed)
            && so(self.selected, state.selected)
            && so(self.expanded, state.expanded)
            && so(self.disabled, Some(state.disabled))
            && so(self.focused, Some(state.focused))
            && so(self.level, state.level)
            && self.value.as_deref().is_none_or(|value| {
                let number = || {
                    state
                        .number
                        .is_some_and(|number| value.parse() == Ok(number))
                };
                state.value.map(plain) == Some(plain(value)) || number()
            })
    }
}

/// Whether two names stand for the same role. ARIA has two for some.
pub(crate) fn is_role(role: &str, wanted: &str) -> bool {
    role == wanted || matches!((role, wanted), ("img", "image") | ("cell", "gridcell"))
}

/// The roles that aren't named by what is in them, and say it all the same.
const SAY_THEIR_CONTENTS: [&str; 17] = [
    "alert",
    "blockquote",
    "caption",
    "code",
    "comment",
    "definition",
    "deletion",
    "emphasis",
    "insertion",
    "listitem",
    "log",
    "note",
    "paragraph",
    "status",
    "strong",
    "term",
    "time",
];

/// What a node is called, or else what is said in it where that is what it is there for.
fn called<'a>(nodes: &[SemanticNode<'a>], at: usize) -> Cow<'a, str> {
    let node = &nodes[at];
    if let Some(name) = node.name.filter(|name| !name.trim().is_empty()) {
        return Cow::Borrowed(name);
    }
    if !node
        .role
        .is_some_and(|role| SAY_THEIR_CONTENTS.contains(&role))
    {
        return Cow::Borrowed("");
    }
    let words = below(nodes, at).filter(|inner| inner.role == Some("label"));
    Cow::Owned(
        words
            .filter_map(|word| word.name)
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// What lies in a node, in reading order.
pub(crate) fn below<'n, 'a>(
    nodes: &'n [SemanticNode<'a>],
    at: usize,
) -> impl Iterator<Item = &'n SemanticNode<'a>> {
    let depth = nodes[at].depth;
    let after = nodes[at + 1..].iter();
    after.take_while(move |node| node.depth > depth)
}

impl Locator {
    pub fn role(role: impl Into<String>) -> Self {
        Self {
            role: Some(role.into()),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn named(self, name: impl Into<String>) -> Self {
        Self {
            name: Some(NameMatch::Exact(name.into())),
            ..self
        }
    }

    #[must_use]
    pub fn within(self, outer: Self) -> Self {
        Self {
            within: Some(Box::new(outer)),
            ..self
        }
    }

    /// All that fit, in reading order.
    pub fn all(&self, nodes: &[SemanticNode<'_>]) -> Vec<usize> {
        let scope = self.within.as_deref().map(|outer| {
            let mut inside = vec![false; nodes.len()];
            for at in outer.all(nodes) {
                let held = below(nodes, at).count();
                inside[at + 1..=at + held].fill(true);
            }
            inside
        });
        let fits = (0..nodes.len())
            .filter(|at| scope.as_ref().is_none_or(|inside| inside[*at]) && self.fits(nodes, *at));
        match self.nth {
            Some(nth) => fits.skip(nth.saturating_sub(1)).take(1).collect(),
            None => fits.collect(),
        }
    }

    fn fits(&self, nodes: &[SemanticNode<'_>], at: usize) -> bool {
        let node = &nodes[at];
        let role = |wanted: &str| node.role.is_some_and(|role| is_role(role, wanted));
        !node.hidden
            && self.role.as_deref().is_none_or(role)
            && self
                .key
                .as_deref()
                .is_none_or(|key| node.authored_key == Some(key))
            && self.states.fits(&node.state)
            && self
                .name
                .as_ref()
                .is_none_or(|name| name.fits(&called(nodes, at)))
    }

    /// How close a node comes, for saying what there is instead: a better guess is higher, and
    /// 0 is none.
    pub(crate) fn nearness(&self, nodes: &[SemanticNode<'_>], at: usize) -> u32 {
        let node = &nodes[at];
        let Some(role) = node.role.filter(|role| !node.hidden && *role != "label") else {
            return 0;
        };
        let same_role = self
            .role
            .as_deref()
            .is_some_and(|wanted| is_role(role, wanted));
        let named = self.name.as_ref().map_or(0, |wanted| {
            let (name, wanted) = (
                called(nodes, at).to_lowercase(),
                wanted.text().to_lowercase(),
            );
            let shares = |word: &str| name.split_whitespace().any(|known| known == word);
            match () {
                _ if name.trim().is_empty() || wanted.trim().is_empty() => 0,
                _ if plain(&name) == plain(&wanted) => 6,
                _ if name.contains(&wanted) || wanted.contains(&name) => 4,
                _ if wanted.split_whitespace().any(shares) => 2,
                _ => 0,
            }
        });
        match (same_role, named) {
            (true, named) => named + 1,
            (false, named) if named >= 4 => named - 2,
            _ => 0,
        }
    }
}

/// A node by its role and name.
fn said(nodes: &[SemanticNode<'_>], at: usize) -> String {
    let name = called(nodes, at);
    let role = nodes[at].role.unwrap_or("something");
    match name.trim().is_empty() {
        true => role.to_owned(),
        false => format!("{role} {}", quoted(&plain(&name))),
    }
}

/// A node by its role, its name and the states that set it apart.
fn said_with_state(nodes: &[SemanticNode<'_>], at: usize) -> String {
    let state = &nodes[at].state;
    let mut marks = String::new();
    for (word, toggled) in [("checked", state.checked), ("pressed", state.pressed)] {
        marks += &match toggled {
            Some(Toggled::On) => format!(" [{word}]"),
            Some(Toggled::Mixed) => format!(" [{word}=mixed]"),
            Some(Toggled::Off) | None => String::new(),
        };
    }
    for (word, is) in [
        ("selected", state.selected == Some(true)),
        ("expanded", state.expanded == Some(true)),
        ("disabled", state.disabled),
    ] {
        if is {
            marks += &format!(" [{word}]");
        }
    }
    said(nodes, at) + &marks
}

/// A node as a script would name it, with what holds it.
pub(crate) fn describe(nodes: &[SemanticNode<'_>], at: usize) -> String {
    let mut depth = nodes[at].depth;
    let holder = (0..at).rev().find(|&outer| {
        let holds = nodes[outer].depth < depth;
        depth = depth.min(nodes[outer].depth);
        holds && nodes[outer].role.is_some() && !called(nodes, outer).trim().is_empty()
    });
    let holder = holder.map_or_else(String::new, |outer| format!(" in {}", said(nodes, outer)));
    said_with_state(nodes, at) + &holder
}

/// All that has a role, one line each and further in the deeper it lies. What a control holds as
/// its value isn't there, because someone may have typed it.
pub(crate) fn outline(nodes: &[SemanticNode<'_>]) -> Vec<String> {
    let mut open: Vec<usize> = Vec::new();
    let mut lines = Vec::new();
    for (at, node) in nodes.iter().enumerate() {
        open.retain(|depth| *depth < node.depth);
        if node.hidden || node.role.is_none() {
            continue;
        }
        let indent = "  ".repeat(open.len());
        lines.push(indent + &said_with_state(nodes, at));
        open.push(node.depth);
    }
    lines
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Whether a role with this name can be published.
fn is_known(role: &str) -> bool {
    DocumentA11yRole::from_aria(role).is_some()
        || matches!(
            role,
            "label"
                | "text"
                | "window"
                | "graphics-document"
                | "graphics-object"
                | "graphics-symbol"
        )
}

impl Display for Locator {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        parts.extend(
            self.surface
                .iter()
                .map(|surface| format!("surface:{surface}")),
        );
        parts.extend(self.role.clone());
        parts.extend(self.name.iter().map(|name| match name {
            NameMatch::Exact(name) => quoted(name),
            NameMatch::Contains(name) => format!("~{}", quoted(name)),
        }));
        let toggled = |is: &Toggled| match is {
            Toggled::On => "",
            Toggled::Off => "=false",
            Toggled::Mixed => "=mixed",
        };
        let on = |is: &bool| if *is { "" } else { "=false" };
        let states = &self.states;
        let marks = [
            states
                .checked
                .as_ref()
                .map(|is| format!("[checked{}]", toggled(is))),
            states
                .pressed
                .as_ref()
                .map(|is| format!("[pressed{}]", toggled(is))),
            states
                .selected
                .as_ref()
                .map(|is| format!("[selected{}]", on(is))),
            states
                .expanded
                .as_ref()
                .map(|is| format!("[expanded{}]", on(is))),
            states
                .disabled
                .as_ref()
                .map(|is| format!("[disabled{}]", on(is))),
            states
                .focused
                .as_ref()
                .map(|is| format!("[focused{}]", on(is))),
            states.level.map(|level| format!("[level={level}]")),
            states
                .value
                .as_ref()
                .map(|value| format!("[value={}]", quoted(value))),
            self.key
                .as_ref()
                .map(|key| format!("[key={}]", quoted(key))),
            self.nth.map(|nth| format!("[nth={nth}]")),
        ];
        parts.extend(marks.into_iter().flatten());
        write!(f, "{}", parts.join(" "))?;
        match &self.within {
            Some(outer) => write!(f, " in {outer}"),
            None => Ok(()),
        }
    }
}
