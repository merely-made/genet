use super::*;
use crate::{
    invalidation::{FormTrees, MutationDependency, for_each_mutation_dependency},
    shown_children::opens_details,
};

pub(in crate::document) fn normalize_damage_roots<D>(dom: &D, roots: &mut Vec<D::NodeId>)
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let candidates: HashSet<_> = roots.iter().copied().collect();
    let mut seen = HashSet::with_capacity(candidates.len());
    roots.retain(|root| {
        seen.insert(*root)
            && !std::iter::successors(dom.parent(*root), |node| dom.parent(*node))
                .any(|ancestor| candidates.contains(&ancestor))
    });
}

impl<D> LiveryDocument<D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    pub(in crate::document) fn record_full_layout_damage(&mut self, kind: LayoutDamageKind) {
        self.style_only_damage = false;
        self.content_roots.clear();
        self.last_layout_damage = Some(LayoutDamage {
            kind,
            roots: vec![self.dom.document()],
            full_document: true,
        });
    }

    /// A state such as `:focus` changed. That restyles, and lays out only if a style asks for it.
    pub(in crate::document) fn record_state_damage(&mut self) {
        let style_only = self.style_only_damage;
        self.record_full_layout_damage(LayoutDamageKind::Interaction);
        self.style_only_damage = style_only;
        self.mark_layout_dirty();
    }

    pub(in crate::document) fn record_dom_layout_damage(
        &mut self,
        mutations: &[DomMutation<D::NodeId>],
    ) {
        let styles_only = |mutation: &DomMutation<D::NodeId>| {
            matches!(mutation, DomMutation::AttributeChanged { name, .. }
                if name.ns == Namespace::from("")
                    && matches!(&*name.local, "style" | "class"))
        };
        self.style_only_damage &= mutations.iter().all(styles_only);
        if mutations
            .iter()
            .any(|change| opens_details(&self.dom, change))
        {
            self.record_full_layout_damage(LayoutDamageKind::Dom);
            return;
        }
        let mut roots = Vec::new();
        let mut content_roots = Vec::new();
        let mut text_edits = Some(Vec::new());
        if self.layout_dirty
            && let Some(previous) = &mut self.last_layout_damage
        {
            if previous.full_document {
                return;
            }
            roots = std::mem::take(&mut previous.roots);
            roots.retain(|root| self.dom.is_live(*root));
            content_roots = std::mem::take(&mut self.content_roots);
            content_roots.retain(|root| self.dom.is_live(*root));
            text_edits = self.text_edits.take();
        }
        let mut form_trees = FormTrees::default();
        for mutation in mutations {
            match (&mut text_edits, mutation) {
                (Some(edits), DomMutation::CharacterDataChanged { .. }) => {
                    edits.push(mutation.clone())
                },
                _ if !styles_only(mutation) => text_edits = None,
                _ => {},
            }
            for_each_mutation_dependency(&self.dom, mutation, &mut form_trees, |dependency| {
                let node = match dependency {
                    MutationDependency::Element(node)
                    | MutationDependency::SemanticOwner(node)
                    | MutationDependency::Tree(node) => node,
                    MutationDependency::Structure { boundary, .. } => boundary,
                    MutationDependency::Removed(_) => return,
                };
                if self.dom.is_live(node) {
                    let root = self.formatting_damage_root(node);
                    roots.push(root);
                    if !styles_only(mutation) {
                        content_roots.push(root);
                    }
                }
            });
        }
        normalize_damage_roots(&self.dom, &mut roots);
        normalize_damage_roots(&self.dom, &mut content_roots);
        self.content_roots = content_roots;
        self.text_edits = text_edits;
        self.last_layout_damage = Some(LayoutDamage {
            kind: LayoutDamageKind::Dom,
            roots,
            full_document: false,
        });
    }

    pub(in crate::document) fn formatting_damage_root(&self, node: D::NodeId) -> D::NodeId {
        if !self.dom.is_live(node) {
            return self.dom.document();
        }
        let Some(layout) = self.layout.as_ref() else {
            return self.dom.document();
        };
        formatting_damage_root(&self.dom, &layout.fragments, node)
    }

    /// Lays out each root again in place. `same_boxes` says that `styles` moved or
    /// recoloured boxes without changing any size.
    pub(in crate::document) fn reformat_roots(
        &mut self,
        styles: &StylePlane<D::NodeId>,
        same_boxes: bool,
        roots: &[D::NodeId],
    ) -> Result<bool, LayoutError> {
        let Some(previous) = self.layout.as_mut() else {
            return Ok(false);
        };
        let images = crate::DocumentImageSources::new(
            &self.image_sources,
            self.style_set.document_base_url(),
        );
        for root in roots {
            let retained = reformat_retained_root(
                &self.dom,
                styles,
                if same_boxes { styles } else { &previous.styles },
                &mut previous.fragments,
                *root,
                &mut self.text,
                &images,
                self.text_edits.as_deref().filter(|_| same_boxes),
                &mut crate::BorrowedLayoutWork::default(),
                None,
            )?;
            if !retained {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
