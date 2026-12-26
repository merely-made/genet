use std::hash::Hash;

use document_session_api::{
    DocumentA11yBounds, DocumentA11yNode, DocumentA11yNodeId, DocumentA11yRole as Role,
};
use genet_livery::{BoxOrigin, CssBox, DisplayInside, DisplayOutside, LiveryLayout};
use layout_dom_api::{LayoutDom, NodeKind};

use super::attributes::{Attributes, html_tag, is_withheld};
use super::controls::drop_down_around;
use super::element::{Around, Element, Said};
use super::html::marks_up_words;
use super::name::{self, NamedBy};
use super::roles::role_of;
use super::words::{WordBoxes, lies_in_a_line, says_something};
use super::{neutral_node_id, relations, sets};
use crate::render::ScrollOffsets;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct AncestorScroll {
    offset: (f32, f32),
    active: bool,
}

impl AncestorScroll {
    pub(super) fn including(self, (x, y): (f32, f32)) -> Self {
        Self {
            offset: (self.offset.0 + x, self.offset.1 + y),
            active: self.active || x != 0.0 || y != 0.0,
        }
    }
}

pub(super) struct Pass<'a, D: LayoutDom> {
    pub(super) dom: &'a D,
    pub(super) fragments: &'a LiveryLayout<D::NodeId>,
    pub(super) scroll_offsets: Option<&'a ScrollOffsets<D::NodeId>>,
    pub(super) names: &'a name::Names<'a, D>,
    pub(super) focus: Option<D::NodeId>,
    pub(super) words: WordBoxes<D::NodeId>,
}

/// Where a node was found and what it was read with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Found<Id> {
    pub(super) dom: Id,
    pub(super) scroll: AncestorScroll,
    pub(super) around: Around,
    /// What it means for the nodes in it.
    pub(super) within: Around,
}

