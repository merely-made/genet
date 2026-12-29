use layout_dom_api::{ElementState, flat_parent};

const XHTML: &str = "http://www.w3.org/1999/xhtml";

use super::*;
use crate::{
    paint::{StackingOrder, sort_preserve_3d_runs, stacking_order},
    placement::PlacementState,
};

pub fn hit_test<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    x: f32,
    y: f32,
) -> Option<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    hit_test_with_scroll(dom, styles, fragments, &HashMap::new(), x, y)
}

pub(crate) fn z_index_stacking_level<Id>(
    styles: &StylePlane<Id>,
    id: Id,
    flex_grid_item: bool,
) -> Option<i32>
where
    Id: Copy + Eq + Hash,
{
    let style = styles.get(id)?;
    let livery::values::ZIndex::Integer(level) = style.z_index else {
        return None;
    };
    (style.position != CssPosition::Static || flex_grid_item).then_some(level)
}

pub(crate) fn order_modified_children<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    parent: D::NodeId,
) -> Vec<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let mut children = dom
        .flat_children(parent)
        .filter(|child| !styles.in_top_layer(*child))
        .collect::<Vec<_>>();
    if styles
        .get(parent)
        .is_some_and(|style| style.display.holds_items())
    {
        children.sort_by_key(|child| styles.get(*child).map_or(0, |style| style.order.value()));
    }
    children
}

#[cfg(test)]
pub(in crate::layout) fn stacking_paint_children<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    parent: D::NodeId,
) -> Vec<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let mut children = order_modified_children(dom, styles, parent);
    children.sort_by_key(|child| {
        stacking_order(
            dom,
            styles,
            *child,
            crate::paint::is_blockified_item(fragments, *child),
        )
        .map_or(0, StackingOrder::level)
    });
    children
}

pub fn hit_test_with_scroll<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    x: f32,
    y: f32,
) -> Option<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let mut hits = Vec::new();
    visit_hits(dom, styles, fragments, scroll_offsets, x, y, &mut |id| {
        hits.push(id)
    });
    let blocking = blocking_dialog(dom, styles);
    hits.into_iter()
        .rev()
        .find(|id| !is_inert(dom, blocking, *id))
}

fn blocking_dialog<D>(dom: &D, styles: &StylePlane<D::NodeId>) -> Option<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let layers = styles.top_layer().iter().rev().copied();
    layers
        .into_iter()
        .find(|id| ElementState::Modal.holds(dom, *id))
}

fn is_inert<D: LayoutDom>(dom: &D, blocking: Option<D::NodeId>, id: D::NodeId) -> bool {
    let inert = LocalName::from("inert");
    for at in std::iter::successors(Some(id), |id| flat_parent(dom, *id)) {
        let is_html = || {
            dom.element_name(at)
                .is_some_and(|name| name.ns.as_str() == XHTML)
        };
        if dom
            .attribute(at, &Namespace::from(""), &inert)
            .is_some_and(|_| is_html())
        {
            return true;
        }
        if blocking == Some(at) {
            return false;
        }
    }
    blocking.is_some()
}

pub fn hit_test_all_with_scroll<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    x: f32,
    y: f32,
) -> Vec<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let mut hits = Vec::new();
    visit_hits(dom, styles, fragments, scroll_offsets, x, y, &mut |id| {
        if hits.last() != Some(&id) {
            hits.push(id);
        }
    });
    let blocking = blocking_dialog(dom, styles);
    hits.retain(|id| !is_inert(dom, blocking, *id));
    hits.dedup();
    hits.reverse();
    hits
}

fn visit_hits<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    x: f32,
    y: f32,
    record: &mut dyn FnMut(D::NodeId),
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if x.is_finite() && y.is_finite() {
        let mut state = HitTestState {
            dom,
            styles,
            fragments,
            scroll_offsets,
            x,
            y,
            record,
        };
        let page = PlacementState::default();
        let blocking = blocking_dialog(dom, styles);
        if blocking.is_none() {
            state.visit(dom.document(), &page, None);
        }
        for &id in styles.top_layer() {
            if blocking.is_none_or(|dialog| state.is_inside(id, dialog)) {
                state.visit_top_layer(id, &page);
            }
        }
    }
}

