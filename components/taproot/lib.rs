// Copyright 2026 the taproot authors.
// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Shared automatability substrate for the genet apps.
//!
//! Every genet app is cambium-based, so every one emits the same thing: a
//! semantic, ARIA-attributed [`ScriptedDom`] laid out by Livery and Buckram. That is
//! the substrate a script, test, or model drives an app through — "click the
//! element labelled X" instead of poking a pixel. This crate is the generic
//! part of that: resolving a **selector** (a role or class, plus optional text)
//! to a **window-space point**, across an app's retained surfaces, using only
//! the owned engine's hit geometry. The app-specific part — which surfaces it has,
//! its typed observation, how it routes a delivered point — stays in the app,
//! behind a small trait (added as consumers pull it; this first slice is the
//! resolver every one of those verbs stands on).
//!
//! A [`ProbeSurface`] is one runner's DOM and authored sheet, available for
//! text assertions and fixture inventory. The host supplies selector targets
//! from its retained accessibility projection and painted geometry.
//!
//! [`ScriptedDom`]: genet_scripted_dom::ScriptedDom
//!
//! Use [`matching_with_lookup`] for composed role/name targets, then pair its
//! results with the host's live geometry. [`matching_classes`] covers DOM class
//! selectors. Estimated semantic and layout probes are fixture-only.

use std::collections::BTreeMap;

#[cfg(any(test, feature = "estimated-probe-fixtures"))]
use genet_livery::layout;
use genet_livery::{
    Device, InteractionStates, StylePlane, StyleSet, rendered_visible, resolve_styles,
};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, LocalName, Namespace};

mod lookup;
#[cfg(feature = "accesskit")]
pub use lookup::AccessKitLookup;
pub use lookup::{
    DocumentLookup, SemanticLookup, SemanticNode, SemanticTarget,
    matching_prefer_exact_with_lookup, matching_with_lookup,
};

mod projection;
pub use projection::{
    matching_prefer_exact_with_projection, matching_with_projection,
    role_token as document_role_token,
};

/// One retained cambium surface the driver can search and hit-test: its DOM,
/// where it sits in the window (`[x, y, w, h]`, window-space), and the sheet it
/// lays out under.
pub struct ProbeSurface<'a> {
    /// A stable name for diagnostics and hit attribution ("roster", "chrome").
    pub name: &'static str,
    pub dom: &'a ScriptedDom,
    /// Window-space `[x, y, w, h]`.
    pub rect: [f32; 4],
    pub sheet: &'a str,
}

/// What a selector matches an element by. Class matches a token in the element's
/// `class` (so `.tab` matches `class="tab selected"`); Role matches explicit
/// ARIA roles plus the native role of controls such as `<button>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Match {
    Class(String),
    Role(String),
    Key(String),
}

/// An element selector: a [`Match`] plus optional filters, all AND-ed. The text
/// (a substring) matches either the element's own child text (a tab's
/// `<div>Links</div>`) or its `aria-label` (a graph-canvas node button, which
/// carries its name there rather than as text) — so one selector spans both the
/// text-labelled and the aria-labelled widgets. The attribute filter matches a
/// named attribute's value: for a target whose visible label is not unique (two
/// graph nodes both titled "Example Domain"), the app puts a stable key in a
/// `data-*` attribute and the driver selects on it. Both filters are the same
/// principle — a target is only findable through identity the DOM carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selector {
    /// Optional host surface family, matched exactly against [`Hit::surface`]
    /// or the legacy [`ProbeSurface::name`].
    /// This scopes attribution, not pane instance identity or accessible labels.
    pub surface: Option<String>,
    pub matcher: Match,
    pub text: Option<String>,
    /// `(name, value-substring)`: the element's `name` attribute must contain it.
    pub attr: Option<(String, String)>,
}

impl Selector {
    /// Select by a class token.
    pub fn class(class: impl Into<String>) -> Self {
        Self {
            surface: None,
            matcher: Match::Class(class.into()),
            text: None,
            attr: None,
        }
    }

    /// Select by the owner-computed role through [`matching_with_projection`].
    pub fn role(role: impl Into<String>) -> Self {
        Self {
            surface: None,
            matcher: Match::Role(role.into()),
            text: None,
            attr: None,
        }
    }

    /// Select by the exact key carried in the owner's current semantics.
    pub fn key(key: impl Into<String>) -> Self {
        Self {
            surface: None,
            matcher: Match::Key(key.into()),
            text: None,
            attr: None,
        }
    }

    /// Apply the semantic part of a selector to owner-supplied facts.
    /// Attribute and surface filters are handled by the caller.
    pub fn matches_semantics(
        &self,
        role: Option<&str>,
        name: Option<&str>,
        authored_key: Option<&str>,
    ) -> bool {
        let kind = match &self.matcher {
            Match::Role(wanted) => role.is_some_and(|role| {
                role == wanted
                    || matches!(
                        (role, wanted.as_str()),
                        ("img", "image") | ("cell", "gridcell")
                    )
            }),
            Match::Key(wanted) => authored_key == Some(wanted.as_str()),
            Match::Class(_) => false,
        };
        kind && self
            .text
            .as_deref()
            .is_none_or(|text| name.is_some_and(|name| name.contains(text)))
    }

    /// Restrict this request to one host surface family.
    pub fn on_surface(mut self, surface: impl Into<String>) -> Self {
        self.surface = Some(surface.into());
        self
    }

    /// Whether a host surface belongs to this request's scope.
    pub fn matches_surface(&self, name: &str) -> bool {
        self.surface.as_deref().is_none_or(|wanted| wanted == name)
    }

