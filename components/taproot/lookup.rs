use super::*;
use document_session_api::{DocumentA11yNode, DocumentA11yProjection, DocumentA11yRole};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticTarget {
    Dom(NodeId),
    Contributed(u64),
}

pub struct SemanticNode<'a> {
    pub target: SemanticTarget,
    pub role: Option<&'static str>,
    pub name: Option<&'a str>,
    pub hidden: bool,
    pub authored_key: Option<&'a str>,
    pub opaque_address: Option<&'a str>,
    /// Nodes come in reading order: those after this one that lie deeper are in it.
    pub depth: usize,
    pub state: SemanticState<'a>,
}

/// What is published of a node's state. None is for what a node of its kind doesn't have.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SemanticState<'a> {
    pub checked: Option<Toggled>,
    pub pressed: Option<Toggled>,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    pub disabled: bool,
    pub read_only: bool,
    pub takes_text: bool,
    pub focused: bool,
    /// Counted from 1.
    pub level: Option<usize>,
    pub value: Option<&'a str>,
    pub number: Option<f64>,
}

impl<'a> SemanticState<'a> {
    pub fn of_document(node: &'a DocumentA11yNode) -> Self {
        let state = &node.state;
        let checked = state
            .checked
            .map(|on| if on { Toggled::On } else { Toggled::Off });
        let toggled = state.toggled.or(checked);
        let is_button = node.role == DocumentA11yRole::Button;
        let level = match node.role {
            DocumentA11yRole::Heading { level } => Some(u32::from(level)),
            _ => node.set.level,
        };
        Self {
            checked: toggled.filter(|_| !is_button),
            pressed: toggled.filter(|_| is_button),
            selected: state.selected,
            expanded: state.expanded,
            disabled: state.disabled,
            read_only: state.read_only,
            takes_text: state.editable,
            focused: state.focused,
            level: level.filter(|level| *level > 0).map(|level| level as usize),
            value: node.value.as_deref(),
            number: node.numeric_value,
        }
    }

    #[cfg(feature = "accesskit")]
    pub fn of_accesskit(node: &'a accesskit::Node, focused: bool) -> Self {
        use accesskit::{Action, Role};
        let toggled = node.toggled().map(|toggled| match toggled {
            accesskit::Toggled::True => Toggled::On,
            accesskit::Toggled::False => Toggled::Off,
            accesskit::Toggled::Mixed => Toggled::Mixed,
        });
        let role = node.role();
        let is_button = role == Role::Button;
        let is_field = matches!(
            role,
            Role::TextInput | Role::MultilineTextInput | Role::PasswordInput | Role::SearchInput
        );
        let selects = node.supports_action(Action::SetTextSelection);
        Self {
            checked: toggled.filter(|_| !is_button),
            pressed: toggled.filter(|_| is_button),
            selected: node.is_selected(),
            expanded: node.is_expanded(),
            disabled: node.is_disabled(),
            read_only: node.is_read_only(),
            takes_text: is_field || selects,
            focused,
            level: node.level().map(|level| level + 1),
            value: node.value(),
            number: node.numeric_value(),
        }
    }
}

pub trait SemanticLookup {
    fn nodes(&self) -> Vec<SemanticNode<'_>>;
}

pub fn matching_with_lookup(
    dom: &ScriptedDom,
    sel: &Selector,
    lookup: &impl SemanticLookup,
) -> Vec<SemanticTarget> {
    matching_nodes(dom, sel, lookup, false)
}

pub fn matching_prefer_exact_with_lookup(
    dom: &ScriptedDom,
    sel: &Selector,
    lookup: &impl SemanticLookup,
) -> Vec<SemanticTarget> {
    matching_nodes(dom, sel, lookup, true)
}

fn matching_nodes(
    dom: &ScriptedDom,
    sel: &Selector,
    lookup: &impl SemanticLookup,
    prefer_exact: bool,
) -> Vec<SemanticTarget> {
    if matches!(sel.matcher, Match::Class(_)) {
        return matching_classes(dom, sel)
            .into_iter()
            .map(SemanticTarget::Dom)
            .collect();
    }
    let nodes = lookup.nodes();
    let matched: Vec<_> = nodes
        .iter()
        .filter(|node| {
            !node.hidden
                && sel.matches_semantics(node.role, node.name, node.authored_key)
                && sel
                    .attr
                    .as_ref()
                    .is_none_or(|(name, value)| match node.target {
                        SemanticTarget::Dom(node) => {
                            attr(dom, node, name).is_some_and(|s| s.contains(value))
                        },
                        SemanticTarget::Contributed(_) => false,
                    })
        })
        .collect();
    let exact = prefer_exact
        && sel.text.as_ref().is_some_and(|text| {
            !text.is_empty() && matched.iter().any(|node| node.name == Some(text.as_str()))
        });
    matched
        .into_iter()
        .filter(|node| !exact || node.name == sel.text.as_deref())
        .map(|node| node.target)
        .collect()
}