struct StackingEntry<Id> {
    id: Id,
    order: StackingOrder,
    placement: PlacementState,
    pseudo: bool,
}

struct HitTestState<'a, D: LayoutDom>
where
    D::NodeId: Copy + Eq + Hash,
{
    dom: &'a D,
    styles: &'a StylePlane<D::NodeId>,
    fragments: &'a LiveryLayout<D::NodeId>,
    scroll_offsets: &'a HashMap<D::NodeId, (f32, f32)>,
    x: f32,
    y: f32,
    record: &'a mut dyn FnMut(D::NodeId),
}

impl<D: LayoutDom> HitTestState<'_, D>
where
    D::NodeId: Copy + Eq + Hash,
{
    fn is_inside(&self, node: D::NodeId, outer: D::NodeId) -> bool {
        std::iter::successors(Some(node), |id| flat_parent(self.dom, *id)).any(|id| id == outer)
    }

    fn visit_top_layer(&mut self, id: D::NodeId, page: &PlacementState) {
        let mut backdrop = Vec::new();
        self.collect_pseudo(id, buckram::PseudoElement::Backdrop, page, &mut backdrop);
        if !backdrop.is_empty() {
            (self.record)(id);
        }
        self.visit(id, page, None);
    }

    fn enter(&mut self, id: D::NodeId, placement: &PlacementState) -> Option<PlacementState> {
        let entered = placement.enter(
            self.dom,
            self.styles,
            self.fragments,
            self.scroll_offsets,
            id,
        )?;
        if self
            .styles
            .get(id)
            .is_some_and(|style| style.pointer_events == livery::values::PointerEvents::Auto)
            && entered
                .geometry
                .is_some_and(|geometry| geometry.hits_border(self.x, self.y))
        {
            (self.record)(id);
        }
        Some(entered.children)
    }
    fn visit(
        &mut self,
        id: D::NodeId,
        placement: &PlacementState,
        roots: Option<&HashSet<D::NodeId>>,
    ) {
        let Some(children) = self.enter(id, placement) else {
            return;
        };
        if let Some(roots) = roots {
            self.visit_in_flow_children(id, &children, roots);
            return;
        }

        let mut items = Vec::new();
        self.collect_stacking(id, &children, &mut items);
        items.sort_by_key(|item| item.order.level());
        sort_preserve_3d_runs(self.dom, self.styles, self.fragments, &mut items, |item| {
            (item.order.level(), item.id)
        });
        let roots = items
            .iter()
            .filter(|item| !item.pseudo)
            .map(|item| item.id)
            .collect::<HashSet<_>>();
        for item in items.iter().filter(|item| item.order.level() < 0) {
            self.visit_entry(item, None);
        }
        self.visit_in_flow_children(id, &children, &roots);
        for item in items.iter().filter(|item| item.order.level() >= 0) {
            let excluded = (item.order == StackingOrder::Positioned).then_some(&roots);
            self.visit_entry(item, excluded);
        }
    }

    fn visit_entry(
        &mut self,
        entry: &StackingEntry<D::NodeId>,
        roots: Option<&HashSet<D::NodeId>>,
    ) {
        if entry.pseudo {
            (self.record)(entry.id);
        } else {
            self.visit(entry.id, &entry.placement, roots);
        }
    }

    fn visit_in_flow_children(
        &mut self,
        parent: D::NodeId,
        placement: &PlacementState,
        roots: &HashSet<D::NodeId>,
    ) {
        let children =
            crate::paint::in_flow_children(self.dom, self.styles, self.fragments, parent);
        if self.styles.get(parent).is_some_and(|s| {
            matches!(
                s.display,
                CssDisplay::Part(livery::values::TablePart::RowGroup)
                    | CssDisplay::Part(livery::values::TablePart::HeaderGroup)
                    | CssDisplay::Part(livery::values::TablePart::FooterGroup)
            )
        }) {
            let mut rows = Vec::new();
            for child in children {
                if roots.contains(&child) {
                    continue;
                }
                if let Some(state) = self.enter(child, placement) {
                    rows.push((child, state));
                }
            }
            for (row, placement) in rows {
                self.visit_in_flow_children(row, &placement, roots);
            }
            return;
        }
        for child in children {
            if !roots.contains(&child) {
                self.visit(child, placement, Some(roots));
            }
        }
    }

    fn collect_stacking(
        &self,
        parent: D::NodeId,
        placement: &PlacementState,
        items: &mut Vec<StackingEntry<D::NodeId>>,
    ) {
        self.collect_pseudo(parent, buckram::PseudoElement::Before, placement, items);
        for child in order_modified_children(self.dom, self.styles, parent) {
            if let Some(order) = stacking_order(
                self.dom,
                self.styles,
                child,
                crate::paint::is_blockified_item(self.fragments, child),
            ) {
                items.push(StackingEntry {
                    id: child,
                    pseudo: false,
                    order,
                    placement: placement.clone(),
                });
                if order != StackingOrder::Positioned {
                    continue;
                }
            }
            if let Some(entered) = placement.enter(
                self.dom,
                self.styles,
                self.fragments,
                self.scroll_offsets,
                child,
            ) {
                self.collect_stacking(child, &entered.children, items);
            }
        }
        self.collect_pseudo(parent, buckram::PseudoElement::After, placement, items);
    }

    fn collect_pseudo(
        &self,
        owner: D::NodeId,
        pseudo: buckram::PseudoElement,
        placement: &PlacementState,
        items: &mut Vec<StackingEntry<D::NodeId>>,
    ) {
        let Some((style, fragment)) = self.fragments.positioned_pseudo(self.styles, owner, pseudo)
        else {
            return;
        };
        if style.pointer_events == livery::values::PointerEvents::Auto
            && self
                .fragments
                .positioned_pseudo_box(owner, pseudo)
                .is_some_and(|css_box| {
                    placement
                        .around(css_box, self.fragments.page_scroll())
                        .hits_pseudo(style, fragment, self.x, self.y)
                })
        {
            items.push(StackingEntry {
                id: owner,
                order: crate::paint::positioned_pseudo_order(style),
                placement: placement.clone(),
                pseudo: true,
            });
        }
    }
}

