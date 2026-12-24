use super::*;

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
        self.painted_decorations.clear();
        self.deferred_decorations.clear();
        self.held_groups.clear();

        let mut emptied = HashSet::new();
        for source in replaced {
            if let Some(group) = self.source_groups.remove(source) {
                emptied.insert(group);
            }
            self.prepared_sources.remove(source);
            self.prepared_controls.remove(source);
            self.line_bounds.remove(source);
            self.inline_fragments.remove(source);
            self.inline_line_keys.remove(source);
            self.cluster_sources.remove(source);
            self.text_values.remove(source);
            self.password_offsets.remove(source);
            self.text_groups.remove(source);
        }
        if !emptied.is_empty() {
            for group in self.source_groups.values() {
                emptied.remove(group);
            }
            for group in emptied {
                self.prepared_groups[group].clear();
            }
        }
        self.text_clusters
            .retain(|cluster| !replaced.contains(&cluster.source));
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

    /// Every node the frame holds text for.
    pub(crate) fn sources(&self) -> impl Iterator<Item = Id> + '_ {
        self.source_groups
            .keys()
            .chain(self.text_values.keys())
            .chain(self.line_bounds.keys())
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
        moved: &HashMap<Id, (f32, f32)>,
        fresh: &Self,
    ) -> bool {
        self.painted_decorations.clear();
        self.deferred_decorations.clear();
        self.held_groups.clear();
        let entering = fresh.sources().collect::<HashSet<_>>();
        let same_sources = replaced
            .iter()
            .all(|source| self.text_values.contains_key(source) == fresh.text_values.contains_key(source))
            && entering.iter().all(|source| replaced.contains(source));
        for source in replaced {
            self.source_groups.remove(source);
            self.prepared_sources.remove(source);
            self.prepared_controls.remove(source);
            self.line_bounds.remove(source);
            self.inline_fragments.remove(source);
            self.inline_line_keys.remove(source);
            self.cluster_sources.remove(source);
            self.text_values.remove(source);
            self.password_offsets.remove(source);
            self.text_groups.remove(source);
        }
        self.text_clusters
            .retain(|cluster| !replaced.contains(&cluster.source));
        self.drop_unused_groups();
        self.shift(moved);
        let group_base = self.next_text_group;
        self.append_fresh(fresh, &entering, group_base);
        self.next_text_group = group_base.saturating_add(fresh.next_text_group);
        self.rebuild_used_fonts();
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

    fn shift(&mut self, moved: &HashMap<Id, (f32, f32)>) {
        if moved.is_empty() {
            return;
        }
        for prepared in self.prepared_groups.iter_mut().flatten() {
            if let Some(offset) = moved.get(&prepared.source) {
                prepared.translate(*offset);
            }
        }
        for (source, offset) in moved {
            if let Some(bounds) = self.line_bounds.get_mut(source) {
                translate_fragment(bounds, *offset);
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
        let mut sources_by_group: Vec<Vec<Id>> = vec![Vec::new(); fresh.prepared_groups.len()];
        for (source, group) in &fresh.source_groups {
            if replaced.contains(source) {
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
                self.prepared_sources.insert(source);
                if fresh.prepared_controls.contains(&source) {
                    self.prepared_controls.insert(source);
                }
            }
        }
        let fresh_only = |source: &Id| replaced.contains(source);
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
