use super::*;

pub(crate) struct GeometryRange {
    pub(crate) bytes: Range<usize>,
    pub(crate) vertical: bool,
}

struct ShownRange {
    points: Vec<usize>,
    bytes: Range<usize>,
    vertical: bool,
}

impl ShownRange {
    fn on_cluster(
        &self,
        cluster: &RetainedTextCluster<impl Copy>,
        bytes: Range<usize>,
    ) -> TextRect {
        let span = &cluster.range;
        let start = self.points.partition_point(|&at| at < span.start);
        let end = self.points.partition_point(|&at| at < span.end);
        let divisions = end.saturating_sub(start).max(1) as f32;
        let from = self.points.partition_point(|&at| at < bytes.start);
        let to = self.points.partition_point(|&at| at < bytes.end);
        let share = |part: usize| (part.saturating_sub(start) as f32 / divisions).min(1.0);
        let (from, to) = if cluster.rtl {
            (1.0 - share(to), 1.0 - share(from))
        } else {
            (share(from), share(to))
        };
        let mut rect: TextRect = cluster.area.into();
        if self.vertical {
            rect.y += rect.height * from;
            rect.height *= to - from;
        } else {
            rect.x += rect.width * from;
            rect.width *= to - from;
        }
        rect
    }
}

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

    pub(crate) fn range_geometry(
        &self,
        selected: HashMap<Id, GeometryRange>,
    ) -> HashMap<Id, Vec<TextRect>> {
        let segmenter = icu_segmenter::GraphemeClusterSegmenter::new();
        let ranges: HashMap<_, _> = selected
            .into_iter()
            .filter_map(|(node, range)| {
                let shown = self.text_values.get(&node)?;
                let points: Vec<_> = segmenter.segment_str(shown).collect();
                let bytes = if range.bytes.is_empty() {
                    range.bytes
                } else {
                    let first = points
                        .partition_point(|&at| at <= range.bytes.start)
                        .saturating_sub(1);
                    let last = points.partition_point(|&at| at < range.bytes.end);
                    *points.get(first)?..*points.get(last)?
                };
                Some((
                    node,
                    ShownRange {
                        points,
                        bytes,
                        vertical: range.vertical,
                    },
                ))
            })
            .collect();
        let mut carets = HashMap::<Id, (usize, TextRect)>::new();
        let mut rects = HashMap::<Id, Vec<TextRect>>::new();
        for cluster in &self.text_clusters {
            let Some(range) = ranges.get(&cluster.source) else {
                continue;
            };
            if range.bytes.is_empty() {
                let byte = range.bytes.start;
                let at = byte.clamp(cluster.range.start, cluster.range.end);
                let distance = at.abs_diff(byte);
                let caret = carets
                    .entry(cluster.source)
                    .or_insert_with(|| (distance, range.on_cluster(cluster, at..at)));
                if distance < caret.0 {
                    *caret = (distance, range.on_cluster(cluster, at..at));
                }
                continue;
            }
            let from = range.bytes.start.max(cluster.range.start);
            let to = range.bytes.end.min(cluster.range.end);
            if from < to {
                rects
                    .entry(cluster.source)
                    .or_default()
                    .push(range.on_cluster(cluster, from..to));
            }
        }
        for (node, rects) in &mut rects {
            let vertical = ranges[node].vertical;
            let along_x = |rect: TextRect| {
                if vertical {
                    TextRect {
                        x: rect.y,
                        y: rect.x,
                        width: rect.height,
                        height: rect.width,
                    }
                } else {
                    rect
                }
            };
            *rects = merged_along_lines(std::mem::take(rects).into_iter().map(along_x).collect())
                .into_iter()
                .map(along_x)
                .collect();
        }
        rects.extend(
            carets
                .into_iter()
                .map(|(node, (_, caret))| (node, vec![caret])),
        );
        rects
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