    /// Narrow to elements whose child text or `aria-label` contains `text`.
    /// With [`matching_with_projection`], role selectors instead search the
    /// owner-computed accessible name; class selectors retain this DOM meaning.
    pub fn containing(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Narrow to elements whose `name` attribute value contains `value` — for
    /// targeting by a stable key the DOM carries (e.g. `data-key`) rather than by
    /// a visible label that may not be unique.
    pub fn with_attr(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.attr = Some((name.into(), value.into()));
        self
    }
}

/// A resolved hit: which surface it landed on and the window-space centre of the
/// matched element, ready to hand to the app's pointer delivery.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub surface: &'static str,
    pub point: (f32, f32),
}

/// An application's authoritative answer for a selector it can lay out itself.
///
/// [`Unsupported`](Self::Unsupported) means this host cannot resolve the
/// selector. [`Miss`](Self::Miss) is an authoritative current miss.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SelectorTarget {
    /// This app has no host-owned selector geometry for the request.
    Unsupported,
    /// The host owns this request and found no current target.
    Miss,
    /// The host resolved an exact window-space target.
    Hit(Hit),
}

/// A retained text range resolved to window-space drag endpoints.
///
/// The application resolves the range because it owns the live document
/// sessions and their placement. Probe owns the interaction: it turns these
/// points into the same press/move/release sequence a person produces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextTarget {
    pub anchor: (f32, f32),
    pub focus: (f32, f32),
}

fn ns_local(name: &str) -> (Namespace, LocalName) {
    (Namespace::from(""), LocalName::from(name))
}

fn attr(dom: &ScriptedDom, node: NodeId, name: &str) -> Option<String> {
    let (ns, local) = ns_local(name);
    dom.attribute(node, &ns, &local).map(|s| s.to_string())
}

/// The element's own child text (direct text-node children, joined). Shallow on
/// purpose: cambium's leaf widgets put their label as direct text, and a shallow
/// read cannot accidentally match a deeply-nested sibling's text.
fn child_text(dom: &ScriptedDom, node: NodeId) -> String {
    dom.dom_children(node)
        .filter_map(|c| dom.text(c).map(str::to_string))
        .collect::<Vec<_>>()
        .join("")
}

/// Whether `node` or an ancestor carries `aria-hidden="true"`: such a node has
/// no exposed role, though it may still be drawn and clickable.
#[cfg(any(test, feature = "estimated-probe-fixtures"))]
fn aria_hidden(dom: &ScriptedDom, node: NodeId) -> bool {
    let mut current = Some(node);
    while let Some(id) = current {
        if attr(dom, id, "aria-hidden").is_some_and(|v| v.eq_ignore_ascii_case("true")) {
            return true;
        }
        current = dom.parent(id);
    }
    false
}

fn matches_class(dom: &ScriptedDom, node: NodeId, sel: &Selector) -> bool {
    let by_kind = match &sel.matcher {
        Match::Class(c) => dom.has_class(node, c),
        Match::Role(_) | Match::Key(_) => panic!("semantic selectors require matching_with_lookup"),
    };
    if !by_kind {
        return false;
    }
    let text_ok = match &sel.text {
        None => true,
        Some(t) => {
            child_text(dom, node).contains(t.as_str())
                || attr(dom, node, "aria-label").is_some_and(|l| l.contains(t.as_str()))
        },
    };
    let attr_ok = match &sel.attr {
        None => true,
        Some((name, value)) => attr(dom, node, name).is_some_and(|a| a.contains(value.as_str())),
    };
    text_ok && attr_ok
}

/// Match a class selector in DOM order. Role selectors must use the retained
/// accessibility projection through [`matching_with_projection`]; passing one
/// here is a caller error, not an authoritative miss.
pub fn matching_classes(dom: &ScriptedDom, sel: &Selector) -> Vec<NodeId> {
    fn walk(dom: &ScriptedDom, node: NodeId, sel: &Selector, out: &mut Vec<NodeId>) {
        if matches_class(dom, node, sel) {
            out.push(node);
        }
        for child in dom.dom_children(node) {
            walk(dom, child, sel, out);
        }
    }
    let mut out = Vec::new();
    walk(dom, dom.document(), sel, &mut out);
    out
}

/// The surface's computed styles, as its own sheet and size resolve them.
fn surface_styles(surface: &ProbeSurface) -> StylePlane<NodeId> {
    resolve_styles(
        surface.dom,
        &StyleSet::cambium(&[surface.sheet]),
        &Device::screen(surface.rect[2], surface.rect[3]),
        &InteractionStates::default(),
    )
}

/// A deliberately estimated resolver for synthetic tests. This feature is
/// disabled in production; hosts must supply retained painted geometry.
#[cfg(any(test, feature = "estimated-probe-fixtures"))]
pub fn resolve_estimated_fixture(surfaces: &[ProbeSurface], sel: &Selector) -> Option<Hit> {
    for surface in surfaces {
        if !sel.matches_surface(surface.name) {
            continue;
        }
        let styles = surface_styles(surface);
        let Ok(layout) = layout(surface.dom, &styles, surface.rect[2], surface.rect[3]) else {
            continue;
        };
        for node in matching_estimated_fixture(surface.dom, sel) {
            if !rendered_visible(surface.dom, &styles, node) {
                continue;
            }
            if let Some(rect) = layout.get(node) {
                return Some(Hit {
                    surface: surface.name,
                    point: (
                        surface.rect[0] + rect.x + rect.width / 2.0,
                        surface.rect[1] + rect.y + rect.height / 2.0,
                    ),
                });
            }
        }
    }
    None
}

