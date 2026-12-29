use super::*;
use livery::values::{Color, ColorScheme, NormalScheme, SystemColor};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageColors {
    pub paper: Color,
    pub ink: Color,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageDefaults {
    pub light: PageColors,
    pub dark: PageColors,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct PageMatch<Id> {
    root: Option<Id>,
    body: Option<Id>,
    normal: NormalScheme,
    root_color: bool,
    body_color: bool,
}

fn elements<D: LayoutDom>(dom: &D) -> (Option<D::NodeId>, Option<D::NodeId>) {
    let root = dom
        .dom_children(dom.document())
        .find(|id| dom.kind(*id) == NodeKind::Element);
    let html = |id, tag: &str| {
        dom.element_name(id).is_some_and(|name| {
            matches!(name.ns.as_str(), "" | "http://www.w3.org/1999/xhtml")
                && name.local.as_str().eq_ignore_ascii_case(tag)
        })
    };
    let body = root.filter(|id| html(*id, "html")).and_then(|id| {
        dom.dom_children(id)
            .find(|id| dom.kind(*id) == NodeKind::Element && html(*id, "body"))
    });
    (root, body)
}

impl<Id: Copy + Eq> PageMatch<Id> {
    pub(super) fn observe(&mut self, id: Id, matched: &[MatchedDeclaration]) {
        let flag = if self.root == Some(id) {
            &mut self.root_color
        } else if self.body == Some(id) {
            &mut self.body_color
        } else {
            return;
        };
        #[cfg(test)]
        CHECKS.with(|checks| checks.set(checks.get() + 1));
        *flag = matched.iter().any(|m| {
            matches!(m.origin, Origin::Author | Origin::AuthorPresentationalHint)
                && matches!(
                    m.declaration.property,
                    PropertyId::Color | PropertyId::BackgroundColor | PropertyId::BackgroundImage
                )
        });
    }
}

impl<Id: Copy + Eq + Hash> StylePlane<Id> {
    pub fn frame_schemes(&self, id: Id) -> Option<(ColorScheme, NormalScheme)> {
        let context = self.color_context;
        let scheme = self
            .get(id)?
            .color_scheme
            .used_scheme(context.preferred_scheme(), context.normal_scheme());
        Some((
            scheme,
            self.page
                .as_ref()
                .map_or(context.normal_scheme(), |page| page.normal),
        ))
    }

    pub(crate) fn page_is_unstyled(&self) -> bool {
        self.page
            .as_ref()
            .is_some_and(|page| !page.root_color && !page.body_color)
    }

    pub(crate) fn page_nodes_changed<D: LayoutDom<NodeId = Id>>(&self, dom: &D) -> bool {
        let (root, body) = elements(dom);
        self.root_element != root || self.page.as_ref().is_some_and(|page| page.body != body)
    }
}

pub(super) fn prepare<D, P>(sources: Sources<'_, D, P>) -> StylePlane<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
    P: PresentationalHintProvider<D::NodeId>,
{
    let device = sources.device;
    let mut plane = StylePlane::for_device(device);
    plane.html_quirks_layout = sources.style_set.is_page
        && sources.tree.dom().quirks_mode() == layout_dom_api::QuirksMode::Quirks;
    let (root, body) = elements(sources.tree.dom());
    plane.root_element = root;
    plane.top_layer = sources.tree.dom().top_layer();
    if sources.style_set.page_defaults.is_none() {
        return plane;
    }
    let mut page = PageMatch {
        root,
        body,
        normal: device.normal_scheme(),
        root_color: false,
        body_color: false,
    };
    for id in [root, body].into_iter().flatten() {
        let declarations = collect(sources, id, &[], &mut plane);
        page.observe(id, &declarations.matched);
    }
    plane.page = Some(page);
    plane.color_context = color_context(sources, plane.page_is_unstyled());
    plane
}

pub(super) fn color_context<D: LayoutDom, P>(
    sources: Sources<'_, D, P>,
    page_is_unstyled: bool,
) -> ColorComputeContext {
    let device = sources.device;
    let Some(defaults) = sources.style_set.page_defaults.filter(|_| page_is_unstyled) else {
        return ColorComputeContext::from_device(device);
    };
    let mut palette = device.system_palette;
    for (scheme, colors) in [
        (ColorScheme::Light, defaults.light),
        (ColorScheme::Dark, defaults.dark),
    ] {
        palette.set(scheme, SystemColor::Canvas, colors.paper);
        palette.set(scheme, SystemColor::CanvasText, colors.ink);
    }
    ColorComputeContext::new(
        device.preferred_color_scheme(),
        NormalScheme::HostPreference,
        palette,
    )
}

pub(super) struct Matches {
    pub matched: Vec<MatchedDeclaration>,
    pub matched_custom: Vec<MatchedCustomDeclaration>,
    pub rule_candidates: Vec<u32>,
}

pub(super) fn collect<D, P>(
    sources: Sources<'_, D, P>,
    id: D::NodeId,
    containers: &[ContainerSnapshot],
    plane: &mut StylePlane<D::NodeId>,
) -> Matches
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
    P: PresentationalHintProvider<D::NodeId>,
{
    let Sources {
        tree: selector_tree,
        style_set,
        device,
        hints,
        scopes,
        ..
    } = sources;
    let element = selector_tree.element(id).expect("element kind has adapter");
    let mut element_tree = 0;
    let mut matched = Vec::new();
    let mut matched_custom = Vec::new();
    let mut rule_candidates = Vec::new();
    style_set.index.candidates(
        element_local_name(selector_tree.dom(), id).as_deref(),
        selector_tree
            .dom()
            .attribute(id, &Namespace::from(""), &LocalName::from("id")),
        selector_tree
            .dom()
            .attribute(id, &Namespace::from(""), &LocalName::from("class")),
        &mut rule_candidates,
    );
    if scopes.is_empty() {
        for &position in &rule_candidates {
            let rule = &style_set.rules[position as usize];
            matched.extend(with_source_url(
                rule.matched_declarations_with_containers(&element, device, containers),
                style_set,
                position as usize,
            ));
            matched_custom.extend(
                rule.matched_custom_declarations_with_containers(&element, device, containers),
            );
        }
    } else {
        let element_scope = selector_tree
            .dom()
            .containing_shadow_root(id)
            .map(|root| selector_tree.dom().opaque_id(root));
        element_tree = scopes.depth(element_scope);
        for &position in &rule_candidates {
            let index = position as usize;
            let rule = &style_set.rules[index];
            let rule_scope = scopes.scope_of(style_set, index);
            let same_scope = rule.origin() == Origin::UserAgent
                || rule_scope.map(|(root, _)| root) == element_scope;
            if !same_scope && !rule.crosses_tree_scope() {
                continue;
            }
            let host = rule_scope.and_then(|(_, host)| selector_tree.element(host));
            let place = scopes.place(style_set, index, id);
            let mut declarations =
                rule.matched_declarations_scoped(&element, device, containers, same_scope, host);
            place.give(&mut declarations);
            matched.extend(with_source_url(declarations, style_set, index));
            let mut custom = rule.matched_custom_declarations_scoped(
                &element, device, containers, same_scope, host,
            );
            place.give_custom(&mut custom);
            matched_custom.append(&mut custom);
        }
    }

    if let Some(declarations) = hints.declarations_for(id) {
        if !declarations.diagnostics().is_empty() {
            plane
                .presentational_hint_diagnostics
                .insert(id, declarations.diagnostics().to_vec());
        }
        matched.extend(declarations.declarations().iter().cloned().enumerate().map(
            |(index, declaration)| MatchedDeclaration {
                declaration,
                origin: Origin::AuthorPresentationalHint,
                tree: 0,
                layer: CascadeLayer::Unlayered,
                specificity: Specificity(0),
                source_order: index as u64,
                source_url: None,
                occurrence: None,
            },
        ));
    }

    if let Some(inline) =
        selector_tree
            .dom()
            .attribute(id, &Namespace::from(""), &LocalName::from("style"))
    {
        let block = parse_declaration_block(inline);
        if !block.errors.is_empty() {
            plane.inline_diagnostics.insert(id, block.errors);
        }
        let inline_order = u64::MAX.saturating_sub(65_535);
        matched.extend(
            block
                .declarations
                .into_iter()
                .enumerate()
                .map(|(index, declaration)| MatchedDeclaration {
                    declaration,
                    origin: Origin::Author,
                    tree: element_tree,
                    layer: CascadeLayer::Attached,
                    specificity: Specificity::INLINE,
                    source_order: inline_order.saturating_add(index as u64),
                    source_url: style_set.document_base_url.clone(),
                    occurrence: block
                        .declaration_occurrences
                        .get(index)
                        .and_then(|occurrence| block.authored.get(*occurrence))
                        .map(|authored| livery::cascade::DeclarationOccurrence::Inline {
                            node: selector_tree.dom().opaque_id(id),
                            occurrence: authored.ranges.name.start,
                        }),
                }),
        );
        matched_custom.extend(
            block
                .custom
                .into_iter()
                .enumerate()
                .map(|(index, declaration)| MatchedCustomDeclaration {
                    declaration,
                    origin: Origin::Author,
                    tree: element_tree,
                    layer: CascadeLayer::Attached,
                    specificity: Specificity::INLINE,
                    source_order: inline_order.saturating_add(index as u64),
                }),
        );
    }

    Matches {
        matched,
        matched_custom,
        rule_candidates,
    }
}

#[cfg(test)]
thread_local! {
    static CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[test]
fn an_unrelated_inline_edit_does_not_recheck_page_colours() {
    use genet_scripted_dom::ScriptedDom;
    use layout_dom_api::{LayoutDomMut, QualName};
    let mut dom = ScriptedDom::from_serialized_document("<html><body></body></html>");
    let el = |tag: &str| {
        QualName::new(
            None,
            Namespace::from("http://www.w3.org/1999/xhtml"),
            LocalName::from(tag),
        )
    };
    let root = elements(&dom).1.unwrap();
    let div = dom.create_element(el("div"));
    dom.append_child(root, div);
    dom.drain_mutations(&mut Vec::new());
    let mut d = crate::LiveryDocument::new(dom, StyleSet::cambium(&[]), Device::screen(64., 64.));
    CHECKS.with(|v| v.set(0));
    d.frame(64, 64).unwrap();
    assert_eq!(CHECKS.with(|v| v.get()), 0);
    let colors = PageColors {
        paper: Color::srgb8(3, 4, 5, 1.),
        ink: Color::srgb8(6, 7, 8, 1.),
    };
    d.set_page_defaults(Some(PageDefaults {
        light: colors,
        dark: colors,
    }));
    d.frame(64, 64).unwrap();
    let before = CHECKS.with(|v| v.get());
    assert!(before >= 2);
    d.mutate_dom(|dom| {
        dom.set_attribute(
            div,
            QualName::new(None, Namespace::from(""), LocalName::from("style")),
            "color:red",
        )
    });
    d.frame(64, 64).unwrap();
    assert_eq!(CHECKS.with(|v| v.get()), before);
}
