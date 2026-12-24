//! A page that the tests change, read piece by piece and compare with a reading of the whole.
use std::collections::HashMap;

use document_session_api::{DocumentA11yNode, DocumentA11yNodeId, DocumentA11yProjection};
use genet_livery::{
    Device, IncrementalStyle, InteractionStates, LiveryLayout, PseudoElement, StyleSet, layout,
    rendered_visible,
};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{DomMutation, LayoutDom, LayoutDomMut};

use super::batch::Refusal;
use super::table_fixture::*;
use super::{A11ySession, A11yStyleQueries, A11yUpdate, document_a11y_projection_with_style};

pub(super) struct Host {
    pub(super) dom: ScriptedDom,
    set: StyleSet,
    style: IncrementalStyle<NodeId>,
    pub(super) session: A11ySession<NodeId>,
    pub(super) focus: Option<NodeId>,
    previous: DocumentA11yProjection,
}

fn with_queries<R>(
    dom: &ScriptedDom,
    style: &IncrementalStyle<NodeId>,
    f: impl FnOnce(&A11yStyleQueries<'_, NodeId>) -> R,
) -> R {
    let styles = style.styles();
    let generated = |node| {
        let text = |pseudo| styles.generated_text(node, pseudo).unwrap_or("").to_owned();
        (text(PseudoElement::Before), text(PseudoElement::After))
    };
    let rendered = |node| rendered_visible(dom, styles, node);
    f(&A11yStyleQueries {
        generated: &generated,
        rendered: &rendered,
    })
}

fn device() -> Device {
    Device::screen(WIDTH as f32, HEIGHT as f32)
}

impl Host {
    pub(super) fn new(dom: ScriptedDom) -> Self {
        Self::styled(dom, CSS)
    }

    pub(super) fn styled(dom: ScriptedDom, css: &[&str]) -> Self {
        let set = StyleSet::cambium(css);
        let mut style = IncrementalStyle::new();
        style.update(&dom, &set, &device(), &InteractionStates::default(), &[]);
        let fragments = Self::layout(&dom, &style);
        let (session, previous) = with_queries(&dom, &style, |queries| {
            (
                A11ySession::new(&dom, &fragments, None, 0, None, queries),
                document_a11y_projection_with_style(&dom, &fragments, None, 0, None, queries),
            )
        });
        Self {
            dom,
            set,
            style,
            session,
            focus: None,
            previous,
        }
    }

    fn layout(dom: &ScriptedDom, style: &IncrementalStyle<NodeId>) -> LiveryLayout<NodeId> {
        layout(dom, style.styles(), WIDTH as f32, HEIGHT as f32).expect("layout")
    }

    pub(super) fn prepare(
        &mut self,
        edit: impl FnOnce(&mut ScriptedDom),
    ) -> (Vec<DomMutation<NodeId>>, LiveryLayout<NodeId>) {
        edit(&mut self.dom);
        let mut mutations = Vec::new();
        self.dom.drain_mutations(&mut mutations);
        self.style.update(
            &self.dom,
            &self.set,
            &device(),
            &InteractionStates::default(),
            &mutations,
        );
        let fragments = Self::layout(&self.dom, &self.style);
        (mutations, fragments)
    }

    /// Whether a text node is laid out and not hidden.
    pub(super) fn paints(&self, text: NodeId) -> bool {
        let holder = self.dom.parent(text).expect("a holder");
        Self::layout(&self.dom, &self.style).get(text).is_some()
            && rendered_visible(&self.dom, self.style.styles(), holder)
    }

    pub(super) fn frame_with(
        &mut self,
        edit: impl FnOnce(&mut ScriptedDom),
        restyled: bool,
        scroll: Option<&HashMap<NodeId, (f32, f32)>>,
    ) -> A11yUpdate {
        let (mutations, fragments) = self.prepare(edit);
        let (dom, style, session, focus) = (&self.dom, &self.style, &mut self.session, self.focus);
        let restyled = restyled.then(|| style.restyled_elements()).flatten();
        let (update, full) = with_queries(dom, style, |queries| {
            let update = session.update(
                dom, &fragments, focus, 1, scroll, queries, restyled, &mutations,
            );
            let full =
                document_a11y_projection_with_style(dom, &fragments, focus, 1, scroll, queries);
            (update, full)
        });
        assert_same(&self.session.projection(), &full);
        assert_eq!(
            self.session.len(),
            full.nodes().len(),
            "nothing stays behind"
        );
        if let A11yUpdate::Patched { .. } = &update {
            assert_eq!(
                normalized(update.clone()),
                expected_changes(&self.previous, &full)
            );
        }
        self.previous = full;
        update
    }

    pub(super) fn timed(
        &mut self,
        edit: impl FnOnce(&mut ScriptedDom),
    ) -> (std::time::Duration, std::time::Duration, usize) {
        use std::time::Instant;
        let (mutations, fragments) = self.prepare(edit);
        let (dom, style, session) = (&self.dom, &self.style, &mut self.session);
        let restyled = style.restyled_elements();
        with_queries(dom, style, |queries| {
            let start = Instant::now();
            let update = session.update(
                dom, &fragments, None, 0, None, queries, restyled, &mutations,
            );
            let patched = start.elapsed();
            assert_ne!(update, A11yUpdate::Rebuilt, "{:?}", session.refusal());
            let start = Instant::now();
            std::hint::black_box(document_a11y_projection_with_style(
                dom, &fragments, None, 0, None, queries,
            ));
            (
                patched,
                start.elapsed(),
                restyled.map_or(0, |set| set.len()),
            )
        })
    }

    pub(super) fn admitted(&mut self, edit: impl FnOnce(&mut ScriptedDom)) -> A11yUpdate {
        let update = self.frame_with(edit, true, None);
        assert_ne!(update, A11yUpdate::Rebuilt, "{:?}", self.session.refusal());
        update
    }

    pub(super) fn refused(&mut self, reason: Refusal, edit: impl FnOnce(&mut ScriptedDom)) {
        assert_eq!(self.frame_with(edit, true, None), A11yUpdate::Rebuilt);
        assert_eq!(self.session.refusal(), Some(reason));
    }
}

fn by_id_map(
    projection: &DocumentA11yProjection,
) -> HashMap<DocumentA11yNodeId, &DocumentA11yNode> {
    projection
        .nodes()
        .iter()
        .map(|node| (node.id, node))
        .collect()
}

fn assert_same(retained: &DocumentA11yProjection, full: &DocumentA11yProjection) {
    assert_eq!(retained.root(), full.root());
    assert_eq!(retained.revision(), full.revision());
    assert_eq!(retained.nodes().len(), full.nodes().len(), "node count");
    let full = by_id_map(full);
    for node in retained.nodes() {
        assert_eq!(Some(&node), full.get(&node.id), "node {:?}", node.id);
    }
}

fn expected_changes(old: &DocumentA11yProjection, new: &DocumentA11yProjection) -> A11yUpdate {
    let (old, new) = (by_id_map(old), by_id_map(new));
    let sorted = |mut ids: Vec<DocumentA11yNodeId>| {
        ids.sort();
        ids
    };
    let (mut changed, mut moved) = (Vec::new(), Vec::new());
    for (id, node) in &new {
        let Some(before) = old.get(id) else { continue };
        let mut probe = (*node).clone();
        probe.bounds = before.bounds;
        if &probe != *before {
            changed.push(*id);
        } else if node.bounds != before.bounds {
            moved.push(*id);
        }
    }
    A11yUpdate::Patched {
        added: sorted(
            new.keys()
                .filter(|id| !old.contains_key(id))
                .copied()
                .collect(),
        ),
        changed: sorted(changed),
        removed: sorted(
            old.keys()
                .filter(|id| !new.contains_key(id))
                .copied()
                .collect(),
        ),
        moved: sorted(moved),
    }
}

pub(super) fn normalized(update: A11yUpdate) -> A11yUpdate {
    match update {
        A11yUpdate::Patched {
            mut added,
            mut changed,
            mut removed,
            mut moved,
        } => {
            for ids in [&mut added, &mut changed, &mut removed, &mut moved] {
                ids.sort();
            }
            A11yUpdate::Patched {
                added,
                changed,
                removed,
                moved,
            }
        },
        rebuilt => rebuilt,
    }
}
