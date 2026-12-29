use super::*;

#[derive(Clone, Debug)]
pub(crate) struct MovedText<Id>(HashMap<Id, (f32, f32)>);

impl<Id> Default for MovedText<Id> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<Id: Copy + Eq + Hash> MovedText<Id> {
    pub(crate) fn insert(&mut self, node: Id, offset: (f32, f32)) {
        self.0.insert(node, offset);
    }

    pub(crate) fn add_subtree<D>(&mut self, dom: &D, root: Id, offset: (f32, f32))
    where
        D: LayoutDom<NodeId = Id>,
    {
        if offset == (0.0, 0.0) {
            return;
        }
        let mut waiting = vec![root];
        while let Some(node) = waiting.pop() {
            let moved = self.0.entry(node).or_default();
            *moved = (moved.0 + offset.0, moved.1 + offset.1);
            waiting.extend(dom.flat_children(node));
        }
    }
}

impl<Id> TextFrame<Id>
where
    Id: Copy + Eq + Hash,
{
    pub(crate) fn splice_subtree_from<D>(
        &mut self,
        fresh: Option<(&Self, Id)>,
        replaced: &HashSet<Id>,
        dom: &D,
    ) where
        D: LayoutDom<NodeId = Id>,
    {
        let mut emptied = self.remove_sources(replaced);
        if !emptied.is_empty() {
            for group in self.source_groups.values() {
                emptied.remove(group);
            }
            for group in emptied {
                self.prepared_groups[group].clear();
            }
        }
        self.text_order.retain(|source| !replaced.contains(source));

        let group_base = self.next_text_group;
        if let Some((fresh, root)) = fresh {
            self.append_fresh(fresh, replaced, group_base);
            let at = self.order_position_after(dom, root);
            let mut entering = Vec::new();
            let mut pending = vec![root];
            while let Some(node) = pending.pop() {
                if self.text_values.contains_key(&node) && replaced.contains(&node) {
                    entering.push(node);
                }
                let children = dom.dom_children(node).collect::<Vec<_>>();
                pending.extend(children.into_iter().rev());
            }
            self.text_order.splice(at..at, entering);
            self.next_text_group = group_base.saturating_add(fresh.next_text_group);
        }
        self.rebuild_used_fonts();
    }

    fn remove_sources(&mut self, sources: &HashSet<Id>) -> HashSet<usize> {
        let mut groups = HashSet::new();
        for source in sources {
            for place in OwnText::PLACES {
                groups.extend(self.source_groups.remove(&(*source, place)));
            }
            self.prepared_sources.remove(source);
            self.prepared_controls.remove(source);
            self.line_bounds.remove(source);
            self.overflow_lines.remove(source);
            self.inline_fragments.remove(source);
            self.inline_line_keys.remove(source);
            self.cluster_sources.remove(source);
            self.text_values.remove(source);
            self.password_offsets.remove(source);
            self.text_groups.remove(source);
        }
        self.text_clusters
            .retain(|cluster| !sources.contains(&cluster.source));
        groups
    }

    pub(crate) fn replace_subtree_from(
        &mut self,
        fresh: &Self,
        replaced: &HashSet<Id>,
        text_source_order: Option<&[Id]>,
    ) {
        self.remove_sources(replaced);
        self.drop_unused_groups();
        self.append_all(fresh, replaced);
        if let Some(order) = text_source_order {
            self.set_source_order(order);
        }
    }

    fn append_all(&mut self, fresh: &Self, entering: &HashSet<Id>) {
        let group_base = self.next_text_group;
        self.append_fresh(fresh, entering, group_base);
        self.next_text_group = group_base.saturating_add(fresh.next_text_group);
        self.rebuild_used_fonts();
    }

    /// Every node the frame holds text for.
    pub(crate) fn sources(&self) -> impl Iterator<Item = Id> + '_ {
        (self.source_groups.keys())
            .map(|(source, _)| source)
            .chain(self.text_values.keys())
            .chain(self.line_bounds.keys())
            .chain(self.overflow_lines.keys())
            .chain(self.inline_fragments.keys())
            .chain(self.inline_line_keys.keys())
            .chain(&self.cluster_sources)
            .copied()
    }

    /// Takes the `replaced` sources from `fresh` and shifts the `moved` ones.
    /// Returns whether the frame still holds the same sources.
    pub(crate) fn replace_and_move(
        &mut self,
        replaced: &HashSet<Id>,
        moved: &MovedText<Id>,
        fresh: &Self,
    ) -> bool {
        let entering = fresh.sources().collect::<HashSet<_>>();
        let same_sources = replaced.iter().all(|source| {
            self.text_values.contains_key(source) == fresh.text_values.contains_key(source)
        }) && entering.iter().all(|source| replaced.contains(source));
        self.remove_sources(replaced);
        self.drop_unused_groups();
        self.shift(moved);
        self.append_all(fresh, &entering);
        same_sources
    }

    fn drop_unused_groups(&mut self) {
        let mut renumbered = vec![None; self.prepared_groups.len()];
        for group in self.source_groups.values() {
            renumbered[*group] = Some(0);
        }
        let mut kept = 0;
        for slot in renumbered.iter_mut().flatten() {
            *slot = kept;
            kept += 1;
        }
        let mut used = renumbered.iter().map(Option::is_some);
        self.prepared_groups.retain(|_| used.next() == Some(true));
        for group in self.source_groups.values_mut() {
            *group = renumbered[*group].expect("a group in use was kept");
        }
    }

    pub(crate) fn shift(&mut self, moved: &MovedText<Id>) {
        let MovedText(moved) = moved;
        let owns_text = |node: &Id| {
            self.groups_of(*node).next().is_some()
                || self.cluster_sources.contains(node)
                || self.inline_fragments.contains_key(node)
                || self.inline_line_keys.contains_key(node)
                || self.line_bounds.contains_key(node)
                || self.overflow_lines.contains_key(node)
        };
        if !moved.keys().any(owns_text) {
            return;
        }
        for prepared in self.prepared_groups.iter_mut().flatten() {
            if let Some(offset) = moved.get(&prepared.source) {
                prepared.translate(*offset);
            }
            if let Some(overflow) = &mut prepared.overflow {
                overflow.line.shift(moved);
            }
        }
        for (source, offset) in moved {
            if let Some(bounds) = self.line_bounds.get_mut(source) {
                translate_fragment(bounds, *offset);
            }
            for line in self.overflow_lines.get_mut(source).into_iter().flatten() {
                line.origin.0 += offset.0;
                line.origin.1 += offset.1;
            }
            for fragment in self.inline_fragments.get_mut(source).into_iter().flatten() {
                translate_fragment(fragment, *offset);
            }
            for line in self.inline_line_keys.get_mut(source).into_iter().flatten() {
                *line += offset.1;
            }
        }
        for cluster in &mut self.text_clusters {
            if let Some(offset) = moved.get(&cluster.source) {
                translate_fragment(&mut cluster.fragment, *offset);
                translate_fragment(&mut cluster.area, *offset);
            }
        }
    }

    pub(crate) fn set_source_order(&mut self, order: &[Id]) {
        self.text_order = order
            .iter()
            .copied()
            .filter(|source| self.text_values.contains_key(source))
            .collect();
    }

    fn append_fresh(&mut self, fresh: &Self, replaced: &HashSet<Id>, group_base: usize) {
        let mut sources_by_group = vec![Vec::new(); fresh.prepared_groups.len()];
        for (source, group) in &fresh.source_groups {
            if replaced.contains(&source.0) {
                sources_by_group[*group].push(*source);
            }
        }
        for (commands, sources) in fresh.prepared_groups.iter().zip(sources_by_group) {
            if sources.is_empty() {
                continue;
            }
            let group = self.prepared_groups.len();
            self.prepared_groups.push(commands.clone());
            for source in sources {
                self.source_groups.insert(source, group);
            }
        }
        let fresh_only = |source: &Id| replaced.contains(source);
        self.overflow_lines.extend(
            fresh
                .overflow_lines
                .iter()
                .filter(|(source, _)| fresh_only(source))
                .map(|(source, lines)| (*source, lines.clone())),
        );
        self.prepared_sources
            .extend(fresh.prepared_sources.iter().copied().filter(fresh_only));
        self.prepared_controls
            .extend(fresh.prepared_controls.iter().copied().filter(fresh_only));
        self.line_bounds.extend(
            fresh
                .line_bounds
                .iter()
                .filter(|(source, _)| fresh_only(source))
                .map(|(source, bounds)| (*source, *bounds)),
        );
        self.inline_fragments.extend(
            fresh
                .inline_fragments
                .iter()
                .filter(|(source, _)| fresh_only(source))
                .map(|(source, fragments)| (*source, fragments.clone())),
        );
        self.inline_line_keys.extend(
            fresh
                .inline_line_keys
                .iter()
                .filter(|(source, _)| fresh_only(source))
                .map(|(source, lines)| (*source, lines.clone())),
        );
        for cluster in &fresh.text_clusters {
            if fresh_only(&cluster.source) {
                self.cluster_sources.insert(cluster.source);
                self.text_clusters.push(cluster.clone());
            }
        }
        for (source, value) in &fresh.text_values {
            if !fresh_only(source) {
                continue;
            }
            self.text_values.insert(*source, value.clone());
            if let Some(offsets) = fresh.password_offsets.get(source) {
                self.password_offsets.insert(*source, offsets.clone());
            }
            let group = fresh.text_groups.get(source).copied().unwrap_or_default();
            self.text_groups
                .insert(*source, group.saturating_add(group_base));
        }
    }

    fn order_position_after<D>(&self, dom: &D, root: Id) -> usize
    where
        D: LayoutDom<NodeId = Id>,
    {
        let mut node = root;
        while let Some(parent) = dom.parent(node) {
            let mut following = dom.dom_children(parent).skip_while(|child| *child != node);
            following.next();
            for sibling in following {
                let mut pending = vec![sibling];
                while let Some(candidate) = pending.pop() {
                    if self.text_values.contains_key(&candidate)
                        && let Some(at) = self
                            .text_order
                            .iter()
                            .position(|source| *source == candidate)
                    {
                        return at;
                    }
                    let children = dom.dom_children(candidate).collect::<Vec<_>>();
                    pending.extend(children.into_iter().rev());
                }
            }
            node = parent;
        }
        self.text_order.len()
    }
}