#[cfg(test)]
#[test]
fn forced_breaks_do_not_intercept_hits_on_neighboring_inputs() {
    use crate::{Device, InteractionStates, StyleSet, resolve_styles};
    use genet_static_dom::StaticDocument;

    let dom = StaticDocument::parse(
        "<div><input id=a><br id=first><input id=b><br id=second><button>Done</button></div>",
    );
    let styles = resolve_styles(
        &dom,
        &StyleSet::cambium(&[]),
        &Device::screen(640.0, 480.0),
        &InteractionStates::default(),
    );
    let (_, layout) = layout_with_text_system(
        &dom,
        &styles,
        640.0,
        480.0,
        ViewportSizes::uniform(640.0, 480.0),
        &mut TextSystem::new(),
        &HashMap::new(),
    )
    .expect("inline form controls");
    let container = dom
        .dom_children(dom.document())
        .flat_map(|node| dom.dom_children(node))
        .flat_map(|node| dom.dom_children(node))
        .find(|&node| {
            dom.element_name(node)
                .is_some_and(|name| name.local.as_str() == "div")
        })
        .expect("fixture container");
    let find = |id: &str| {
        dom.dom_children(container)
            .find(|&node| {
                dom.attribute(node, &Namespace::from(""), &LocalName::from("id")) == Some(id)
            })
            .expect("fixture node")
    };
    for (input, br) in [("a", "first"), ("b", "second")] {
        let node = find(input);
        let rect = layout.get(node).unwrap();
        let x = rect.x + rect.width * 0.5;
        let y = rect.y + rect.height * 0.5;
        let newline = layout.get(find(br)).unwrap();
        assert_eq!(newline.width, 0.0);
        assert!(newline.height > 0.0 && newline.y <= y && y < newline.y + newline.height);
        assert_eq!(hit_test(&dom, &styles, &layout, x, y), Some(node));
    }
}