pub struct DocumentLookup<'a> {
    dom: &'a ScriptedDom,
    projection: &'a DocumentA11yProjection,
}
impl<'a> DocumentLookup<'a> {
    pub fn new(dom: &'a ScriptedDom, projection: &'a DocumentA11yProjection) -> Self {
        Self { dom, projection }
    }
}
impl SemanticLookup for DocumentLookup<'_> {
    fn nodes(&self) -> Vec<SemanticNode<'_>> {
        let nodes: BTreeMap<_, _> = self
            .projection
            .nodes()
            .iter()
            .map(|n| (n.id.get(), n))
            .collect();
        let mut pending = vec![(self.dom.document(), 0)];
        let mut result = Vec::new();
        while let Some((node, depth)) = pending.pop() {
            if let Some(semantic) = nodes.get(&self.dom.opaque_id(node)) {
                result.push(SemanticNode {
                    target: SemanticTarget::Dom(node),
                    role: semantic.role.token(),
                    name: semantic.name.as_deref(),
                    hidden: semantic.state.hidden,
                    authored_key: ["data-key", "data-tabkey", "id"]
                        .into_iter()
                        .find_map(|name| {
                            let (namespace, local) = ns_local(name);
                            self.dom
                                .attribute(node, &namespace, &local)
                                .filter(|key| !key.is_empty())
                        }),
                    opaque_address: None,
                    depth,
                    state: SemanticState::of_document(semantic),
                });
            }
            let children: Vec<_> = self.dom.flat_children(node).collect();
            pending.extend(children.into_iter().rev().map(|child| (child, depth + 1)));
        }
        result
    }
}

#[cfg(feature = "accesskit")]
pub struct AccessKitLookup<'a, F> {
    tree: &'a accesskit::TreeUpdate,
    dom_target: F,
    authored_key: Option<&'a dyn Fn(u64) -> Option<&'a str>>,
}
#[cfg(feature = "accesskit")]
impl<'a, F: Fn(u64) -> Option<NodeId>> AccessKitLookup<'a, F> {
    pub fn new(tree: &'a accesskit::TreeUpdate, dom_target: F) -> Self {
        Self {
            tree,
            dom_target,
            authored_key: None,
        }
    }

    pub fn with_authored_keys(mut self, keys: &'a dyn Fn(u64) -> Option<&'a str>) -> Self {
        self.authored_key = Some(keys);
        self
    }
}
#[cfg(feature = "accesskit")]
impl<F: Fn(u64) -> Option<NodeId>> SemanticLookup for AccessKitLookup<'_, F> {
    fn nodes(&self) -> Vec<SemanticNode<'_>> {
        let nodes: BTreeMap<_, _> = self.tree.nodes.iter().map(|(id, n)| (*id, n)).collect();
        let root = self.tree.tree.iter();
        let mut pending: Vec<_> = root.map(|tree| (tree.root, 0)).collect();
        let mut seen = std::collections::BTreeSet::new();
        let mut result = Vec::new();
        while let Some((id, depth)) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(node) = nodes.get(&id) else {
                continue;
            };
            if node.is_hidden() {
                continue;
            }
            result.push(SemanticNode {
                target: (self.dom_target)(id.0)
                    .map_or(SemanticTarget::Contributed(id.0), SemanticTarget::Dom),
                role: document_session_api::a11y::accesskit_role_token(node.role()),
                name: document_session_api::a11y::accesskit_name(node),
                hidden: false,
                authored_key: self.authored_key.and_then(|key| key(id.0)),
                opaque_address: None,
                depth,
                state: SemanticState::of_accesskit(node, self.tree.focus == id),
            });
            let children = node.children().iter().rev();
            pending.extend(children.map(|child| (*child, depth + 1)));
        }
        result
    }
}
