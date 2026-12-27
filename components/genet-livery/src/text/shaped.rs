use std::{ops::Range, sync::Mutex};

use icu_properties::{
    CodePointMapData, CodePointSetData,
    props::{DefaultIgnorableCodePoint, GeneralCategory, GeneralCategoryGroup},
};
use parley::{
    FontData, GlyphOrientation, Layout,
    layout::{Cluster as ShapedCluster, Run},
};

use super::instances::{Axes, MadeUp, axes};
use super::metrics::around_the_middle;
use super::opportunities::Segments;

#[derive(Debug, Default)]
pub(crate) struct ShapedText {
    pub(super) runs: Vec<FontRun>,
    pub(super) clusters: Vec<Cluster>,
    pub(super) glyphs: Vec<Glyph>,
    pub(super) segments: Mutex<Segments>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct FontRun {
    pub(super) font: FontData,
    pub(super) axes: Axes,
    pub(super) made_up: MadeUp,
    pub(super) size: f32,
    pub(super) ascent: f32,
    pub(super) descent: f32,
    pub(super) leading: f32,
    pub(super) baseline_shift: f32,
    pub(super) upright: bool,
    pub(super) rtl: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Cluster {
    pub(super) start: u32,
    pub(super) end: u32,
    pub(super) advance: f32,
    pub(super) run: u32,
    first_glyph: u32,
    end_glyph: u32,
    pub(super) joined: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Glyph {
    pub(super) id: u32,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) advance: f32,
}

impl FontRun {
    fn of(run: &Run<'_, ()>, central: bool) -> Self {
        let metrics = run.metrics();
        let upright = run.orientation() == GlyphOrientation::Upright;
        let (mut ascent, mut descent) = (metrics.ascent, metrics.descent);
        let mut baseline_shift = run.baseline_shift();
        if central {
            let above = (ascent + baseline_shift).round();
            let height = if upright {
                (ascent + descent).round()
            } else {
                above + (descent - baseline_shift).round()
            };
            (ascent, descent) = around_the_middle(height);
            baseline_shift = if upright { 0.0 } else { above - ascent };
        }
        Self {
            font: run.font().clone(),
            axes: axes(run.axes()),
            made_up: MadeUp::of(run.synthesis()),
            size: run.font_size(),
            ascent,
            descent,
            leading: metrics.leading,
            baseline_shift,
            upright,
            rtl: run.is_rtl(),
        }
    }
}

impl Cluster {
    pub(super) fn text_start(&self) -> usize {
        self.start as usize
    }

    pub(super) fn text_range(&self) -> Range<usize> {
        self.start as usize..self.end as usize
    }
}

impl ShapedText {
    pub(super) fn read(layout: &Layout<()>, text: &str, central: bool) -> Self {
        let mut runs = layout
            .lines()
            .flat_map(|line| line.runs().collect::<Vec<_>>())
            .collect::<Vec<_>>();
        runs.sort_by_key(|run| run.text_range().start);
        let mut shaped = Self::default();
        for run in &runs {
            shaped.append(run, text, central);
        }
        shaped.runs.shrink_to_fit();
        shaped.clusters.shrink_to_fit();
        shaped.glyphs.shrink_to_fit();
        shaped
    }

    pub(super) fn glyphs_of(&self, cluster: &Cluster) -> &[Glyph] {
        &self.glyphs[cluster.first_glyph as usize..cluster.end_glyph as usize]
    }

    pub(super) fn bytes(&self) -> usize {
        size_of_val(self.runs.as_slice())
            + size_of_val(self.clusters.as_slice())
            + size_of_val(self.glyphs.as_slice())
    }

    fn append(&mut self, run: &Run<'_, ()>, text: &str, central: bool) {
        let font_run = FontRun::of(run, central);
        if run.is_empty() {
            return;
        }
        if self.runs.last() != Some(&font_run) {
            self.runs.push(font_run);
        }
        let index = as_u32(self.runs.len() - 1);
        let rtl = run.is_rtl();
        let clusters = run.clusters().collect::<Vec<_>>();
        let share_glyphs = |left: &ShapedCluster<'_, ()>, right: &ShapedCluster<'_, ()>| {
            let component = if rtl { left } else { right };
            component.is_ligature_continuation()
        };
        for group in clusters.chunk_by(share_glyphs) {
            self.append_group(group, index, rtl, text);
        }
    }

    fn append_group(&mut self, group: &[ShapedCluster<'_, ()>], run: u32, rtl: bool, text: &str) {
        let first_glyph = self.glyphs.len();
        let glyphs = group.iter().flat_map(ShapedCluster::glyphs);
        self.glyphs.extend(glyphs.map(|glyph| Glyph {
            id: glyph.id,
            x: glyph.x,
            y: glyph.y,
            advance: glyph.advance,
        }));
        let end_glyph = as_u32(self.glyphs.len());
        let glyphs = &mut self.glyphs[first_glyph..];
        let is_seen = |cluster: &ShapedCluster<'_, ()>| {
            !text[cluster.text_range()].chars().all(is_invisible_format)
        };
        let mut advance = 0.0;
        if group.iter().any(is_seen) {
            advance = match group {
                [cluster] => cluster.advance(),
                _ => glyphs.iter().map(|glyph| glyph.advance).sum(),
            };
        } else {
            glyphs.iter_mut().for_each(|glyph| glyph.advance = 0.0);
        }
        let starts_unit = |(index, cluster): (usize, &ShapedCluster<'_, ()>)| {
            index == 0 || !text[cluster.text_range()].chars().all(extends_a_letter)
        };
        let units = group.iter().enumerate().filter(|part| starts_unit(*part));
        let units = units.count();
        let share = advance / units as f32;
        if rtl {
            let to_the_left = advance - share;
            glyphs.iter_mut().for_each(|glyph| glyph.x -= to_the_left);
        }
        for (index, cluster) in group.iter().enumerate() {
            let range = cluster.text_range();
            let is_unit = starts_unit((index, cluster));
            self.clusters.push(Cluster {
                start: as_u32(range.start),
                end: as_u32(range.end),
                advance: if is_unit { share } else { 0.0 },
                run,
                first_glyph: if index == 0 {
                    as_u32(first_glyph)
                } else {
                    end_glyph
                },
                end_glyph,
                joined: index > 0,
            });
        }
    }
}

pub(super) fn is_invisible_format(character: char) -> bool {
    !character.is_ascii()
        && CodePointMapData::<GeneralCategory>::new().get(character) == GeneralCategory::Format
        && CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(character)
}

fn extends_a_letter(character: char) -> bool {
    let is_mark = || {
        let category = CodePointMapData::<GeneralCategory>::new().get(character);
        GeneralCategoryGroup::Mark.contains(category)
    };
    !character.is_ascii() && (is_mark() || is_invisible_format(character))
}

fn as_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}