/// Legacy role inference retained only for synthetic compatibility fixtures.
#[cfg(any(test, feature = "estimated-probe-fixtures"))]
pub fn matching_estimated_fixture(dom: &ScriptedDom, sel: &Selector) -> Vec<NodeId> {
    if let Match::Class(_) = &sel.matcher {
        return matching_classes(dom, sel);
    }
    let Match::Role(role) = &sel.matcher else {
        return Vec::new();
    };
    let mut out = Vec::new();
    fn walk(dom: &ScriptedDom, node: NodeId, sel: &Selector, role: &str, out: &mut Vec<NodeId>) {
        if !aria_hidden(dom, node)
            && (attr(dom, node, "role")
                .and_then(|value| genet_render::a11y::first_role_token(&value))
                .as_deref()
                == Some(role)
                || (role == "button"
                    && dom
                        .element_name(node)
                        .is_some_and(|name| name.local.as_str() == "button"))
                || (role == "textbox"
                    && dom
                        .element_name(node)
                        .is_some_and(|name| name.local.as_str() == "textarea")))
            && sel.text.as_ref().is_none_or(|text| {
                child_text(dom, node).contains(text)
                    || attr(dom, node, "aria-label").is_some_and(|label| label.contains(text))
            })
            && sel.attr.as_ref().is_none_or(|(name, value)| {
                attr(dom, node, name).is_some_and(|actual| actual.contains(value))
            })
        {
            out.push(node);
        }
        for child in dom.dom_children(node) {
            walk(dom, child, sel, role, out);
        }
    }
    walk(dom, dom.document(), sel, role, &mut out);
    out
}

/// Whether `substr` appears in rendered text across `surfaces`: the basis for
/// an `assert text` verb. Text under `display: none` or `visibility: hidden`
/// does not count; `aria-hidden` text does, since it is still on screen.
pub fn text_present(surfaces: &[ProbeSurface], substr: &str) -> bool {
    fn walk(dom: &ScriptedDom, styles: &StylePlane<NodeId>, node: NodeId, substr: &str) -> bool {
        if dom.text(node).is_some_and(|t| t.contains(substr)) && rendered_visible(dom, styles, node)
        {
            return true;
        }
        dom.dom_children(node).any(|c| walk(dom, styles, c, substr))
    }
    surfaces
        .iter()
        .any(|s| walk(s.dom, &surface_styles(s), s.dom.document(), substr))
}

/// A typed read of app state the DOM cannot express — focus, counts, a mode.
/// Deliberately minimal (a focused label plus a string-keyed field map) and
/// grown by need: the event stream carries most app-specific assertions, and a
/// fat shared snapshot type would couple every app to one shape. An app fills
/// only what it can answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProbeSnapshot {
    /// The focused target's label, if the app has a singular focus.
    pub focused: Option<String>,
    /// Named observations as strings — `"node-count" -> "12"`, `"tab" ->
    /// "Nodes"`. An `assert snap <name> <op> <value>` verb reads these.
    pub fields: BTreeMap<String, String>,
}

impl ProbeSnapshot {
    /// A named field's value, if present.
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields.get(name).map(String::as_str)
    }

    /// Builder: set the focused label.
    #[must_use]
    pub fn with_focus(mut self, label: impl Into<String>) -> Self {
        self.focused = Some(label.into());
        self
    }

    /// Builder: add a named field.
    #[must_use]
    pub fn with_field(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.fields.insert(name.into(), value.into());
        self
    }
}

