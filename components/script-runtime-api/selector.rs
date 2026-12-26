use cadency::{AttrOperation, CaseSensitivity, Element, NamespaceConstraint, SelectorList};
use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind, PageFocus};
use livery::selector::{PseudoClass, StatePseudoClass};

/// What a page's selectors can ask about its elements that its document does not say.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PageStates<Id> {
    pub focus: PageFocus<Id>,
    /// What the fragment of the page's address points to.
    pub target: Option<Id>,
}

impl<Id> Default for PageStates<Id> {
    fn default() -> Self {
        Self {
            focus: PageFocus::default(),
            target: None,
        }
    }
}

pub trait SelectorDom: LayoutDom {
    fn query_name(&self, id: Self::NodeId) -> Option<&layout_dom_api::QualName>;
    fn query_attrs(
        &self,
        id: Self::NodeId,
    ) -> impl Iterator<Item = layout_dom_api::AttributeView<'_>>;
    fn query_attr(&self, id: Self::NodeId, ns: &Namespace, local: &LocalName) -> Option<&str>;
}

impl SelectorDom for genet_scripted_dom::ScriptedDom {
    fn query_name(&self, id: Self::NodeId) -> Option<&layout_dom_api::QualName> {
        self.qualified_node_name_key(id)
    }
    fn query_attrs(
        &self,
        id: Self::NodeId,
    ) -> impl Iterator<Item = layout_dom_api::AttributeView<'_>> {
        self.attribute_keys(id)
    }
    fn query_attr(&self, id: Self::NodeId, ns: &Namespace, local: &LocalName) -> Option<&str> {
        self.attribute_key(id, ns, local)
    }
}

pub type Selectors = SelectorList<PseudoClass>;

pub fn parse(input: &str) -> Result<Selectors, cadency::ParseError> {
    Selectors::parse(input)
}

fn scope_element<D: SelectorDom>(dom: &D, scope: D::NodeId) -> Option<D::NodeId> {
    match dom.kind(scope) {
        NodeKind::Element => Some(scope),
        NodeKind::Document => dom.dom_children(scope).find(|&id| dom.element_name(id).is_some()),
        _ => None,
    }
}

pub fn matches<D: SelectorDom>(
    selectors: &Selectors,
    dom: &D,
    states: &PageStates<D::NodeId>,
    node: D::NodeId,
    html_document: bool,
) -> bool {
    let element = DomElement {
        dom,
        states,
        id: node,
        html_document,
    };
    selectors.matches_scoped(&element, None, Some(&element))
}

pub fn closest<D: SelectorDom>(
    selectors: &Selectors,
    dom: &D,
    states: &PageStates<D::NodeId>,
    node: D::NodeId,
    html_document: bool,
) -> Option<D::NodeId> {
    let element = |id| DomElement {
        dom,
        states,
        id,
        html_document,
    };
    let scope = element(node);
    let mut at = Some(node);
    while let Some(id) = at {
        if dom.element_name(id).is_some()
            && selectors.matches_scoped(&element(id), None, Some(&scope))
        {
            return Some(id);
        }
        at = dom.parent(id);
    }
    None
}

pub fn query_all<D: SelectorDom>(
    selectors: &Selectors,
    dom: &D,
    states: &PageStates<D::NodeId>,
    scope: D::NodeId,
    html_document: bool,
) -> Vec<D::NodeId> {
    let element = |id| DomElement {
        dom,
        states,
        id,
        html_document,
    };
    let scope_element = scope_element(dom, scope).map(element);
    let mut out = Vec::new();
    let mut stack: Vec<_> = dom.dom_children(scope).collect();
    stack.reverse();
    while let Some(id) = stack.pop() {
        if dom.element_name(id).is_some()
            && selectors.matches_scoped(&element(id), None, scope_element.as_ref())
        {
            out.push(id);
        }
        let children: Vec<_> = dom.dom_children(id).collect();
        stack.extend(children.into_iter().rev());
    }
    out
}

pub fn query_first<D: SelectorDom>(
    selectors: &Selectors,
    dom: &D,
    states: &PageStates<D::NodeId>,
    scope: D::NodeId,
    html_document: bool,
) -> Option<D::NodeId> {
    let element = |id| DomElement {
        dom,
        states,
        id,
        html_document,
    };
    let scope_element = scope_element(dom, scope).map(element);
    let mut stack: Vec<_> = dom.dom_children(scope).collect();
    stack.reverse();
    while let Some(id) = stack.pop() {
        if dom.element_name(id).is_some()
            && selectors.matches_scoped(&element(id), None, scope_element.as_ref())
        {
            return Some(id);
        }
        let children: Vec<_> = dom.dom_children(id).collect();
        stack.extend(children.into_iter().rev());
    }
    None
}

struct DomElement<'a, D: SelectorDom> {
    dom: &'a D,
    states: &'a PageStates<D::NodeId>,
    id: D::NodeId,
    html_document: bool,
}

impl<D: SelectorDom> Clone for DomElement<'_, D> {
    fn clone(&self) -> Self {
        Self { ..*self }
    }
}

