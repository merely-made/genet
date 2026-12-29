use std::ops::Range;

use genet_livery::authoring::AuthoringGeometry;
use livery::values::Display;

use super::*;

enum Part {
    Element(NodeId),
    Text(NodeId),
}

struct Limits {
    start: Option<usize>,
    end: Option<usize>,
    selected_parent: bool,
}

struct Boundary {
    nodes: Vec<NodeId>,
    offset: usize,
}

impl Boundary {
    fn from(dom: &ScriptedDom, node: NodeId, offset: usize) -> Option<Self> {
        if !dom.is_live(node) {
            return None;
        }
        let nodes: Vec<_> = std::iter::successors(Some(node), |id| dom.parent(*id)).collect();
        let root = *nodes.last()?;
        let document = std::iter::successors(Some(root), |id| {
            dom.parent(*id).or_else(|| dom.shadow_host(*id))
        })
        .last()?;
        (document == dom.document()).then_some(Self { nodes, offset })
    }

    fn child(&self, depth: Option<usize>) -> Option<NodeId> {
        self.nodes.get(depth?.checked_sub(1)?).copied()
    }
}

pub(super) fn rects(
    host: &HostState,
    state: &LiveryState,
    start: (NodeId, usize),
    end: (NodeId, usize),
) -> Option<Vec<[f32; 4]>> {
    let dom = &host.dom;
    let frame = state.frame.as_ref()?;
    let start = Boundary::from(dom, start.0, start.1)?;
    let end = Boundary::from(dom, end.0, end.1)?;
    let common = start
        .nodes
        .iter()
        .rev()
        .zip(end.nodes.iter().rev())
        .take_while(|(left, right)| left == right)
        .count();
    if common == 0 {
        return None;
    }
    let first = start.nodes.len() - common;
    let last = end.nodes.len() - common;
    let mut pending = vec![(
        start.nodes[first],
        Limits {
            start: Some(first),
            end: Some(last),
            selected_parent: false,
        },
    )];
    let mut parts = Vec::new();
    let mut ranges = HashMap::<NodeId, Range<usize>>::new();
    while let Some((node, limits)) = pending.pop() {
        if let Some(text) = dom.text(node).filter(|_| dom.kind(node).is_text()) {
            let from = if limits.start.is_some() {
                start.offset
            } else {
                0
            };
            let to = if limits.end.is_some() {
                end.offset
            } else {
                text.encode_utf16().count()
            };
            let from_byte = byte_boundary(text, from, false);
            let to_byte = byte_boundary(text, to, from != to);
            ranges.insert(node, from_byte..to_byte);
            parts.push(Part::Text(node));
            continue;
        }
        let display = frame.styles.get(node).map(|style| style.display);
        if display == Some(Display::None) {
            continue;
        }
        let selected = dom.kind(node) == NodeKind::Element
            && limits.start.is_none()
            && limits.end.is_none()
            && display != Some(Display::Contents);
        if selected && !limits.selected_parent {
            parts.push(Part::Element(node));
        }
        let children: Vec<_> = dom.dom_children(node).collect();
        let left = start.child(limits.start);
        let right = end.child(limits.end);
        let from = match limits.start {
            Some(0) => start.offset,
            Some(_) => children.iter().position(|child| Some(*child) == left)?,
            None => 0,
        }
        .min(children.len());
        let to = match limits.end {
            Some(0) => end.offset,
            Some(_) => children.iter().position(|child| Some(*child) == right)? + 1,
            None => children.len(),
        }
        .min(children.len());
        if from > to {
            return None;
        }
        for child in children[from..to].iter().rev().copied() {
            let inside = |target: Option<NodeId>, depth: Option<usize>| {
                if target == Some(child) {
                    depth.and_then(|depth| depth.checked_sub(1))
                } else {
                    None
                }
            };
            pending.push((
                child,
                Limits {
                    start: inside(left, limits.start),
                    end: inside(right, limits.end),
                    selected_parent: limits.selected_parent || selected,
                },
            ));
        }
    }
    let geometry = AuthoringGeometry {
        dom,
        styles: &frame.styles,
        layout: &frame.fragments,
        element_scroll: &state.element_scroll,
        scroll: state.scroll,
    };
    let mut text_rects = geometry.range_text_rects(&ranges);
    let mut rects = Vec::new();
    for part in parts {
        match part {
            Part::Element(node) => rects.extend(element_client_rects(
                dom,
                state,
                frame,
                &frame.fragments,
                node,
            )),
            Part::Text(node) => rects.extend(text_rects.remove(&node).unwrap_or_default()),
        }
    }
    Some(rects)
}

fn byte_boundary(text: &str, offset: usize, round_up: bool) -> usize {
    let mut units = 0;
    for (index, ch) in text.char_indices() {
        if offset <= units {
            return index;
        }
        units += ch.len_utf16();
        if offset < units {
            return if round_up {
                index + ch.len_utf8()
            } else {
                index
            };
        }
    }
    text.len()
}

pub(super) fn element_client_rects(
    dom: &ScriptedDom,
    state: &LiveryState,
    frame: &LiveFrame,
    fragments: &LiveryLayout<NodeId>,
    node: NodeId,
) -> Vec<[f32; 4]> {
    if !dom.is_live(node) || dom.kind(node) != NodeKind::Element {
        return Vec::new();
    }
    let (x, y) = state.scrolled(fragments, node);
    if let Some(boxes) = inline_boxes(dom, &frame.styles, fragments, node) {
        return boxes
            .iter()
            .map(|b| [b[0] - x, b[1] - y, b[2], b[3]])
            .collect();
    }
    let boxes = fragments.boxes();
    let parts: Vec<_> = fragments
        .fragments_for_node(node)
        .filter(|part| {
            !matches!(
                boxes[part.box_id()].origin,
                genet_livery::BoxOrigin::Pseudo { .. }
            )
        })
        .collect();
    if parts.len() <= 1
        && let Some(bounds) = genet_livery::element_geometry(
            dom,
            &frame.styles,
            fragments,
            &state.element_scroll,
            node,
        )
        .and_then(|geometry| geometry.border_bounds())
    {
        return vec![[
            bounds[0] - state.scroll.0,
            bounds[1] - state.scroll.1,
            bounds[2],
            bounds[3],
        ]];
    }
    parts
        .iter()
        .map(|part| [part.x - x, part.y - y, part.width, part.height])
        .collect()
}