/// The small app-specific surface a genet app implements to become drivable. The
/// generic driver (the scenario parser, the verb loop, selector resolution)
/// lives in this crate and calls these; everything an app must supply is here:
/// its retained DOMs, a typed snapshot, its event stream, a named-command entry
/// point, selector targets from retained geometry, and pointer delivery.
///
/// Implementing it also grants the [`AutomatableExt`] provided methods
/// ([`resolve`](AutomatableExt::resolve), [`click`](AutomatableExt::click)) for
/// free once the host supplies its selector targets.
pub trait Automatable {
    /// Provide cambium surfaces to a visitor for text assertions and scope
    /// inventory. A visitor rather than a returned `Vec` because an
    /// app's DOMs are typically behind `RefCell` (cambium's `DomHandle` is
    /// `Rc<RefCell<ScriptedDom>>`): the borrow guards live only for the closure,
    /// so a returned `Vec<ProbeSurface>` borrowing through them could not
    /// compile.
    fn with_surfaces<R>(&self, f: impl FnOnce(&[ProbeSurface<'_>]) -> R) -> R;

    /// Resolve a selector against host-owned retained layout and accessibility
    /// semantics. The default is unsupported. A matching host Hit does not
    /// require a corresponding probe surface in [`Self::with_surfaces`].
    fn selector_target(&self, _sel: &Selector) -> SelectorTarget {
        SelectorTarget::Unsupported
    }

    /// Resolve retained text to window-space drag endpoints.
    ///
    /// Apps without selectable retained text use the default miss. An
    /// implementation should return an error when the request is ambiguous,
    /// rather than choosing a document by arrival or surface order.
    fn text_target(&self, text: &str) -> Result<Option<TextTarget>, String> {
        let _ = text;
        Ok(None)
    }

    /// A typed read of app state for assertions the DOM cannot express.
    fn snapshot(&self) -> ProbeSnapshot;

    /// Drain the semantic events emitted since the last call, as the
    /// grep-friendly describe-strings an `assert event` matches.
    fn drain_events(&mut self) -> Vec<String>;

    /// Run one app-named command (the `act <label>` verb). `false` if no such
    /// command, so the driver fails loudly rather than silently no-op.
    fn act(&mut self, label: &str) -> bool;

    /// Invoke an ID advertised by the owner in its current observation.
    /// Implementations must preserve the observed target through owner admission.
    fn act_id(&mut self, _id: &str) -> bool {
        false
    }

    /// Deliver a synthetic pointer press at window coords; the app routes it
    /// through its own surface plan (that routing is app-specific).
    fn press(&mut self, x: f32, y: f32);

    /// Handle a selector click using host-owned layout and delivery.
    /// `None` uses the ordinary resolve/press/release path. `Some(false)` is
    /// an authoritative miss; `Some(true)` means the host accepted delivery.
    /// A host that defers delivery (for example, to scroll after layout) must
    /// hold scenario ticks until delivery completes and report any failure.
    fn click_target(&mut self, _sel: &Selector) -> Option<bool> {
        None
    }

    /// Deliver a synthetic pointer move (for drags).
    fn moved(&mut self, x: f32, y: f32);

    /// Deliver a synthetic pointer release.
    fn release(&mut self, x: f32, y: f32);

    /// Whether the app still has work in flight the next step should not race:
    /// a fetch outstanding, a document session not yet quiescent, an actor
    /// round-trip pending. Drives the `wait` verb, which holds the scenario
    /// until this reads `Some(false)` instead of guessing a frame count.
    ///
    /// `None` (the default) means **this app does not report quiescence**, not
    /// "it is idle". The driver says so in the log and falls back to burning
    /// the full cap, so an app that has not implemented this gets the old
    /// frame-counting behavior loudly rather than a `wait` that returns
    /// instantly and races whatever it was supposed to wait for.
    ///
    /// Report conservatively: it is better to stay busy one frame too long than
    /// to declare quiet while a fetch is still landing.
    fn busy(&mut self) -> Option<bool> {
        None
    }
}

/// Provided methods every [`Automatable`] gets — the shared driving verbs built
/// on `with_surfaces` + pointer delivery, so no app writes them.
pub trait AutomatableExt: Automatable {
    /// Resolve `sel` to a window point across this app's surfaces.
    fn resolve(&self, sel: &Selector) -> Option<Hit> {
        match self.selector_target(sel) {
            SelectorTarget::Unsupported => None,
            SelectorTarget::Miss => None,
            SelectorTarget::Hit(hit) => sel.matches_surface(hit.surface).then_some(hit),
        }
    }

    /// Resolve `sel` and click it (press+release at its centre). `true` if it
    /// hit; `false` is the driver's attributable miss.
    fn click(&mut self, sel: &Selector) -> bool {
        if sel.surface.is_some() {
            // Host geometry identifies the family without a legacy probe DOM,
            // and a mismatched Hit must be refused before the mutable hook.
            match self.selector_target(sel) {
                SelectorTarget::Hit(hit) if !sel.matches_surface(hit.surface) => return false,
                SelectorTarget::Hit(_) => {},
                // Miss may describe an offscreen target the hook can reveal.
                // Unsupported retains host hooks; both still need known scope.
                SelectorTarget::Miss | SelectorTarget::Unsupported => {
                    if !self.with_surfaces(|surfaces| {
                        surfaces
                            .iter()
                            .any(|surface| sel.matches_surface(surface.name))
                    }) {
                        return false;
                    }
                },
            }
        }
        if let Some(handled) = self.click_target(sel) {
            return handled;
        }
        // `resolve` returns an owned Option<Hit> and the surfaces borrow ends
        // with it, so the mutable pointer delivery below does not alias it.
        match self.resolve(sel) {
            Some(hit) => {
                self.press(hit.point.0, hit.point.1);
                self.release(hit.point.0, hit.point.1);
                true
            },
            None => false,
        }
    }

    /// Resolve `text` and select it through the ordinary pointer lifecycle.
    fn select_text(&mut self, text: &str) -> Result<bool, String> {
        let Some(target) = self.text_target(text)? else {
            return Ok(false);
        };
        self.press(target.anchor.0, target.anchor.1);
        self.moved(
            (target.anchor.0 + target.focus.0) * 0.5,
            (target.anchor.1 + target.focus.1) * 0.5,
        );
        self.moved(target.focus.0, target.focus.1);
        self.release(target.focus.0, target.focus.1);
        Ok(true)
    }
}

impl<A: Automatable> AutomatableExt for A {}

mod scenario;
pub use scenario::{Cmp, Driveable, Outcome, Progress, Scenario, parse_selector};

#[cfg(test)]
mod tests {
    use super::*;
    use layout_dom_api::{LayoutDomMut, QualName};

    fn qual(local: &str) -> QualName {
        QualName::new(None, Namespace::from(""), LocalName::from(local))
    }

    /// A tiny two-tab strip laid out at a known size: `.tab` elements side by
    /// side, one text-labelled, plus a node button that carries its name as
    /// `aria-label` (the graph-canvas shape) — the two labelling styles one
    /// selector must span.
    fn strip_dom() -> ScriptedDom {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        for (i, label) in ["Nodes", "Links"].iter().enumerate() {
            let tab = dom.create_element(qual("div"));
            dom.set_attribute(
                tab,
                qual("class"),
                if i == 0 { "tab selected" } else { "tab" },
            );
            dom.set_attribute(tab, qual("role"), "tab");
            dom.set_attribute(
                tab,
                qual("style"),
                &format!(
                    "position:absolute;left:{}px;top:0px;width:80px;height:24px;",
                    i * 80
                ),
            );
            let t = dom.create_text(label);
            dom.append_child(tab, t);
            dom.append_child(root, tab);
        }
        // Two node buttons sharing a display label ("Example Domain"), each with
        // a unique `data-key` (its url) — the ambiguous-label case that forces
        // attribute targeting.
        //
        // Pin the test control's box so selector geometry does not depend on a
        // particular engine's editable UA defaults.
        for (i, url) in ["https://example.com/", "https://example.org/"]
            .iter()
            .enumerate()
        {
            let node = dom.create_element(qual("button"));
            dom.set_attribute(node, qual("class"), "graph-canvas-swatch-node");
            dom.set_attribute(node, qual("aria-label"), "Example Domain");
            dom.set_attribute(node, qual("data-key"), url);
            dom.set_attribute(
                node,
                qual("style"),
                &format!(
                    "position:absolute;left:{}px;top:40px;width:20px;height:20px;padding:0;border:0;",
                    200 + i * 30
                ),
            );
            dom.append_child(root, node);
        }
        dom
    }

    fn surfaces(dom: &ScriptedDom) -> Vec<ProbeSurface<'_>> {
        vec![ProbeSurface {
            name: "strip",
            dom,
            rect: [500.0, 10.0, 300.0, 200.0],
            sheet: "",
        }]
    }

    #[test]
    fn resolves_a_text_labelled_tab_to_its_window_centre() {
        let dom = strip_dom();
        let s = surfaces(&dom);
        let hit = resolve_estimated_fixture(&s, &Selector::class("tab").containing("Links"))
            .expect("the Links tab must resolve");
        assert_eq!(hit.surface, "strip");
        // Second tab: left 80..160, centre x=120; + surface origin 500 = 620.
        // top 0..24, centre y=12; + surface origin 10 = 22.
        assert_eq!(hit.point, (620.0, 22.0));
    }

    const SWATCH_W: f32 = 20.0;
    const SWATCH_H: f32 = 20.0;

    /// The window-space centre of the swatch whose content box starts at
    /// `left`, given the surface origin (500, 10). The border box starts at the
    /// authored inset.
    fn swatch_centre(left: f32) -> (f32, f32) {
        (500.0 + left + SWATCH_W / 2.0, 10.0 + 40.0 + SWATCH_H / 2.0)
    }

    #[test]
    fn resolves_an_aria_labelled_node_by_its_shared_label() {
        let dom = strip_dom();
        let s = surfaces(&dom);
        // Both nodes share this label; the resolver returns the first in order.
        let hit = resolve_estimated_fixture(
            &s,
            &Selector::class("graph-canvas-swatch-node").containing("Example Domain"),
        )
        .expect("the aria-labelled node must resolve by the same selector shape");
        assert_eq!(hit.point, swatch_centre(200.0));
    }

    #[test]
    fn an_attribute_selector_disambiguates_a_shared_label() {
        let dom = strip_dom();
        let s = surfaces(&dom);
        // The two nodes share a label; only their `data-key` (url) tells them
        // apart. Selecting on it resolves the SECOND node, not the first.
        let hit = resolve_estimated_fixture(
            &s,
            &Selector::class("graph-canvas-swatch-node").with_attr("data-key", "example.org"),
        )
        .expect("the org node must resolve by its data-key");
        assert_eq!(hit.point.0, swatch_centre(230.0).0);
    }

    #[test]
    fn a_role_selector_finds_the_first_tab() {
        let dom = strip_dom();
        let s = surfaces(&dom);
        let hit =
            resolve_estimated_fixture(&s, &Selector::role("tab")).expect("role=tab must resolve");
        assert_eq!(hit.point.0, 540.0, "first tab centre x = 40 + surface 500");
    }

    #[test]
    fn a_button_role_selector_honors_the_native_button_role() {
        let dom = strip_dom();
        let s = surfaces(&dom);
        let hit =
            resolve_estimated_fixture(&s, &Selector::role("button").containing("Example Domain"))
                .expect("a native button has the button role without a redundant role attribute");
        assert_eq!(hit.point, swatch_centre(200.0));
    }

    #[test]
    fn a_textbox_role_selector_honors_the_native_textarea_role() {
        let mut dom = strip_dom();
        let root = dom.document();
        let textarea = dom.create_element(qual("textarea"));
        dom.set_attribute(
            textarea,
            qual("style"),
            "position:absolute;left:10px;top:80px;width:120px;height:40px;",
        );
        dom.append_child(root, textarea);
        let s = surfaces(&dom);
        let hit = resolve_estimated_fixture(&s, &Selector::role("textbox"))
            .expect("a native textarea has the textbox role without a redundant role attribute");
        assert_eq!(hit.point, (570.0, 110.0));
    }

    #[test]
    fn a_miss_returns_none() {
        let dom = strip_dom();
        let s = surfaces(&dom);
        assert!(
            resolve_estimated_fixture(&s, &Selector::class("tab").containing("Nope")).is_none()
        );
        assert!(resolve_estimated_fixture(&s, &Selector::role("separator")).is_none());
    }

    #[test]
    fn text_present_spans_the_surfaces() {
        let dom = strip_dom();
        let s = surfaces(&dom);
        assert!(text_present(&s, "Links"));
        assert!(!text_present(&s, "Graphlets"));
    }

    /// Two `.go` buttons labelled "Go": a decoy first in document order at
    /// left 0, the real one at left 100. Window centres: decoy (520, 20), real
    /// (620, 20).
    fn decoy_dom(decoy_style: &str, decoy_attr: Option<(&str, &str)>) -> ScriptedDom {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        for (left, style, extra) in [(0, decoy_style, decoy_attr), (100, "", None)] {
            let button = dom.create_element(qual("button"));
            dom.set_attribute(button, qual("class"), "go");
            dom.set_attribute(
                button,
                qual("style"),
                &format!(
                    "position:absolute;left:{left}px;top:0px;width:40px;height:20px;padding:0;border:0;{style}"
                ),
            );
            if let Some((name, value)) = extra {
                dom.set_attribute(button, qual(name), value);
            }
            let label = dom.create_text("Go");
            dom.append_child(button, label);
            dom.append_child(root, button);
        }
        dom
    }

    #[test]
    fn a_visibility_hidden_decoy_never_takes_a_click() {
        let dom = decoy_dom("visibility:hidden;", None);
        let s = surfaces(&dom);
        for sel in [
            Selector::role("button").containing("Go"),
            Selector::class("go"),
        ] {
            let hit = resolve_estimated_fixture(&s, &sel).expect("the visible button resolves");
            assert_eq!(hit.point, (620.0, 20.0), "not the hidden decoy at x=520");
        }
    }

    #[test]
    fn an_aria_hidden_button_has_no_role_but_a_class_still_clicks_it() {
        let dom = decoy_dom("", Some(("aria-hidden", "true")));
        let s = surfaces(&dom);
        let by_role = resolve_estimated_fixture(&s, &Selector::role("button").containing("Go"))
            .expect("role hit");
        assert_eq!(
            by_role.point,
            (620.0, 20.0),
            "aria-hidden exposes no button role"
        );
        // It is still drawn and hit-testable, so a class selector reaches it.
        let by_class = resolve_estimated_fixture(&s, &Selector::class("go")).expect("class hit");
        assert_eq!(by_class.point, (520.0, 20.0));
    }

    #[test]
    fn graphics_fixture_respects_role_order_and_hidden_ancestors() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        dom.set_inner_html(
            root,
            "<div role='graphics-document'>
               <div role='unknown Graphics-Object group' aria-label='Harbor'>
                 <div role='graphics-symbol img' data-source-id='first'></div>
               </div>
               <div role='img graphics-symbol'></div>
               <div aria-hidden='true'><div role='graphics-symbol'></div></div>
             </div>",
        );
        let matches = |role| matching_estimated_fixture(&dom, &Selector::role(role));
        assert_eq!(matches("graphics-document").len(), 1);
        assert_eq!(matches("graphics-object").len(), 1);
        assert!(matches("group").is_empty());
        assert_eq!(matches("img").len(), 1);
        let symbols = matches("graphics-symbol");
        assert_eq!(symbols.len(), 1);
        assert_eq!(
            attr(&dom, symbols[0], "data-source-id").as_deref(),
            Some("first")
        );
    }

    #[test]
    fn a_role_selector_skips_buttons_under_an_aria_hidden_ancestor() {
        let mut dom = decoy_dom("", None);
        let root = dom.document();
        let wrapper = dom.create_element(qual("div"));
        dom.set_attribute(wrapper, qual("aria-hidden"), "true");
        let first = dom.dom_children(root).next().expect("decoy button");
        dom.remove_child(first);
        dom.append_child(wrapper, first);
        let real = dom.dom_children(root).next().expect("real button");
        dom.insert_before(root, wrapper, Some(real));
        assert_eq!(
            matching_estimated_fixture(&dom, &Selector::role("button")),
            vec![real]
        );
    }

    #[test]
    fn assert_text_counts_only_rendered_text() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        for (word, style, extra) in [
            ("Here", "", None),
            ("Gone", "display:none", None),
            ("Ghost", "visibility:hidden", None),
            ("Quiet", "", Some(("aria-hidden", "true"))),
        ] {
            let span = dom.create_element(qual("span"));
            dom.set_attribute(span, qual("style"), style);
            if let Some((name, value)) = extra {
                dom.set_attribute(span, qual(name), value);
            }
            let text = dom.create_text(word);
            dom.append_child(span, text);
            dom.append_child(root, span);
        }
        let s = surfaces(&dom);
        assert!(text_present(&s, "Here"));
        assert!(
            text_present(&s, "Quiet"),
            "aria-hidden text is still on screen"
        );
        assert!(
            !text_present(&s, "Gone"),
            "display:none text is not rendered"
        );
        assert!(
            !text_present(&s, "Ghost"),
            "visibility:hidden text is not visible"
        );
    }

