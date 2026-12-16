// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! The page decision uses the same declarations as cascade, before winner selection.
use super::*;
use livery::values::{Color, ColorScheme, NormalScheme, SystemColor};

/// Host-supplied replacements for Canvas and CanvasText, respectively.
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
    /// Child media preference and configured normal policy for this embedding element.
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
        self.page
            .as_ref()
            .is_some_and(|p| (p.root, p.body) != elements(dom))
    }
}

/// Match two elements before the first cascade. Incremental updates instead
/// observe the matches already made for a touched root or body; only a flip
/// requires a new whole-tree pass.
pub(super) fn prepare<D, P>(
    tree: &SelectorTree<'_, D>,
    set: &StyleSet,
    device: &Device,
    hints: &P,
    containers: Option<&HashMap<D::NodeId, Vec<ContainerSnapshot>>>,
    scopes: &TreeScopes<D::NodeId>,
) -> StylePlane<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
    P: PresentationalHintProvider<D::NodeId>,
{
    let mut plane = StylePlane::with_color_context(ColorComputeContext::from_device(device));
    let Some(defaults) = set.page_defaults else {
        return plane;
    };
    let (root, body) = elements(tree.dom());
    let mut page = PageMatch {
        root,
        body,
        normal: device.normal_scheme(),
        root_color: false,
        body_color: false,
    };
    for id in [root, body].into_iter().flatten() {
        let declarations = collect(tree, set, device, id, &mut plane, hints, containers, scopes);
        page.observe(id, &declarations.matched);
    }
    plane.page = Some(page);
    if plane.page_is_unstyled() {
        let mut palette = device.system_palette;
        for (scheme, colors) in [
            (ColorScheme::Light, defaults.light),
            (ColorScheme::Dark, defaults.dark),
        ] {
            palette.set(scheme, SystemColor::Canvas, colors.paper);
            palette.set(scheme, SystemColor::CanvasText, colors.ink);
        }
        plane.color_context = ColorComputeContext::new(
            device.preferred_color_scheme(),
            NormalScheme::HostPreference,
            palette,
        );
    }
    plane
}

pub(super) struct Matches {
    pub matched: Vec<MatchedDeclaration>,
    pub matched_custom: Vec<MatchedCustomDeclaration>,
    pub rule_candidates: Vec<u32>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn collect<D, P>(
    selector_tree: &SelectorTree<'_, D>,
    style_set: &StyleSet,
    device: &Device,
    id: D::NodeId,
    plane: &mut StylePlane<D::NodeId>,
    hints: &P,
    containers: Option<&HashMap<D::NodeId, Vec<ContainerSnapshot>>>,
    scopes: &TreeScopes<D::NodeId>,
) -> Matches
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
    P: PresentationalHintProvider<D::NodeId>,
{
    let element = selector_tree.element(id).expect("element kind has adapter");
    let candidates = containers
        .and_then(|containers| containers.get(&id))
        .map_or(&[][..], Vec::as_slice);
    let mut matched = Vec::new();
    let mut matched_custom = Vec::new();
    // Only the rules the selector index offers this element are matched.
    // They arrive in ascending rule position, so the visit order — and
    // with it the cascade order the `source_order` on each matched
    // declaration carries — is the unbucketed loop's order exactly.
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
                rule.matched_declarations_with_containers(&element, device, candidates),
                style_set,
                position as usize,
            ));
            matched_custom.extend(
                rule.matched_custom_declarations_with_containers(&element, device, candidates),
            );
        }
    } else {
        // This element's own tree scope: the shadow root containing it, or
        // the document. A rule matches normally only inside its own scope;
        // across the boundary only `:host`, `::slotted()` and `::part()`
        // are offered, and only those three can then match.
        let element_scope = selector_tree
            .dom()
            .containing_shadow_root(id)
            .map(|root| selector_tree.dom().opaque_id(root));
        for &position in &rule_candidates {
            let index = position as usize;
            let rule = &style_set.rules[index];
            let rule_scope = scopes.scope_of(index);
            // UA rules are not scoped: `slot { display: contents }` has to
            // reach inside every shadow tree.
            let same_scope = rule.origin() == Origin::UserAgent
                || rule_scope.map(|(root, _)| root) == element_scope;
            if !same_scope && !rule.crosses_tree_scope() {
                continue;
            }
            let host = rule_scope.and_then(|(_, host)| selector_tree.element(host));
            matched.extend(with_source_url(
                rule.matched_declarations_scoped(&element, device, candidates, same_scope, host),
                style_set,
                index,
            ));
            matched_custom.extend(rule.matched_custom_declarations_scoped(
                &element, device, candidates, same_scope, host,
            ));
        }
    }

    if let Some(declarations) = hints.declarations_for(id) {
        if !declarations.diagnostics().is_empty() {
            plane
                .presentational_hint_diagnostics
                .insert(id, declarations.diagnostics().to_vec());
        }
        // Providers expose only ordinary typed longhands. The cascade
        // origin, not synthetic selector specificity or a CSS layer,
        // gives these declarations their HTML-defined precedence.
        matched.extend(declarations.declarations().iter().cloned().enumerate().map(
            |(index, declaration)| MatchedDeclaration {
                declaration,
                origin: Origin::AuthorPresentationalHint,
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
                    layer: CascadeLayer::Unlayered,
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
                    layer: CascadeLayer::Unlayered,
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
