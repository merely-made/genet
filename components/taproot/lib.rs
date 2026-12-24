use std::collections::BTreeMap;

#[cfg(any(test, feature = "estimated-probe-fixtures"))]
use genet_livery::layout;
use genet_livery::{
    Device, InteractionStates, StylePlane, StyleSet, rendered_visible, resolve_styles,
};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, LocalName, Namespace};

pub use document_session_api::DocumentA11yToggled as Toggled;

mod lookup;
#[cfg(feature = "accesskit")]
pub use lookup::AccessKitLookup;
pub use lookup::{
    DocumentLookup, SemanticLookup, SemanticNode, SemanticState, SemanticTarget,
    matching_prefer_exact_with_lookup, matching_with_lookup,
};

mod locator;
pub use locator::{Locator, NameMatch, StateFilter};

mod operate;
pub use operate::{Control, SemanticRequest, Standing};
#[cfg(test)]
mod operate_tests;

mod projection;
pub use projection::{matching_prefer_exact_with_projection, matching_with_projection};

pub struct ProbeSurface<'a> {
    pub name: &'static str,
    pub dom: &'a ScriptedDom,
    pub rect: [f32; 4],
    pub sheet: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Match {
    Class(String),
    Role(String),
    Key(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selector {
    pub surface: Option<String>,
    pub matcher: Match,
    pub text: Option<String>,
    pub attr: Option<(String, String)>,
}

impl Selector {
    pub fn class(class: impl Into<String>) -> Self {
        Self {
            surface: None,
            matcher: Match::Class(class.into()),
            text: None,
            attr: None,
        }
    }

    pub fn role(role: impl Into<String>) -> Self {
        Self {
            surface: None,
            matcher: Match::Role(role.into()),
            text: None,
            attr: None,
        }
    }

    pub fn key(key: impl Into<String>) -> Self {
        Self {
            surface: None,
            matcher: Match::Key(key.into()),
            text: None,
            attr: None,
        }
    }

    pub fn matches_semantics(
        &self,
        role: Option<&str>,
        name: Option<&str>,
        authored_key: Option<&str>,
    ) -> bool {
        let kind = match &self.matcher {
            Match::Role(wanted) => role.is_some_and(|role| locator::is_role(role, wanted)),
            Match::Key(wanted) => authored_key == Some(wanted.as_str()),
            Match::Class(_) => false,
        };
        kind && self
            .text
            .as_deref()
            .is_none_or(|text| name.is_some_and(|name| name.contains(text)))
    }

    pub fn on_surface(mut self, surface: impl Into<String>) -> Self {
        self.surface = Some(surface.into());
        self
    }

    pub fn matches_surface(&self, name: &str) -> bool {
        self.surface.as_deref().is_none_or(|wanted| wanted == name)
    }

    pub fn containing(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    pub fn with_attr(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.attr = Some((name.into(), value.into()));
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub surface: &'static str,
    pub point: (f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SelectorTarget {
    Unsupported,
    Miss,
    Hit(Hit),
}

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

fn child_text(dom: &ScriptedDom, node: NodeId) -> String {
    dom.child_text_content(node)
}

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

fn surface_styles(surface: &ProbeSurface) -> StylePlane<NodeId> {
    resolve_styles(
        surface.dom,
        &StyleSet::cambium(&[surface.sheet]),
        &Device::screen(surface.rect[2], surface.rect[3]),
        &InteractionStates::default(),
    )
}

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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProbeSnapshot {
    pub focused: Option<String>,
    pub fields: BTreeMap<String, String>,
}

impl ProbeSnapshot {
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields.get(name).map(String::as_str)
    }

    #[must_use]
    pub fn with_focus(mut self, label: impl Into<String>) -> Self {
        self.focused = Some(label.into());
        self
    }

    #[must_use]
    pub fn with_field(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.fields.insert(name.into(), value.into());
        self
    }
}

pub trait Automatable {
    fn with_surfaces<R>(&self, f: impl FnOnce(&[ProbeSurface<'_>]) -> R) -> R;

    fn selector_target(&self, _sel: &Selector) -> SelectorTarget {
        SelectorTarget::Unsupported
    }

    fn text_target(&self, text: &str) -> Result<Option<TextTarget>, String> {
        let _ = text;
        Ok(None)
    }

    fn snapshot(&self) -> ProbeSnapshot;

    fn drain_events(&mut self) -> Vec<String>;

    fn act(&mut self, label: &str) -> bool;

    fn act_id(&mut self, _id: &str) -> bool {
        false
    }

    fn press(&mut self, x: f32, y: f32);

    fn click_target(&mut self, _sel: &Selector) -> Option<bool> {
        None
    }

    /// Hands over what is published of a surface, in reading order. Without it nothing on the
    /// surface can be found by role and name.
    fn read_published<R>(
        &self,
        surface: &str,
        read: impl FnOnce(&[SemanticNode<'_>]) -> R,
    ) -> Option<R> {
        let _ = (surface, read);
        None
    }

    fn standing(&self, control: &Control) -> Standing {
        let _ = control;
        Standing::default()
    }

    fn bring_into_view(&mut self, control: &Control) {
        let _ = control;
    }

    /// Types over all that is in the field that has the focus.
    fn type_over(&mut self, text: &str) -> Result<(), String> {
        let _ = text;
        Err("this app takes no text from a script".into())
    }

    /// Passes on what assistive technology would ask of a control.
    fn request(&mut self, control: &Control, request: &SemanticRequest) -> Result<(), String> {
        let _ = (control, request);
        Err("this app takes no requests from a script".into())
    }

    /// What came of the last request, or None while it is on its way.
    fn answer(&mut self) -> Option<Result<(), String>> {
        Some(Ok(()))
    }

    fn moved(&mut self, x: f32, y: f32);

    fn release(&mut self, x: f32, y: f32);

    fn busy(&mut self) -> Option<bool> {
        None
    }
}

pub trait AutomatableExt: Automatable {
    /// The one control that a locator fits, or what there is instead.
    fn find(&self, locator: &Locator) -> Result<Control, String>
    where
        Self: Sized,
    {
        operate::one(self, locator)
    }

    fn resolve(&self, sel: &Selector) -> Option<Hit> {
        match self.selector_target(sel) {
            SelectorTarget::Unsupported => None,
            SelectorTarget::Miss => None,
            SelectorTarget::Hit(hit) => sel.matches_surface(hit.surface).then_some(hit),
        }
    }

    fn click(&mut self, sel: &Selector) -> bool {
        if sel.surface.is_some() {
            match self.selector_target(sel) {
                SelectorTarget::Hit(hit) if !sel.matches_surface(hit.surface) => return false,
                SelectorTarget::Hit(_) => {},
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
        match self.resolve(sel) {
            Some(hit) => {
                self.press(hit.point.0, hit.point.1);
                self.release(hit.point.0, hit.point.1);
                true
            },
            None => false,
        }
    }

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
        assert_eq!(hit.point, (620.0, 22.0));
    }

    const SWATCH_W: f32 = 20.0;
    const SWATCH_H: f32 = 20.0;

    fn swatch_centre(left: f32) -> (f32, f32) {
        (500.0 + left + SWATCH_W / 2.0, 10.0 + 40.0 + SWATCH_H / 2.0)
    }

    #[test]
    fn resolves_an_aria_labelled_node_by_its_shared_label() {
        let dom = strip_dom();
        let s = surfaces(&dom);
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
        let hit = app.click(&Selector::class("tab").containing("Links"));
        assert!(hit, "the Links tab must be found and clicked");
        assert_eq!(app.pressed, Some((620.0, 22.0)));
        assert_eq!(app.released, Some((620.0, 22.0)));
        assert_eq!(app.snapshot().field("tabs"), Some("2"));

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
