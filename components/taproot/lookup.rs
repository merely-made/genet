use super::*;
use document_session_api::DocumentA11yProjection;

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
        let mut pending = vec![self.dom.document()];
        let mut result = Vec::new();
        while let Some(node) = pending.pop() {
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
                });
            }
            let children: Vec<_> = self.dom.flat_children(node).collect();
            pending.extend(children.into_iter().rev());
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
        let mut pending: Vec<_> = self.tree.tree.iter().map(|tree| tree.root).collect();
        let mut seen = std::collections::BTreeSet::new();
        let mut result = Vec::new();
        while let Some(id) = pending.pop() {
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
            });
            pending.extend(node.children().iter().rev().copied());
        }
        result
    }
}