    /// A minimal `Automatable`: it supplies only its surfaces and pointer
    /// delivery (recording where a click landed), yet gets `click(sel)` for free
    /// and it lands on the resolved element's centre. This is the extraction's
    /// payoff — an app implements the small surface and the driving verbs come
    /// with it.
    #[test]
    fn a_mock_app_gets_click_for_free() {
        struct MockApp {
            dom: ScriptedDom,
            pressed: Option<(f32, f32)>,
            released: Option<(f32, f32)>,
        }
        impl Automatable for MockApp {
            fn with_surfaces<R>(&self, f: impl FnOnce(&[ProbeSurface<'_>]) -> R) -> R {
                f(&[ProbeSurface {
                    name: "strip",
                    dom: &self.dom,
                    rect: [500.0, 10.0, 300.0, 200.0],
                    sheet: "",
                }])
            }
            fn selector_target(&self, sel: &Selector) -> SelectorTarget {
                self.with_surfaces(|surfaces| resolve_estimated_fixture(surfaces, sel))
                    .map_or(SelectorTarget::Miss, SelectorTarget::Hit)
            }
            fn snapshot(&self) -> ProbeSnapshot {
                ProbeSnapshot::default().with_field("tabs", "2")
            }
            fn drain_events(&mut self) -> Vec<String> {
                Vec::new()
            }
            fn act(&mut self, _label: &str) -> bool {
                false
            }
            fn press(&mut self, x: f32, y: f32) {
                self.pressed = Some((x, y));
            }
            fn moved(&mut self, _x: f32, _y: f32) {}
            fn release(&mut self, x: f32, y: f32) {
                self.released = Some((x, y));
            }
        }

        let mut app = MockApp {
            dom: strip_dom(),
            pressed: None,
            released: None,
        };
        // The provided `click` delivers the fixture's explicitly supplied hit.
        let hit = app.click(&Selector::class("tab").containing("Links"));
        assert!(hit, "the Links tab must be found and clicked");
        assert_eq!(app.pressed, Some((620.0, 22.0)));
        assert_eq!(app.released, Some((620.0, 22.0)));
        assert_eq!(app.snapshot().field("tabs"), Some("2"));

        // A miss returns false and delivers nothing new.
        let mut app2 = MockApp {
            dom: strip_dom(),
            pressed: None,
            released: None,
        };
        assert!(!app2.click(&Selector::class("tab").containing("Nope")));
        assert_eq!(app2.pressed, None);
    }

    struct HostSelectorApp {
        dom: ScriptedDom,
        probe_inventory: bool,
        target: SelectorTarget,
        click_result: Option<bool>,
        click_calls: usize,
        pressed: Option<(f32, f32)>,
        released: Option<(f32, f32)>,
    }

    impl Automatable for HostSelectorApp {
        fn with_surfaces<R>(&self, f: impl FnOnce(&[ProbeSurface<'_>]) -> R) -> R {
            if !self.probe_inventory {
                return f(&[]);
            }
            f(&[ProbeSurface {
                name: "strip",
                dom: &self.dom,
                rect: [500.0, 10.0, 300.0, 200.0],
                sheet: "",
            }])
        }

        fn selector_target(&self, _sel: &Selector) -> SelectorTarget {
            self.target
        }

        fn click_target(&mut self, _sel: &Selector) -> Option<bool> {
            self.click_calls += 1;
            self.click_result
        }

        fn snapshot(&self) -> ProbeSnapshot {
            ProbeSnapshot::default()
        }

        fn drain_events(&mut self) -> Vec<String> {
            Vec::new()
        }

        fn act(&mut self, _label: &str) -> bool {
            false
        }

        fn press(&mut self, x: f32, y: f32) {
            self.pressed = Some((x, y));
        }

        fn moved(&mut self, _x: f32, _y: f32) {}

        fn release(&mut self, x: f32, y: f32) {
            self.released = Some((x, y));
        }
    }

    #[test]
    fn surface_scope_filters_legacy_resolution_without_changing_unscoped_order() {
        let dom = strip_dom();
        let other = ProbeSurface {
            name: "other",
            dom: &dom,
            rect: [0.0, 0.0, 300.0, 200.0],
            sheet: "",
        };
        let mut surfaces = surfaces(&dom);
        surfaces.insert(0, other);
        let selector = Selector::class("tab").containing("Links");
        assert_eq!(
            resolve_estimated_fixture(&surfaces, &selector)
                .unwrap()
                .surface,
            "other"
        );
        let scoped = selector.clone().on_surface("strip");
        assert_eq!(
            resolve_estimated_fixture(&surfaces, &scoped).unwrap().point,
            (620.0, 22.0)
        );
        assert!(resolve_estimated_fixture(&surfaces, &selector.on_surface("absent")).is_none());
    }

    #[test]
    fn scope_blocks_unknown_hook_delivery_and_wrong_surface_host_answers() {
        let mut app = HostSelectorApp {
            dom: strip_dom(),
            probe_inventory: true,
            target: SelectorTarget::Hit(Hit {
                surface: "different",
                point: (37.0, 91.0),
            }),
            click_result: Some(true),
            click_calls: 0,
            pressed: None,
            released: None,
        };
        let selector = Selector::role("button").on_surface("absent");
        assert!(
            !app.click(&selector),
            "an older hook cannot accept unknown scope"
        );
        assert!(app.resolve(&selector).is_none());
        assert_eq!(app.click_calls, 0);
        assert!(!app.click(&Selector::role("button").on_surface("strip")));
        assert_eq!(
            app.click_calls, 0,
            "wrong-surface Hit must not enter the mutation hook"
        );
        assert_eq!(app.pressed, None);
        app.target = SelectorTarget::Hit(Hit {
            surface: "strip",
            point: (37.0, 91.0),
        });
        assert!(app.click(&Selector::role("button").on_surface("strip")));
        assert_eq!(app.click_calls, 1);
        app.target = SelectorTarget::Miss;
        assert!(app.click(&Selector::role("button").on_surface("strip")));
        assert_eq!(
            app.click_calls, 2,
            "a deferred hook may reveal an offscreen target"
        );
        app.target = SelectorTarget::Unsupported;
        assert!(app.click(&Selector::role("button").on_surface("strip")));
        assert_eq!(app.click_calls, 3);
    }

    #[test]
    fn a_host_selector_target_supplies_the_click_point() {
        let mut app = HostSelectorApp {
            dom: strip_dom(),
            probe_inventory: true,
            target: SelectorTarget::Hit(Hit {
                surface: "host-canvas",
                point: (37.0, 91.0),
            }),
            click_result: None,
            click_calls: 0,
            pressed: None,
            released: None,
        };

        assert!(app.click(&Selector::class("tab").containing("Links")));
        assert_eq!(app.pressed, Some((37.0, 91.0)));
        assert_eq!(app.released, Some((37.0, 91.0)));
    }

    #[test]
    fn a_host_selector_miss_is_authoritative_over_retained_surfaces() {
        let mut app = HostSelectorApp {
            // The retained DOM has this tab, so the legacy resolver would
            // return (620, 22). A host layout miss must not use that stale
            // surface geometry.
            dom: strip_dom(),
            probe_inventory: true,
            target: SelectorTarget::Miss,
            click_result: None,
            click_calls: 0,
            pressed: None,
            released: None,
        };
        let selector = Selector::class("tab").containing("Links");

        assert_eq!(app.resolve(&selector), None);
        assert!(!app.click(&selector));
        assert_eq!(app.pressed, None);
        assert_eq!(app.released, None);
    }

    #[test]
    fn unsupported_host_selector_never_synthesizes_probe_geometry() {
        let mut app = HostSelectorApp {
            // This surface matches the selector and the fixture resolver can
            // find its tab. The ordinary path needs an explicit host owner.
            dom: strip_dom(),
            probe_inventory: true,
            target: SelectorTarget::Unsupported,
            click_result: None,
            click_calls: 0,
            pressed: None,
            released: None,
        };
        for selector in [
            Selector::class("tab").containing("Links"),
            Selector::class("tab")
                .containing("Links")
                .on_surface("strip"),
        ] {
            assert!(
                app.with_surfaces(|surfaces| resolve_estimated_fixture(surfaces, &selector))
                    .is_some()
            );
            assert_eq!(app.resolve(&selector), None);
            assert!(!app.click(&selector));
        }
        assert_eq!(app.click_calls, 2);
        assert_eq!(app.pressed, None);
        assert_eq!(app.released, None);
    }

    #[test]
    fn a_host_click_hook_accepts_or_misses_without_fallback_pointer_delivery() {
        for accepted in [true, false] {
            let mut app = HostSelectorApp {
                dom: strip_dom(),
                probe_inventory: true,
                target: SelectorTarget::Unsupported,
                click_result: Some(accepted),
                click_calls: 0,
                pressed: None,
                released: None,
            };
            assert_eq!(
                app.click(&Selector::class("tab").containing("Links")),
                accepted
            );
            assert_eq!(app.pressed, None);
            assert_eq!(app.released, None);
        }
    }

    #[test]
    fn scoped_host_hit_without_probe_inventory_resolves_and_delivers_pointer() {
        let hit = Hit {
            surface: "roster",
            point: (1276.0, 77.0),
        };
        let mut app = HostSelectorApp {
            dom: strip_dom(),
            probe_inventory: false,
            target: SelectorTarget::Hit(hit),
            click_result: None,
            click_calls: 0,
            pressed: None,
            released: None,
        };
        let selector = Selector::class("tab")
            .containing("Links")
            .on_surface("roster");

        assert_eq!(app.resolve(&selector), Some(hit));
        assert!(app.click(&selector));
        assert_eq!(app.click_calls, 1);
        assert_eq!(app.pressed, Some(hit.point));
        assert_eq!(app.released, Some(hit.point));
    }

    #[test]
    fn scoped_host_hit_without_probe_inventory_preserves_delivery_hook() {
        let mut app = HostSelectorApp {
            dom: strip_dom(),
            probe_inventory: false,
            target: SelectorTarget::Hit(Hit {
                surface: "roster",
                point: (1276.0, 77.0),
            }),
            click_result: Some(true),
            click_calls: 0,
            pressed: None,
            released: None,
        };

        assert!(app.click(&Selector::class("tab").on_surface("roster")));
        assert_eq!(app.click_calls, 1);
        assert_eq!(app.pressed, None);
        assert_eq!(app.released, None);
    }

    #[test]
    fn scoped_wrong_family_hit_without_probe_inventory_refuses_mutating_hook() {
        let mut app = HostSelectorApp {
            dom: strip_dom(),
            probe_inventory: false,
            target: SelectorTarget::Hit(Hit {
                surface: "chrome",
                point: (1276.0, 77.0),
            }),
            click_result: Some(true),
            click_calls: 0,
            pressed: None,
            released: None,
        };
        let selector = Selector::class("tab").on_surface("roster");

        assert_eq!(app.resolve(&selector), None);
        assert!(!app.click(&selector));
        assert_eq!(app.click_calls, 0);
        assert_eq!(app.pressed, None);
        assert_eq!(app.released, None);
    }

    #[test]
    fn scoped_missing_probe_family_still_refuses_miss_and_legacy_hooks() {
        for probe_inventory in [false, true] {
            for target in [SelectorTarget::Miss, SelectorTarget::Unsupported] {
                let mut app = HostSelectorApp {
                    dom: strip_dom(),
                    probe_inventory,
                    target,
                    click_result: Some(true),
                    click_calls: 0,
                    pressed: None,
                    released: None,
                };
                let selector = Selector::class("tab").on_surface("roster");

                assert_eq!(app.resolve(&selector), None);
                assert!(!app.click(&selector));
                assert_eq!(app.click_calls, 0);
                assert_eq!(app.pressed, None);
                assert_eq!(app.released, None);
            }
        }
    }
}
