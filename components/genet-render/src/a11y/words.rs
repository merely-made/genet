//! Words that no element says. Assistive technology leaves out an element that only holds others,
//! and with it what it is called.
use std::cell::OnceCell;
use std::collections::HashMap;
use std::hash::Hash;

use document_session_api::{DocumentA11yBounds, DocumentA11yNode, DocumentA11yRole as Role};
use genet_livery::{DisplayInside, DisplayOutside, LiveryLayout, TextCluster};
use layout_dom_api::{LayoutDom, NodeKind, flat_parent};

use super::attributes::{Attributes, aria_true, flat};
use super::element::{Around, Said};
use super::pass::{AncestorScroll, Pass, around_both};
use super::{document_role, neutral_node_id};

/// Spaces that `char::is_whitespace` doesn't know.
const UNSEEN: [char; 5] = ['\u{200b}', '\u{200c}', '\u{200d}', '\u{2060}', '\u{feff}'];

pub(super) fn says_something(text: &str) -> bool {
    text.chars()
        .any(|c| !c.is_whitespace() && !UNSEEN.contains(&c))
}

/// Where the text nodes are painted, found when the first one is asked for.
pub(super) struct WordBoxes<Id>(OnceCell<HashMap<Id, DocumentA11yBounds>>);

impl<Id> Default for WordBoxes<Id> {
    fn default() -> Self {
        Self(OnceCell::new())
    }
}

impl<Id: Copy + Eq + Hash> WordBoxes<Id> {
    pub(super) fn of<D: LayoutDom<NodeId = Id>>(
        &self,
        dom: &D,
        fragments: &LiveryLayout<Id>,
        node: Id,
    ) -> Option<DocumentA11yBounds> {
        if !dom.kind(node).is_text() {
            return None;
        }
        let boxes = self.0.get_or_init(|| {
            let mut boxes = HashMap::new();
            for TextCluster { node, rect, .. } in fragments.text_clusters() {
                let bounds = DocumentA11yBounds {
                    x: rect.x,
                    y: rect.y,
                    width: rect.width,
                    height: rect.height,
                };
                boxes
                    .entry(node)
                    .and_modify(|all| *all = around_both(*all, bounds))
                    .or_insert(bounds);
            }
            boxes
        });
        boxes.get(&node).copied()
    }
}

impl<D> Pass<'_, D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    /// Whether a text node is published by itself: nothing around it says it.
    pub(super) fn is_word(&self, node: D::NodeId, around: Around) -> bool {
        around.words == Said::ByNobody
            && self.dom.text(node).is_some_and(says_something)
            && self.fragments.get(node).is_some()
            && self
                .holder(node)
                .is_none_or(|holder| self.names.rendered(holder))
    }

    fn holder(&self, node: D::NodeId) -> Option<D::NodeId> {
        let mut at = flat_parent(self.dom, node);
        while let Some(root) = at.filter(|at| self.dom.kind(*at).is_document_fragment()) {
            at = flat_parent(self.dom, root);
        }
        at
    }

    pub(super) fn words(
        &self,
        node: D::NodeId,
        scroll: AncestorScroll,
        around: Around,
    ) -> Option<DocumentA11yNode> {
        self.is_word(node, around).then(|| DocumentA11yNode {
            name: self.dom.text(node).map(flat),
            bounds: self.bounds(node, scroll),
            ..DocumentA11yNode::new(neutral_node_id(self.dom, node), Role::Label)
        })
    }

    /// Whether an element without a role is one line of words, however they are marked up. It is
    /// read as a whole then.
    pub(super) fn is_a_line_of_words(&self, node: D::NodeId, around: Around) -> bool {
        self.dom.kind(node) == NodeKind::Element
            && around.words == Said::ByNobody
            && self.names.has_direct_text(node)
            && self.holds_only_words(node)
    }

    fn holds_only_words(&self, node: D::NodeId) -> bool {
        self.dom.flat_children(node).all(|child| {
            if self.dom.kind(child) != NodeKind::Element
                || aria_true(self.dom, child, "aria-hidden")
            {
                return true;
            }
            if !self.projected(child) {
                return self.holds_only_words(child);
            }
            document_role(self.dom, child) == Role::Unknown
                && self.is_inline(child)
                && !Attributes::of(self.dom, child).has_tabindex()
                && self.holds_only_words(child)
        })
    }

    fn is_inline(&self, node: D::NodeId) -> bool {
        let boxes = self.fragments.boxes();
        boxes.boxes_for_node(node).iter().all(|id| {
            let display = boxes[*id].display;
            display.outside == Some(DisplayOutside::Inline)
                && display.inside == Some(DisplayInside::Flow)
        })
    }
}
