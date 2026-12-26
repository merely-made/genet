use std::sync::{Mutex, PoisonError};

use icu_properties::{props::Script, script::ScriptWithExtensions};
use kurbo::{Affine, PathEl, Point, Rect};

use super::shadows::Shades;
use super::*;

const FIRST_CJK: char = '\u{1100}';
const STEP: f64 = 0.1;

/// The shapes of letters, by the font they are painted with, and the shadows they have cast.
#[derive(Clone, Debug, Default)]
pub(crate) struct Letters {
    outlines: Arc<Mutex<Outlines>>,
    pub(super) shades: Arc<Mutex<Shades>>,
}

#[derive(Debug, Default)]
struct Outlines {
    drawn: genet_fonts::GlyphOutlines,
    faces: HashMap<FontInstanceKey, Face>,
}

#[derive(Debug)]
struct Face {
    font: genet_fonts::RunFont,
    extents: HashMap<u32, Option<Rect>>,
}

/// The letters of a run, and how they get into the space its lines are drawn in.
#[derive(Clone, Copy)]
pub(super) struct Ink<'a> {
    pub(super) run: &'a TextRunItem,
    pub(super) made_up: MadeUp,
    pub(super) place: Affine,
}

impl Letters {
    pub(super) fn learn(
        &self,
        key: FontInstanceKey,
        font: &parley::FontData,
        axes: &[([u8; 4], f32)],
    ) {
        let mut known = self.outlines.lock().unwrap_or_else(PoisonError::into_inner);
        known.faces.entry(key).or_insert_with(|| Face {
            font: genet_fonts::RunFont::at(font.clone(), 1.0, axes),
            extents: HashMap::new(),
        });
    }

    pub(crate) fn glyph(
        &self,
        font: FontInstanceKey,
        size: f32,
        glyph: u32,
    ) -> Option<genet_fonts::GlyphOutline> {
        let mut known = self.outlines.lock().unwrap_or_else(PoisonError::into_inner);
        let Outlines { drawn, faces } = &mut *known;
        let mut outline = drawn.glyph(&faces.get(&font)?.font, glyph)?;
        outline.scale *= f64::from(size);
        Some(outline)
    }

    /// From where to where each letter reaches into the band between `top` and `bottom`, in the
    /// order of the line.
    pub(super) fn across(&self, ink: &Ink<'_>, top: f32, bottom: f32) -> Vec<(f32, f32)> {
        let (top, bottom) = (f64::from(top), f64::from(bottom));
        let mut known = self.outlines.lock().unwrap_or_else(PoisonError::into_inner);
        let Outlines { drawn, faces } = &mut *known;
        let Some(face) = faces.get_mut(&ink.run.font_instance) else {
            return Vec::new();
        };
        let (lean, thicker) = ink.made_up.reach(ink.run);
        let place = ink.place * lean;
        let size = f64::from(ink.run.font_size);
        let mut crossed = Vec::new();
        for glyph in &ink.run.glyphs {
            let extent = face.extents.entry(glyph.index).or_insert_with(|| {
                let outline = drawn.glyph(&face.font, glyph.index)?;
                Some(outline.path.control_box().scale_from_origin(outline.scale))
            });
            let Some(extent) = *extent else {
                continue;
            };
            let at = (f64::from(glyph.point.x), f64::from(glyph.point.y));
            let place = place * Affine::translate(at) * Affine::scale(size);
            let around = place.transform_rect_bbox(extent);
            if around.y1 <= top || around.y0 >= bottom {
                continue;
            }
            let Some(outline) = drawn.glyph(&face.font, glyph.index) else {
                continue;
            };
            let path = place * Affine::scale(outline.scale) * &*outline.path;
            if let Some((from, to)) = within(path, top, bottom) {
                crossed.push((from as f32, to as f32 + thicker));
            }
        }
        crossed.sort_by(|one, other| one.0.total_cmp(&other.0));
        crossed
    }
}

/// Whether a character belongs to a script whose letters fill the space a line runs in.
pub(super) fn is_cjk(letter: char) -> bool {
    const SCRIPTS: [Script; 5] = [
        Script::Han,
        Script::Hiragana,
        Script::Katakana,
        Script::Bopomofo,
        Script::Hangul,
    ];
    let scripts = ScriptWithExtensions::new();
    letter >= FIRST_CJK
        && SCRIPTS
            .iter()
            .any(|script| scripts.has_script(letter, *script))
}

fn within(path: impl IntoIterator<Item = PathEl>, top: f64, bottom: f64) -> Option<(f64, f64)> {
    let (mut least, mut most) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut edge = |from: Point, to: Point| {
        let (upper, lower) = if from.y <= to.y {
            (from, to)
        } else {
            (to, from)
        };
        if lower.y <= top || upper.y >= bottom {
            return;
        }
        let height = lower.y - upper.y;
        let at = |y: f64| match height > 0.0 {
            true => {
                upper
                    .lerp(lower, ((y - upper.y) / height).clamp(0.0, 1.0))
                    .x
            },
            false => upper.x,
        };
        for x in [
            at(top),
            at(bottom),
            if height > 0.0 { at(top) } else { lower.x },
        ] {
            least = least.min(x);
            most = most.max(x);
        }
    };
    let (mut first, mut last) = (Point::ZERO, Point::ZERO);
    kurbo::flatten(path, STEP, |step| match step {
        PathEl::MoveTo(to) => (first, last) = (to, to),
        PathEl::LineTo(to) => {
            edge(last, to);
            last = to;
        },
        PathEl::ClosePath => {
            edge(last, first);
            last = first;
        },
        PathEl::QuadTo(..) | PathEl::CurveTo(..) => {},
    });
    (least <= most).then_some((least, most))
}

impl TextSystem {
    pub(crate) fn letters(&self) -> Letters {
        self.letters.clone()
    }
}

impl<Id: Copy + Eq + Hash> TextFrame<Id> {
    pub(crate) fn peek(
        &self,
        source: Id,
        decorators: &Decorators<'_, Id>,
        commands: &mut Vec<PaintCmd>,
    ) -> bool {
        if let Some(group) = self.source_groups.get(&source) {
            for prepared in &self.prepared_groups[*group] {
                if prepared.source == source {
                    prepared.clone().emit(decorators, commands);
                }
            }
        }
        self.prepared_sources.contains(&source)
    }
}

#[cfg(test)]
mod tests {
    use super::is_cjk;

    #[test]
    fn letters_and_marks_of_east_asia_are_told_from_others() {
        for letter in [
            '\u{4e2d}', '\u{3042}', '\u{30a2}', '\u{3105}', '\u{d55c}', '\u{3001}',
        ] {
            assert!(is_cjk(letter), "{letter}");
        }
        for letter in [
            'a',
            '\u{b7}',
            '\u{2014}',
            '\u{13a0}',
            '\u{a000}',
            '\u{1f600}',
        ] {
            assert!(!is_cjk(letter), "{letter}");
        }
    }
}