impl<D: SelectorDom> Element for DomElement<'_, D> {
    type PseudoClass = PseudoClass;

    fn is_same(&self, other: &Self) -> bool { self.id == other.id }
    fn parent_element(&self) -> Option<Self> {
        let id = self.dom.parent(self.id)?;
        self.dom.element_name(id).map(|_| Self { id, ..self.clone() })
    }
    fn prev_sibling_element(&self) -> Option<Self> {
        let mut id = self.dom.prev_sibling(self.id);
        while let Some(sibling) = id {
            if self.dom.element_name(sibling).is_some() {
                return Some(Self { id: sibling, ..self.clone() });
            }
            id = self.dom.prev_sibling(sibling);
        }
        None
    }
    fn next_sibling_element(&self) -> Option<Self> {
        let mut id = self.dom.next_sibling(self.id);
        while let Some(sibling) = id {
            if self.dom.element_name(sibling).is_some() {
                return Some(Self { id: sibling, ..self.clone() });
            }
            id = self.dom.next_sibling(sibling);
        }
        None
    }
    fn first_child_element(&self) -> Option<Self> {
        self.dom
            .dom_children(self.id)
            .find(|child| self.dom.element_name(*child).is_some())
            .map(|id| Self { id, ..self.clone() })
    }
    fn is_root(&self) -> bool {
        self.dom.parent(self.id).is_none_or(|parent| self.dom.kind(parent) == NodeKind::Document)
    }
    fn is_empty(&self) -> bool {
        !self.dom.dom_children(self.id).any(|id| {
            self.dom.element_name(id).is_some()
                || matches!(self.dom.kind(id), NodeKind::Text | NodeKind::CdataSection)
                    && self.dom.text(id).is_some_and(|text| !text.is_empty())
        })
    }
    fn is_html_element_in_html_document(&self) -> bool {
        self.html_document && self.dom.element_name(self.id)
            .is_some_and(|name| name.ns.as_str() == "http://www.w3.org/1999/xhtml")
    }
    fn has_local_name(&self, name: &str) -> bool {
        let key = genet_scripted_dom::fragment_strings::scalar_key(name);
        self.dom.query_name(self.id).is_some_and(|q| {
            if self.is_html_element_in_html_document() {
                q.local.as_str().eq_ignore_ascii_case(key.as_ref())
            } else {
                q.local.as_str() == key.as_ref()
            }
        })
    }
    fn has_namespace(&self, url: &str) -> bool {
        self.dom.query_name(self.id).is_some_and(|q| {
            q.ns.as_str() == genet_scripted_dom::fragment_strings::scalar_key(url).as_ref()
        })
    }
    fn is_same_type(&self, other: &Self) -> bool {
        match (self.dom.query_name(self.id), self.dom.query_name(other.id)) {
            (Some(a), Some(b)) => a.ns.as_str() == b.ns.as_str() && if self.is_html_element_in_html_document() {
                a.local.as_str().eq_ignore_ascii_case(b.local.as_str())
            } else {
                a.local.as_str() == b.local.as_str()
            },
            _ => false,
        }
    }
    fn has_id(&self, id: &str, case: CaseSensitivity) -> bool {
        self.dom
            .query_attr(self.id, &Namespace::from(""), &LocalName::from("id"))
            .is_some_and(|value| {
                case.eq(value, &genet_scripted_dom::fragment_strings::scalar_key(id))
            })
    }
    fn has_class(&self, class: &str, case: CaseSensitivity) -> bool {
        self.dom
            .query_attr(self.id, &Namespace::from(""), &LocalName::from("class"))
            .is_some_and(|value| {
                value.split([' ', '\t', '\n', '\r', '\x0c']).any(|token| {
                    case.eq(
                        token,
                        &genet_scripted_dom::fragment_strings::scalar_key(class),
                    )
                })
            })
    }
    fn attr_matches(
        &self,
        namespace: &NamespaceConstraint<'_>,
        local_name: &str,
        operation: &AttrOperation<'_>,
    ) -> bool {
        let name_key = genet_scripted_dom::fragment_strings::scalar_key(local_name);
        let local_name = name_key.as_ref();
        self.dom.query_attrs(self.id).any(|attr| {
            let name = attr.name;
            let namespace_matches = match namespace {
                NamespaceConstraint::Any => true,
                NamespaceConstraint::Specific(ns) => name.ns.as_str() == genet_scripted_dom::fragment_strings::scalar_key(ns).as_ref(),
            };
            let local_matches = if self.is_html_element_in_html_document() && name.ns.as_str().is_empty() {
                name.local.as_str().eq_ignore_ascii_case(local_name)
            } else {
                name.local.as_str() == local_name
            };
            namespace_matches && local_matches && attribute_matches_key(operation, attr.value)
        })
    }
    fn matches_pseudo_class(&self, pseudo: &PseudoClass) -> bool {
        let focus = &self.states.focus;
        pseudo.matches(self.dom, self.id, |state| match state {
            StatePseudoClass::Focus => focus.has(self.id),
            StatePseudoClass::FocusVisible => focus.shows(self.id),
            StatePseudoClass::FocusWithin => focus.is_within(self.id),
            StatePseudoClass::Target => self.states.target == Some(self.id),
            StatePseudoClass::Hover | StatePseudoClass::Active => false,
        })
    }
    fn parent_node_is_shadow_root(&self) -> bool {
        self.dom.parent(self.id).is_some_and(|parent| self.dom.kind(parent) == NodeKind::ShadowRoot)
    }
    fn containing_shadow_host(&self) -> Option<Self> {
        let root = self.dom.containing_shadow_root(self.id)?;
        let id = self.dom.shadow_host(root)?;
        Some(Self { id, ..self.clone() })
    }
}