impl<D> Pass<'_, D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    /// The whole page, children before their parents.
    pub(super) fn page(&self) -> (Vec<DocumentA11yNode>, Vec<Found<D::NodeId>>) {
        let (mut nodes, mut found) = (Vec::new(), Vec::new());
        let nowhere = (AncestorScroll::default(), Around::default());
        self.walk(self.dom.document(), nowhere, None, &mut nodes, &mut found);
        (nodes, found)
    }

    pub(super) fn projected(&self, node: D::NodeId) -> bool {
        self.dom.kind(node) == NodeKind::Document
            || (self.names.rendered(node) && self.names.is_laid_out(node))
    }

    pub(super) fn own_scroll(&self, node: D::NodeId) -> (f32, f32) {
        self.scroll_offsets
            .and_then(|offsets| offsets.get(&node))
            .copied()
            .unwrap_or_default()
    }

    pub(super) fn walk(
        &self,
        node: D::NodeId,
        (scroll, around): (AncestorScroll, Around),
        parent: Option<DocumentA11yNodeId>,
        out: &mut Vec<DocumentA11yNode>,
        found: &mut Vec<Found<D::NodeId>>,
    ) -> Vec<DocumentA11yNodeId> {
        if !self.is_read(node) {
            return Vec::new();
        }
        let id = neutral_node_id(self.dom, node);
        let read = self.read(node, scroll, around);
        let inner = scroll.including(self.own_scroll(node));
        let (within, owner) = match &read {
            Some((_, within)) => (*within, Some(id)),
            None => (self.through(node, around), parent),
        };
        let mut children = Vec::new();
        for child in self.dom.flat_children(node) {
            children.extend(self.walk(child, (inner, within), owner, out, found));
        }
        let Some((read, _)) = read else {
            return children;
        };
        out.push(DocumentA11yNode {
            parent,
            children,
            ..read
        });
        found.push(Found {
            dom: node,
            scroll,
            around,
            within,
        });
        vec![id]
    }

    /// Whether a node and what is in it can be part of what is read.
    pub(super) fn is_read(&self, node: D::NodeId) -> bool {
        match self.dom.kind(node) {
            NodeKind::Document | NodeKind::Text => true,
            NodeKind::Element => !is_withheld(self.dom, node),
            _ => false,
        }
    }

    /// A node on its own, and what it means for the nodes in it. None when it isn't published.
    pub(super) fn read(
        &self,
        node: D::NodeId,
        scroll: AncestorScroll,
        around: Around,
    ) -> Option<(DocumentA11yNode, Around)> {
        if self.dom.kind(node).is_text() {
            return self.words(node, scroll, around).map(|word| (word, around));
        }
        self.projected(node)
            .then(|| self.element(node, scroll, around))
    }

    /// What an element that isn't published means for the nodes in it.
    pub(super) fn through(&self, node: D::NodeId, around: Around) -> Around {
        if self.dom.kind(node) != NodeKind::Element {
            return around;
        }
        let around = around.within(self.dom, node);
        match around.words == Said::InAName && self.names.is_left_out(node) {
            true => around.left_out(),
            false => around,
        }
    }

    /// The published nodes right below one that means `within` for them.
    pub(super) fn children(&self, node: D::NodeId, within: Around) -> Vec<DocumentA11yNodeId> {
        let mut out = Vec::new();
        for child in self.dom.flat_children(node) {
            if !self.is_read(child) {
                continue;
            }
            let published = if self.dom.kind(child).is_text() {
                self.is_word(child, within)
            } else {
                self.projected(child)
            };
            if published {
                out.push(neutral_node_id(self.dom, child));
            } else {
                out.extend(self.children(child, self.through(child, within)));
            }
        }
        out
    }

    pub(super) fn bounds(
        &self,
        node: D::NodeId,
        scroll: AncestorScroll,
    ) -> Option<DocumentA11yBounds> {
        let (scroll_x, scroll_y) = scroll.offset;
        self.laid_out_at(node).map(|bounds| DocumentA11yBounds {
            x: bounds.x - scroll_x,
            y: bounds.y - scroll_y,
            ..bounds
        })
    }

    fn laid_out_at(&self, node: D::NodeId) -> Option<DocumentA11yBounds> {
        self.words
            .of(self.dom, self.fragments, node)
            .or_else(|| self.around_pieces(node))
            .or_else(|| {
                let select = drop_down_around(self.dom, node)?;
                self.fragments
                    .get(select)
                    .map(|fragment| DocumentA11yBounds {
                        x: fragment.x,
                        y: fragment.y,
                        width: fragment.width,
                        height: fragment.height,
                    })
            })
    }

    /// The box around all pieces of a node: the lines it goes over, and the blocks between them.
    /// Generated content counts only where there is nothing else.
    fn around_pieces(&self, node: D::NodeId) -> Option<DocumentA11yBounds> {
        let boxes = self.fragments.boxes();
        let (mut own, mut generated) = (None, None);
        for piece in self.fragments.fragments_for_node(node) {
            let bounds = DocumentA11yBounds {
                x: piece.x,
                y: piece.y,
                width: piece.width,
                height: piece.height,
            };
            let all = match boxes[piece.box_id()].origin {
                BoxOrigin::Pseudo { .. } => &mut generated,
                _ => &mut own,
            };
            *all = Some(all.map_or(bounds, |all| around_both(all, bounds)));
        }
        if own.is_some() && lies_in_a_line(self.fragments, node) != Some(true) {
            return own;
        }
        self.dom
            .flat_children(node)
            .filter(|child| own.is_none() || self.can_break_a_line(*child))
            .filter_map(|child| self.laid_out_at(child))
            .chain(own.or(generated))
            .reduce(around_both)
    }

    /// Whether an element is a block that stands between lines, or a part of a line that can hold
    /// one.
    fn can_break_a_line(&self, node: D::NodeId) -> bool {
        let boxes = self.fragments.boxes();
        self.dom.kind(node) == NodeKind::Element
            && boxes.boxes_for_node(node).iter().all(|id| {
                let CssBox {
                    display,
                    positioning,
                    ..
                } = &boxes[*id];
                positioning.is_in_flow()
                    && (display.outside == Some(DisplayOutside::Block)
                        || display.inside == Some(DisplayInside::Flow))
            })
    }

    fn element(
        &self,
        node: D::NodeId,
        scroll: AncestorScroll,
        around: Around,
    ) -> (DocumentA11yNode, Around) {
        let dom = self.dom;
        let attrs = Attributes::of(dom, node);
        let around = match self.names.own_labels.contains(&node) {
            true => Around {
                words: around.words.max(Said::InAName),
                ..around
            },
            false if self.names.is_away(node) || self.names.keeps_its_words(node) => {
                around.left_out()
            },
            false => around,
        };
        let (name, named_by) = self.names.said(node).unzip();
        let says = name.as_deref().is_some_and(says_something);
        let named = says && named_by != Some(NamedBy::Contents);
        let role = match role_of(dom, node, around.place, named) {
            Role::Heading { level: 0 } => Role::Heading {
                level: attrs
                    .place("aria-level")
                    .map_or(2, |level| u8::try_from(level).unwrap_or(u8::MAX)),
            },
            _ if around.words != Said::ByNobody && marks_up_words(dom, node) => Role::Unknown,
            Role::Unknown
                if says
                    && named_by == Some(NamedBy::Contents)
                    && self.is_a_line_of_words(node, around) =>
            {
                Role::Label
            },
            role => role,
        };
        let element = Element::new(dom, node, attrs, role);
        let attrs = &element.attrs;
        let state = element.state(self.focus, around);
        let numbers = element.numbers();
        let read = DocumentA11yNode {
            name,
            description: self.names.description(node),
            value: element.value(self.names),
            numeric_value: numbers.now,
            numeric_minimum: numbers.least,
            numeric_maximum: numbers.most,
            numeric_step: numbers.step,
            placeholder: attrs
                .words("placeholder")
                .filter(|_| matches!(html_tag(dom, node), Some("input" | "textarea")))
                .or_else(|| attrs.words("aria-placeholder")),
            role_description: attrs
                .words("aria-roledescription")
                .filter(|_| role != Role::Unknown),
            key_shortcuts: attrs.words("aria-keyshortcuts"),
            language: attrs.get("lang").map(|tag| tag.trim().to_owned()),
            table: super::grid::table_properties(
                attrs,
                matches!(html_tag(dom, node), Some("td" | "th")),
            ),
            set: sets::authored(attrs, role),
            bounds: self.bounds(node, scroll),
            state,
            actions: element.actions(state, scroll.active),
            ..DocumentA11yNode::new(neutral_node_id(dom, node), role)
        };
        (read, element.around(around, named_by))
    }
}

/// The box that holds two others.
pub(super) fn around_both(
    one: DocumentA11yBounds,
    other: DocumentA11yBounds,
) -> DocumentA11yBounds {
    let (x, y) = (one.x.min(other.x), one.y.min(other.y));
    let right = (one.x + one.width).max(other.x + other.width);
    let bottom = (one.y + one.height).max(other.y + other.height);
    DocumentA11yBounds {
        x,
        y,
        width: right - x,
        height: bottom - y,
    }
}

/// Fills in what a page says about its nodes only as a whole.
pub(super) fn relate<D>(names: &name::Names<'_, D>, nodes: &mut [DocumentA11yNode])
where
    D: LayoutDom,
{
    sets::fill(names, nodes);
    relations::fill(names, nodes);
}
