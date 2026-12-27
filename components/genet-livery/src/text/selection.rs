use super::*;

struct Selected<Id> {
    range: TextRange<Id>,
    parts: Vec<(Id, Range<usize>)>,
    text: String,
}

impl<Id: Copy + Eq + Hash> TextFrame<Id> {
    pub(crate) fn text_selection<F>(
        &self,
        range: TextRange<Id>,
        mut transform: F,
    ) -> Option<TextSelection<Id>>
    where
        F: FnMut(Id, Fragment) -> TextRect,
    {
        let selected = self.selected(range)?;
        let rects = self
            .selected_rects(&selected, |cluster| {
                transform(cluster.source, cluster.fragment)
            })
            .into_values()
            .flatten()
            .collect();
        let mut rects = merged_along_lines(rects);
        rects.retain(|rect| rect.width > 0.0);
        (!rects.is_empty()).then(|| TextSelection {
            range: selected.range,
            source_nodes: selected.parts.iter().map(|(source, _)| *source).collect(),
            rects,
            text: selected.text,
        })
    }

    pub(crate) fn text_rects(&self, range: TextRange<Id>) -> Vec<TextRect> {
        let Some(selected) = self.selected(range) else {
            return Vec::new();
        };
        let mut rects = self.selected_rects(&selected, |cluster| cluster.area.into());
        (selected.parts.iter())
            .filter_map(|(source, _)| rects.remove(source))
            .flat_map(merged_along_lines)
            .collect()
    }

    fn selected(&self, range: TextRange<Id>) -> Option<Selected<Id>> {
        let index_of = |node: Id| self.text_order.iter().position(|source| *source == node);
        let anchor = (index_of(range.anchor_node)?, range.anchor_offset);
        let focus = (index_of(range.focus_node)?, range.focus_offset);
        let (start, end) = (anchor.min(focus), anchor.max(focus));
        if start == end {
            return None;
        }
        let mut parts = Vec::new();
        let mut text = String::new();
        let mut previous_group = None;
        for index in start.0..=end.0 {
            let source = self.text_order[index];
            let value = self.text_values.get(&source)?;
            let shown = |offset: usize, at_end: bool| {
                let offsets = self.password_offsets.get(&source);
                offsets
                    .map_or(offset, |offsets| offsets.display_offset(offset, at_end))
                    .min(value.len())
            };
            let from = if index == start.0 {
                shown(start.1, false)
            } else {
                0
            };
            let to = if index == end.0 {
                shown(end.1, true)
            } else {
                value.len()
            };
            let Some(slice) = value.get(from..to).filter(|slice| !slice.is_empty()) else {
                continue;
            };
            let group = self.text_groups.get(&source).copied();
            if !text.is_empty() && previous_group != group {
                text.push('\n');
            }
            text.push_str(slice);
            previous_group = group;
            parts.push((source, from..to));
        }
        (!text.is_empty()).then(|| Selected {
            range: TextRange {
                anchor_node: self.text_order[start.0],
                anchor_offset: start.1,
                focus_node: self.text_order[end.0],
                focus_offset: end.1,
            },
            parts,
            text,
        })
    }

    fn selected_rects(
        &self,
        selected: &Selected<Id>,
        mut rect_of: impl FnMut(&RetainedTextCluster<Id>) -> TextRect,
    ) -> HashMap<Id, Vec<TextRect>> {
        let parts: HashMap<Id, &Range<usize>> = (selected.parts.iter())
            .map(|(source, part)| (*source, part))
            .collect();
        let mut rects = HashMap::<Id, Vec<TextRect>>::new();
        for cluster in &self.text_clusters {
            let Some(part) = parts.get(&cluster.source) else {
                continue;
            };
            let start = part.start.max(cluster.range.start);
            let end = part.end.min(cluster.range.end);
            if start >= end {
                continue;
            }
            let length = cluster.range.len() as f32;
            let share = |offset: usize| (offset - cluster.range.start) as f32 / length;
            let (left, right) = if cluster.rtl {
                (1.0 - share(end), 1.0 - share(start))
            } else {
                (share(start), share(end))
            };
            let mut rect = rect_of(cluster);
            rect.x += rect.width * left;
            rect.width *= right - left;
            if rect.height > 0.0 {
                rects.entry(cluster.source).or_default().push(rect);
            }
        }
        rects
    }
}

fn merged_along_lines(mut rects: Vec<TextRect>) -> Vec<TextRect> {
    rects.sort_by(|left, right| {
        let along = left.x.total_cmp(&right.x);
        left.y.total_cmp(&right.y).then(along)
    });
    let mut merged = Vec::<TextRect>::new();
    for rect in rects {
        if let Some(previous) = merged.last_mut()
            && (previous.y - rect.y).abs() <= 0.5
            && (previous.height - rect.height).abs() <= 0.5
            && rect.x <= previous.x + previous.width + 0.5
        {
            let right = (previous.x + previous.width).max(rect.x + rect.width);
            previous.width = right - previous.x;
            continue;
        }
        merged.push(rect);
    }
    merged
}
