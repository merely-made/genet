use super::*;

/// The parts of the page where an element's place among its siblings may have changed.
pub(super) struct Places<Id> {
    /// False when every element there is restyled instead of checked.
    pub(super) checked: bool,
    siblings: bool,
    scopes: Vec<Id>,
}

impl<Id: Copy + Eq + Hash> Places<Id> {
    pub(super) fn new<D: LayoutDom<NodeId = Id>>(dom: &D, style_set: &StyleSet) -> Self {
        Self {
            checked: !dom.has_shadow_trees() && !style_set.counts_siblings(),
            siblings: style_set.has_sibling_dependencies(),
            scopes: Vec::new(),
        }
    }

    /// Restyles `node`, and whatever its siblings' rules say about it.
    pub(super) fn element<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        roots: &mut Vec<Id>,
        node: Id,
    ) {
        if !dom.is_live(node) {
            return;
        }
        match dom.parent(node).filter(|_| self.siblings) {
            Some(parent) if self.checked => {
                self.scopes.push(parent);
                roots.push(node);
            },
            Some(parent) => push_root(dom, roots, parent),
            None => roots.push(node),
        }
    }

    /// The children of `boundary` changed.
    pub(super) fn children<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        roots: &mut Vec<Id>,
        boundary: Id,
    ) {
        if !self.checked {
            self.element(dom, roots, boundary);
        } else if dom.is_live(boundary) {
            self.scopes.push(boundary);
            self.scopes
                .extend(dom.parent(boundary).filter(|_| self.siblings));
        }
    }

    /// The elements in reach that match other positional rules than before, and how many were
    /// asked.
    pub(super) fn changed<D: LayoutDom<NodeId = Id>>(
        self,
        tree: &SelectorTree<'_, D>,
        style_set: &StyleSet,
        plane: &StylePlane<Id>,
        roots: &[Id],
    ) -> (Vec<Id>, usize) {
        let dom = tree.dom();
        let deep = style_set.place_reaches_descendants();
        let restyled: HashSet<Id> = roots.iter().copied().collect();
        let mut asked = restyled.clone();
        let mut opened = HashSet::new();
        let mut candidates = Vec::new();
        let mut changed = Vec::new();
        let mut pending = self.scopes;
        let scopes = pending.len();
        for index in 0.. {
            let Some(&scope) = pending.get(index) else {
                break;
            };
            if !opened.insert(scope) || restyled.contains(&scope) {
                continue;
            }
            let own = (index < scopes).then_some(scope);
            for id in own.into_iter().chain(dom.dom_children(scope)) {
                if asked.insert(id)
                    && dom.kind(id) == NodeKind::Element
                    && plane.place_changed(tree, style_set, id, &mut candidates)
                {
                    changed.push(id);
                }
                if deep && id != scope && dom.kind(id) == NodeKind::Element {
                    pending.push(id);
                }
            }
        }
        (changed, asked.len() - restyled.len())
    }
}