fn attribute_matches_key(operation: &AttrOperation<'_>, key: &str) -> bool {
    use cadency::{AttrOperator, CaseSensitivity};
    if !key.contains('\u{e000}') {
        return operation.eval_str(key);
    }
    let data = genet_scripted_dom::CharacterData::from_key(key);
    let Some(units) = data.non_scalar_units() else {
        return operation.eval_str(data.scalar_text());
    };
    let AttrOperation::WithValue {
        operator,
        case_sensitivity,
        value,
    } = *operation
    else {
        return true;
    };
    let needle: Vec<_> = value.encode_utf16().collect();
    let equal = |left: &[u16], right: &[u16]| {
        left.len() == right.len()
            && left.iter().zip(right).all(|(&a, &b)| {
                a == b
                    || case_sensitivity == CaseSensitivity::AsciiCaseInsensitive
                        && a <= 0x7f
                        && b <= 0x7f
                        && (a as u8).eq_ignore_ascii_case(&(b as u8))
            })
    };
    let prefix = units
        .get(..needle.len())
        .is_some_and(|part| equal(part, &needle));
    match operator {
        AttrOperator::Equal => equal(units, &needle),
        AttrOperator::DashMatch => {
            equal(units, &needle) || prefix && units.get(needle.len()) == Some(&45)
        },
        _ if needle.is_empty() => false,
        AttrOperator::Prefix => prefix,
        AttrOperator::Suffix => {
            units.len() >= needle.len() && equal(&units[units.len() - needle.len()..], &needle)
        },
        AttrOperator::Substring => units.windows(needle.len()).any(|part| equal(part, &needle)),
        AttrOperator::Includes => units
            .split(|c| matches!(c, 9 | 10 | 12 | 13 | 32))
            .any(|part| equal(part, &needle)),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use genet_scripted_dom::{NodeId, ScriptedDom};
    use layout_dom_api::{AttributeView, LayoutDomMut, QualName};

    use super::*;

    struct CountingDom {
        dom: ScriptedDom,
        child_walks: Cell<usize>,
    }

    impl LayoutDom for CountingDom {
        type NodeId = NodeId;

        fn document(&self) -> NodeId { self.dom.document() }
        fn parent(&self, id: NodeId) -> Option<NodeId> { self.dom.parent(id) }
        fn prev_sibling(&self, id: NodeId) -> Option<NodeId> { self.dom.prev_sibling(id) }
        fn next_sibling(&self, id: NodeId) -> Option<NodeId> { self.dom.next_sibling(id) }
        fn dom_children(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
            self.child_walks.set(self.child_walks.get() + 1);
            self.dom.dom_children(id)
        }
        fn kind(&self, id: NodeId) -> NodeKind { self.dom.kind(id) }
        fn element_name(&self, id: NodeId) -> Option<&QualName> { self.dom.element_name(id) }
        fn attribute(&self, id: NodeId, ns: &Namespace, local: &LocalName) -> Option<&str> {
            self.dom.attribute(id, ns, local)
        }
        fn attributes(&self, id: NodeId) -> impl Iterator<Item = AttributeView<'_>> + '_ {
            self.dom.attributes(id)
        }
        fn text(&self, id: NodeId) -> Option<&str> { self.dom.text(id) }
    }

    impl SelectorDom for CountingDom {
        fn query_name(&self, id: NodeId) -> Option<&QualName> {
            self.dom.qualified_node_name_key(id)
        }
        fn query_attrs(
            &self,
            id: NodeId,
        ) -> impl Iterator<Item = layout_dom_api::AttributeView<'_>> {
            self.dom.attribute_keys(id)
        }
        fn query_attr(&self, id: NodeId, ns: &Namespace, local: &LocalName) -> Option<&str> {
            self.dom.attribute_key(id, ns, local)
        }
    }

    #[test]
    fn all_matching_query_walks_each_node_once() {
        let mut dom = ScriptedDom::new();
        let body = dom.create_element(QualName::new(
            None,
            Namespace::from("http://www.w3.org/1999/xhtml"),
            LocalName::from("body"),
        ));
        let document = dom.document();
        dom.append_child(document, body);
        dom.set_inner_html(body, &"<i></i>".repeat(500));
        let counted = CountingDom { dom, child_walks: Cell::new(0) };
        let selectors = parse("i").expect("selector");
        let matched = query_all(&selectors, &counted, &PageStates::default(), body, true);
        assert_eq!(matched.len(), 500);
        assert_eq!(counted.child_walks.get(), 501);
    }
}
