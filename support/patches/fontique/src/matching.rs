// Copyright 2024 the Parley Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Implementation of the CSS font matching algorithm.

use super::face::{FaceSlope, Span};
use super::font::FontInfo;
use crate::FontStyle;
use crate::attributes::{Attributes, StyleSynthesis};
use smallvec::SmallVec;

pub(crate) const DEFAULT_OBLIQUE_ANGLE: f32 = 14.0;
const OBLIQUE_THRESHOLD: f32 = 11.0;

pub(crate) type Faces = SmallVec<[usize; 4]>;

#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Traits {
    pub(crate) width: Span,
    pub(crate) weight: Span,
    pub(crate) slope: FaceSlope,
    pub(crate) free_italic_axis: bool,
}

impl Traits {
    fn slant(&self) -> Option<Span> {
        match self.slope {
            FaceSlope::Italic => None,
            FaceSlope::Oblique(span) => Some(span),
        }
    }
}

#[derive(Copy, Clone)]
enum Search {
    Up { from: f32, to: f32 },
    Down { from: f32, above: f32 },
}

impl Search {
    fn nearest(self, span: Span) -> Option<f32> {
        match self {
            Self::Up { from, to } => {
                let value = span.low.max(from);
                (value <= span.high && value <= to).then_some(value)
            },
            Self::Down { from, above } => {
                let value = span.high.min(from);
                (value >= span.low && value > above).then_some(value)
            },
        }
    }

    fn best(self, spans: impl Iterator<Item = Span>) -> Option<f32> {
        let values = spans.filter_map(|span| self.nearest(span));
        match self {
            Self::Up { .. } => values.min_by(f32::total_cmp),
            Self::Down { .. } => values.max_by(f32::total_cmp),
        }
    }
}

const EVERY_VALUE_BELOW: f32 = f32::NEG_INFINITY;
const EVERY_VALUE_ABOVE: f32 = f32::INFINITY;

fn narrow(faces: &mut Faces, span: impl Fn(usize) -> Option<Span>, searches: &[Search]) -> bool {
    for search in searches {
        if let Some(value) = search.best(faces.iter().filter_map(|&face| span(face))) {
            faces.retain(|face| span(*face).is_some_and(|span| span.contains(value)));
            return true;
        }
    }
    false
}

fn keep_if_any(faces: &mut Faces, wanted: impl Fn(usize) -> bool) -> bool {
    let any = faces.iter().any(|&face| wanted(face));
    if any {
        faces.retain(|face| wanted(*face));
    }
    any
}

fn narrow_by_width(set: &[Traits], faces: &mut Faces, width: f32) {
    let down = Search::Down {
        from: width,
        above: EVERY_VALUE_BELOW,
    };
    let up = Search::Up {
        from: width,
        to: EVERY_VALUE_ABOVE,
    };
    let searches = if width <= 100.0 {
        [down, up]
    } else {
        [up, down]
    };
    narrow(faces, |face| Some(set[face].width), &searches);
}

fn narrow_by_weight(set: &[Traits], faces: &mut Faces, weight: f32) {
    let down = Search::Down {
        from: weight,
        above: EVERY_VALUE_BELOW,
    };
    let up = |from, to| Search::Up { from, to };
    let searches = if weight < 400.0 {
        [down, up(weight, EVERY_VALUE_ABOVE), down]
    } else if weight <= 500.0 {
        [up(weight, 500.0), down, up(500.0, EVERY_VALUE_ABOVE)]
    } else {
        [up(weight, EVERY_VALUE_ABOVE), down, down]
    };
    narrow(faces, |face| Some(set[face].weight), &searches);
}

fn narrow_by_style(set: &[Traits], faces: &mut Faces, attributes: Attributes) {
    let slant = |face: usize| set[face].slant();
    let italic = |face: usize| set[face].slope == FaceSlope::Italic;
    let upright_or_backward = Search::Down {
        from: 0.0,
        above: EVERY_VALUE_BELOW,
    };
    match attributes.style {
        FontStyle::Normal => {
            let upright_or_forward = Search::Up {
                from: 0.0,
                to: EVERY_VALUE_ABOVE,
            };
            let _ = narrow(faces, slant, &[upright_or_forward])
                || keep_if_any(faces, italic)
                || narrow(faces, slant, &[upright_or_backward]);
        },
        FontStyle::Italic => {
            if keep_if_any(faces, italic) || keep_if_any(faces, |face| set[face].free_italic_axis) {
                return;
            }
            let steep = Search::Up {
                from: OBLIQUE_THRESHOLD,
                to: EVERY_VALUE_ABOVE,
            };
            let slight = Search::Down {
                from: OBLIQUE_THRESHOLD,
                above: 0.0,
            };
            if attributes.synthesis.style == StyleSynthesis::ObliqueOnly {
                let steeper = Search::Up {
                    from: DEFAULT_OBLIQUE_ANGLE,
                    to: EVERY_VALUE_ABOVE,
                };
                let slighter = Search::Down {
                    from: DEFAULT_OBLIQUE_ANGLE,
                    above: 0.0,
                };
                narrow(faces, slant, &[upright_or_backward, slighter, steeper]);
            } else {
                narrow(faces, slant, &[steep, slight, upright_or_backward]);
            }
        },
        FontStyle::Oblique(angle) => {
            let angle = angle.unwrap_or(DEFAULT_OBLIQUE_ANGLE);
            let size = angle.abs();
            let steeper = Search::Up {
                from: size,
                to: EVERY_VALUE_ABOVE,
            };
            let slighter = Search::Down {
                from: size,
                above: 0.0,
            };
            let searches = if size >= OBLIQUE_THRESHOLD {
                [steeper, slighter, upright_or_backward]
            } else {
                [slighter, steeper, upright_or_backward]
            };
            let towards_request = |face: usize| {
                slant(face).map(|span| if angle < 0.0 { span.mirrored() } else { span })
            };
            narrow(faces, towards_request, &searches);
        },
    }
}

fn closest(set: &[Traits], attributes: Attributes, faces: &mut Faces) {
    if faces.len() > 1 {
        narrow_by_width(set, faces, attributes.width.percentage());
        narrow_by_style(set, faces, attributes);
        narrow_by_weight(set, faces, attributes.weight.value());
    }
}

pub(crate) fn match_faces(fonts: &[FontInfo], attributes: Attributes) -> Faces {
    let declared = |face: usize| fonts[face].declaration().is_some();
    let any_declared = (0..fonts.len()).any(declared);
    let traits: SmallVec<[Traits; 4]> = fonts.iter().map(FontInfo::traits).collect();
    let mut faces: Faces = (0..fonts.len())
        .filter(|&face| declared(face) == any_declared)
        .collect();
    closest(&traits, attributes, &mut faces);
    if any_declared {
        keep_composite_face(&traits, &mut faces);
    } else {
        faces.truncate(1);
    }
    faces
}

fn keep_composite_face(set: &[Traits], faces: &mut Faces) {
    if let Some(&last) = faces.last() {
        faces.retain(|face| set[*face] == set[last]);
        faces.reverse();
    }
}

#[cfg(test)]
mod tests;
