use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    hash::Hash,
};

use layout_dom_api::{DomMutation, LayoutDom, LayoutDomMut, LocalName, Namespace, NodeKind};
use livery::cascade::DeclaredValue;
use livery::media::{Device, SystemPalette};
use livery::{AnimationClass, PropertyId};
use livery::{
    PropertyValue,
    selector::StatePseudoClass,
    stylesheet::{Keyframe, Keyframes},
    values::{
        AnimationName, AnimationPlayState, ColorScheme, Opacity, Overflow, TimingFunction,
        TransitionProperty,
    },
};
use paint_list_api::DeviceIntSize;

use crate::{
    IncrementalStyle, InteractionStates, LayoutError, LiveryLayout, LiveryPaintList, RestyleStats,
    StylePlane, StyleSet, TextDirective, TextRange, TextRect, TextSelection, TextSystem,
    emit_paint_list_with_text_system_scrolled_with_images_and_document_base, hit_test_with_scroll,
    layout::{
        StickyScrollport, formatting_damage_root, layout_with_text_system, reformat_retained_root,
        resolve_container_query_styles, resolve_container_query_styles_with_images,
    },
    resolve_styles,
};

mod animation;
mod author_sheets;
mod authoring;
mod colors;
mod damage;
#[cfg(test)]
mod damage_tests;
mod frame;
#[cfg(all(test, windows))]
mod line_scroll_tests;
mod nested_scroll;
mod resources;
#[cfg(test)]
mod retained_motion_tests;
mod scrolling;
mod selection;
#[cfg(test)]
use selection::find_id;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClickOutcome {
    None,
    Focused,
    Scrolled,
    Navigate(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinkTarget {
    pub url: String,
    pub rect: [f32; 4],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LayoutDamageKind {
    Dom,
    Stylesheet,
    Device,
    Resource,
    Interaction,
    Viewport,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutDamage<Id> {
    pub kind: LayoutDamageKind,
    pub roots: Vec<Id>,
    pub full_document: bool,
}

struct LayoutState<Id> {
    viewport: (u32, u32),
    styles: StylePlane<Id>,
    fragments: LiveryLayout<Id>,
    content_width: f32,
    content_height: f32,
}

#[derive(Clone)]
struct PropertyTransition<Id> {
    node: Id,
    property: PropertyId,
    from: PropertyValue,
    to: PropertyValue,
    start_ms: f64,
    duration_ms: f64,
    automatic: bool,
}

#[derive(Clone)]
struct KeyframeAnimation<Id> {
    node: Id,
    name: Box<str>,
    start_ms: f64,
    duration_ms: f64,
    delay_ms: f64,
    timing: TimingFunction,
    paused: bool,
    scheduled_at_ms: f64,
}

pub struct LiveryDocument<D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    dom: D,
    style_set: StyleSet,
    device: Device,
    interactions: InteractionStates<D::NodeId>,
    style_session: IncrementalStyle<D::NodeId>,
    text: TextSystem,
    generation: u64,
    layout_generation: u64,
    #[cfg(test)]
    retained_root_relayout_generation: u64,
    cached: Option<((u32, u32), LiveryPaintList)>,
    layout: Option<LayoutState<D::NodeId>>,
    identity_source: Option<LayoutState<D::NodeId>>,
    last_layout_damage: Option<LayoutDamage<D::NodeId>>,
    /// The formatting roots of changes other than a `style` or `class` attribute.
    content_roots: Vec<D::NodeId>,
    /// Those changes, while every one of them only edits an existing text node.
    text_edits: Option<Vec<DomMutation<D::NodeId>>>,
    layout_dirty: bool,
    style_only_damage: bool,
    viewport: (u32, u32),
    scroll: (f32, f32),
    focused_chain: Vec<D::NodeId>,
    clock_ms: f64,
    transitions: Vec<PropertyTransition<D::NodeId>>,
    keyframe_animation: Option<KeyframeAnimation<D::NodeId>>,
    nested_scroll: HashMap<D::NodeId, (f32, f32)>,
    retained_nested_paint: Option<nested_scroll::RetainedNestedPaint>,
    image_sources: crate::image_resources::ImageResources,
    font_ledger: genet_fonts::FontLedger,
    font_faces: crate::ActiveFontFaces,
    selection_anchor: Option<(D::NodeId, usize)>,
    selection_range: Option<TextRange<D::NodeId>>,
    opaque_canvas: bool,
}

pub fn rendered_visible<D: LayoutDom>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    node: D::NodeId,
) -> bool {
    let element = match dom.kind(node) {
        NodeKind::Element => Some(node),
        NodeKind::Document => None,
        _ => dom
            .parent(node)
            .filter(|parent| dom.kind(*parent) == NodeKind::Element),
    };
    let Some(element) = element else {
        return true;
    };
    if !styles
        .get(element)
        .is_some_and(|style| style.visibility == livery::values::Visibility::Visible)
    {
        return false;
    }
    let mut ancestor = Some(element);
    while let Some(id) = ancestor {
        if styles
            .get(id)
            .is_some_and(|style| style.display == livery::values::Display::None)
        {
            return false;
        }
        ancestor = dom.parent(id);
    }
    true
}

pub fn rendered_generated_text<D: LayoutDom>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    node: D::NodeId,
) -> (String, String) {
    if crate::box_tree::is_replaced_element(dom, node) {
        return (String::new(), String::new());
    }
    let mut ancestor = Some(node);
    while let Some(id) = ancestor {
        if styles
            .get(id)
            .is_some_and(|style| style.display == livery::values::Display::None)
        {
            return (String::new(), String::new());
        }
        ancestor = dom.parent(id);
    }
    let (before, after) = visible_generated_text(styles, node);
    (before.to_owned(), after.to_owned())
}

pub(crate) fn visible_generated_text<Id: Copy + Eq + Hash>(
    styles: &StylePlane<Id>,
    node: Id,
) -> (&str, &str) {
    let visible_text = |pseudo| {
        if styles
            .generated_style(node, pseudo)
            .is_some_and(|style| style.visibility == livery::values::Visibility::Visible)
        {
            styles.generated_text(node, pseudo).unwrap_or_default()
        } else {
            ""
        }
    };
    (
        visible_text(buckram::PseudoElement::Before),
        visible_text(buckram::PseudoElement::After),
    )
}

impl<D> LiveryDocument<D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    pub fn new(dom: D, mut style_set: StyleSet, device: Device) -> Self {
        style_set.page_defaults = None;
        let viewport = (
            device.viewport_width.max(0.0) as u32,
            device.viewport_height.max(0.0) as u32,
        );
        Self {
            dom,
            style_set,
            device,
            interactions: InteractionStates::default(),
            style_session: IncrementalStyle::new(),
            text: TextSystem::new(),
            generation: 0,
            layout_generation: 0,
            #[cfg(test)]
            retained_root_relayout_generation: 0,
            cached: None,
            layout: None,
            identity_source: None,
            last_layout_damage: None,
            content_roots: Vec::new(),
            text_edits: None,
            layout_dirty: true,
            style_only_damage: false,
            viewport,
            scroll: (0.0, 0.0),
            focused_chain: Vec::new(),
            clock_ms: 0.0,
            transitions: Vec::new(),
            keyframe_animation: None,
            nested_scroll: HashMap::new(),
            retained_nested_paint: None,
            image_sources: crate::image_resources::ImageResources::default(),
            font_ledger: genet_fonts::FontLedger::new(),
            font_faces: crate::ActiveFontFaces::default(),
            selection_anchor: None,
            selection_range: None,
            opaque_canvas: false,
        }
    }

    pub fn dom(&self) -> &D {
        &self.dom
    }

    pub fn push_validation_notice(
        &mut self,
        list: &mut LiveryPaintList,
        message: &str,
    ) -> Option<[f32; 4]> {
        let bounds = list.push_native_text_overlay(&mut self.text, message)?;
        Some([bounds.min.x, bounds.min.y, bounds.width(), bounds.height()])
    }

    pub fn set_text_shaping_options(&mut self, options: crate::TextShapingOptions) {
        self.text.set_shaping_options(options);
    }

    #[cfg(all(feature = "parallel-text", not(target_arch = "wasm32")))]
    pub fn set_text_shaping_pool(&mut self, pool: Option<std::sync::Arc<rayon::ThreadPool>>) {
        self.text.set_shaping_pool(pool);
    }

    pub fn text_system(&self) -> &TextSystem {
        &self.text
    }

    pub fn frame(&mut self, width: u32, height: u32) -> Result<LiveryPaintList, LayoutError> {
        let (list, (x, y)) = self.canonical_paint(width, height)?;
        Ok(list.clone().scrolled(-x, -y))
    }

    pub fn canonical_paint(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<(&LiveryPaintList, (f32, f32)), LayoutError> {
        self.flush_deferred_nested_paint();
        self.prepare_frame(width, height)?;
        let (_, paint) = self.cached.as_ref().expect("prepared Livery paint");
        Ok((paint, self.scroll))
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn has_current_frame(&self) -> bool {
        self.cached.is_some() && self.layout.is_some() && !self.layout_dirty
    }

    pub fn layout_generation(&self) -> u64 {
        self.layout_generation
    }

    pub fn interactions_mut(&mut self) -> &mut InteractionStates<D::NodeId> {
        self.record_full_layout_damage(LayoutDamageKind::Interaction);
        self.retain_layout_identity();
        &mut self.interactions
    }

    pub fn apply_dom_mutations(&mut self, mutations: &[DomMutation<D::NodeId>]) -> RestyleStats {
        if mutations.is_empty() {
            return self.style_session.last_stats();
        }

        self.record_dom_layout_damage(mutations);
        self.mark_layout_dirty();
        self.transitions.clear();
        self.keyframe_animation = None;
        let was_unstyled = self.style_session.styles().page_is_unstyled();
        let stats = self.style_session.update(
            &self.dom,
            &self.style_set,
            &self.device,
            &self.interactions,
            mutations,
        );
        if was_unstyled != self.style_session.styles().page_is_unstyled() {
            self.record_full_layout_damage(LayoutDamageKind::Device);
            self.retain_layout_identity();
        }
        stats
    }

    pub fn mutate_dom<R>(&mut self, mutate: impl FnOnce(&mut D) -> R) -> (R, RestyleStats)
    where
        D: LayoutDomMut,
    {
        let result = mutate(&mut self.dom);
        let mut mutations = Vec::new();
        self.dom.drain_mutations(&mut mutations);
        let stats = self.apply_dom_mutations(&mutations);
        (result, stats)
    }

    pub fn last_restyle_stats(&self) -> RestyleStats {
        self.style_session.last_stats()
    }

    pub fn table_shadow_ledger(&self) -> Option<&crate::table_shadow::TableShadowLedger> {
        self.layout
            .as_ref()
            .map(|layout| layout.fragments.table_shadow_ledger())
    }

    pub fn style_set(&self) -> &StyleSet {
        &self.style_set
    }

    pub fn computed_style(&self, node: D::NodeId, property: &str) -> Option<String> {
        self.with_current_styles(|plane| plane.computed_style(node, property))
    }

    pub fn retained_layout(&self) -> Option<&LiveryLayout<D::NodeId>> {
        self.layout.as_ref().map(|layout| &layout.fragments)
    }

    pub fn generated_text(&self, node: D::NodeId) -> (String, String) {
        let Some(layout) = &self.layout else {
            return (String::new(), String::new());
        };
        rendered_generated_text(&self.dom, &layout.styles, node)
    }

    pub fn marker_text(&self, node: D::NodeId) -> Option<String> {
        self.layout.as_ref()?.styles.marker_text(node).map(str::to_owned)
    }

    pub fn rendered_visible(&self, node: D::NodeId) -> bool {
        self.layout
            .as_ref()
            .is_some_and(|layout| rendered_visible(&self.dom, &layout.styles, node))
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<D::NodeId> {
        let layout = self.layout.as_ref()?;
        let active = self.sticky_layout(layout);
        hit_test_with_scroll(
            &self.dom,
            &layout.styles,
            &active,
            &self.nested_scroll,
            x + self.scroll.0,
            y + self.scroll.1,
        )
    }

    pub fn fragment_rect(&self, node: D::NodeId) -> Option<[f32; 4]> {
        let fragment = self.layout.as_ref()?.fragments.get(node)?;
        let (nested_x, nested_y) = self.ancestor_scroll(node);
        Some([
            fragment.x - self.scroll.0 - nested_x,
            fragment.y - self.scroll.1 - nested_y,
            fragment.width,
            fragment.height,
        ])
    }

    pub fn content_rect(&self, node: D::NodeId) -> Option<[f32; 4]> {
        let layout = self.layout.as_ref()?;
        let fragment = layout.fragments.get(node)?;
        let style = layout.styles.get(node)?;
        let (x, y, width, height) = crate::layout::content_box_rect(style, fragment);
        let (nested_x, nested_y) = self.ancestor_scroll(node);
        Some([
            x - self.scroll.0 - nested_x,
            y - self.scroll.1 - nested_y,
            width,
            height,
        ])
    }

    fn focus(&mut self, id: D::NodeId) -> bool {
        for old in self.focused_chain.drain(..) {
            self.interactions.set(old, StatePseudoClass::Focus, false);
            self.interactions
                .set(old, StatePseudoClass::FocusWithin, false);
        }
        self.interactions.set(id, StatePseudoClass::Focus, true);
        let mut chain = vec![id];
        let mut parent = self.dom.parent(id);
        while let Some(ancestor) = parent {
            if self.dom.kind(ancestor) == NodeKind::Element {
                self.interactions
                    .set(ancestor, StatePseudoClass::FocusWithin, true);
                chain.push(ancestor);
            }
            parent = self.dom.parent(ancestor);
        }
        self.focused_chain = chain;
        self.record_full_layout_damage(LayoutDamageKind::Interaction);
        self.retain_layout_identity();
        true
    }

    fn focusable_ancestor(&self, mut id: D::NodeId) -> Option<D::NodeId> {
        loop {
            if self.is_focusable(id) {
                return Some(id);
            }
            id = self.dom.parent(id)?;
        }
    }

    fn is_focusable(&self, id: D::NodeId) -> bool {
        if self.dom.kind(id) != NodeKind::Element {
            return false;
        }
        let Some(name) = self.dom.element_name(id) else {
            return false;
        };
        let local = name.local.as_str();
        local.eq_ignore_ascii_case("a") && self.attribute(id, "href").is_some()
            || matches!(
                local.to_ascii_lowercase().as_str(),
                "button" | "input" | "select" | "textarea"
            )
            || self.attribute(id, "tabindex").is_some()
    }

    fn node_contains(&self, node: D::NodeId, ancestor: D::NodeId) -> bool {
        let mut current = Some(node);
        while let Some(candidate) = current {
            if candidate == ancestor {
                return true;
            }
            current = self.dom.parent(candidate);
        }
        false
    }

    fn attribute(&self, id: D::NodeId, local: &str) -> Option<&str> {
        self.dom
            .attribute(id, &Namespace::from(""), &LocalName::from(local))
    }

    pub fn into_dom(self) -> D {
        self.dom
    }
}
