use super::*;
use crate::attributes::AllowedSynthesis;
use crate::{FontWeight, FontWidth};
use alloc::vec::Vec;

const REGULAR: Traits = Traits {
    width: Span {
        low: 100.0,
        high: 100.0,
    },
    weight: Span {
        low: 400.0,
        high: 400.0,
    },
    slope: FaceSlope::UPRIGHT,
    free_italic_axis: false,
};

fn weight(low: f32, high: f32) -> Traits {
    Traits {
        weight: Span::new(low, high),
        ..REGULAR
    }
}

fn width(low: f32, high: f32) -> Traits {
    Traits {
        width: Span::new(low, high),
        ..REGULAR
    }
}

fn oblique(low: f32, high: f32) -> Traits {
    Traits {
        slope: FaceSlope::Oblique(Span::new(low, high)),
        ..REGULAR
    }
}

const ITALIC: Traits = Traits {
    slope: FaceSlope::Italic,
    ..REGULAR
};

fn winners(set: &[Traits], attributes: Attributes) -> Vec<usize> {
    let mut faces = (0..set.len()).collect();
    closest(set, attributes, &mut faces);
    faces.into_vec()
}

fn prefers_in_order(attributes: Attributes, order: &[Traits]) {
    for (first, &better) in order.iter().enumerate() {
        for &worse in &order[first + 1..] {
            assert_eq!(
                winners(&[better, worse], attributes),
                [0],
                "{attributes:?}: {better:?} over {worse:?}"
            );
            assert_eq!(
                winners(&[worse, better], attributes),
                [1],
                "{attributes:?}: {better:?} over {worse:?}, declared second"
            );
        }
    }
}

fn weighing(value: f32) -> Attributes {
    Attributes {
        weight: FontWeight::new(value),
        ..Attributes::default()
    }
}

fn spanning(percentage: f32) -> Attributes {
    Attributes {
        width: FontWidth::from_percentage(percentage),
        ..Attributes::default()
    }
}

fn styled(style: FontStyle) -> Attributes {
    Attributes {
        style,
        ..Attributes::default()
    }
}

#[test]
fn weights_are_searched_in_the_order_of_the_standard() {
    prefers_in_order(
        weighing(400.0),
        &[
            weight(400.0, 400.0),
            weight(450.0, 460.0),
            weight(500.0, 500.0),
            weight(350.0, 399.0),
            weight(351.0, 398.0),
            weight(501.0, 550.0),
            weight(502.0, 560.0),
        ],
    );
    prefers_in_order(
        weighing(430.0),
        &[
            weight(420.0, 440.0),
            weight(450.0, 460.0),
            weight(500.0, 500.0),
            weight(400.0, 425.0),
            weight(350.0, 399.0),
            weight(340.0, 398.0),
            weight(501.0, 550.0),
            weight(502.0, 560.0),
        ],
    );
    prefers_in_order(
        weighing(500.0),
        &[
            weight(500.0, 500.0),
            weight(450.0, 460.0),
            weight(400.0, 400.0),
            weight(350.0, 399.0),
            weight(351.0, 398.0),
            weight(501.0, 550.0),
            weight(502.0, 560.0),
        ],
    );
    prefers_in_order(
        weighing(501.0),
        &[
            weight(501.0, 501.0),
            weight(502.0, 510.0),
            weight(503.0, 520.0),
            weight(500.0, 500.0),
            weight(450.0, 460.0),
            weight(390.0, 410.0),
            weight(300.0, 350.0),
        ],
    );
    prefers_in_order(
        weighing(399.0),
        &[
            weight(350.0, 399.0),
            weight(340.0, 360.0),
            weight(200.0, 300.0),
            weight(400.0, 400.0),
            weight(450.0, 460.0),
            weight(500.0, 501.0),
            weight(502.0, 510.0),
        ],
    );
}

#[test]
fn widths_are_searched_towards_the_narrow_side_up_to_normal() {
    prefers_in_order(
        spanning(100.0),
        &[
            width(100.0, 100.0),
            width(110.0, 120.0),
            width(115.0, 116.0),
        ],
    );
    prefers_in_order(
        spanning(110.0),
        &[
            width(110.0, 120.0),
            width(115.0, 116.0),
            width(105.0, 105.0),
            width(100.0, 100.0),
            width(50.0, 80.0),
            width(60.0, 70.0),
        ],
    );
    prefers_in_order(
        spanning(90.0),
        &[
            width(90.0, 100.0),
            width(50.0, 80.0),
            width(60.0, 70.0),
            width(110.0, 140.0),
            width(120.0, 130.0),
        ],
    );
}

#[test]
fn slants_are_searched_in_the_order_of_the_standard() {
    let backward = [oblique(-50.0, -20.0), oblique(-40.0, -30.0)];
    prefers_in_order(
        styled(FontStyle::Normal),
        &[
            REGULAR,
            oblique(10.0, 40.0),
            oblique(20.0, 30.0),
            ITALIC,
            backward[0],
            backward[1],
        ],
    );
    prefers_in_order(
        styled(FontStyle::Italic),
        &[
            ITALIC,
            oblique(20.0, 20.0),
            oblique(30.0, 60.0),
            oblique(40.0, 50.0),
            oblique(5.0, 10.0),
            oblique(5.0, 5.0),
            REGULAR,
            oblique(-60.0, -30.0),
            oblique(-50.0, -40.0),
        ],
    );
    prefers_in_order(
        styled(FontStyle::Oblique(Some(20.0))),
        &[
            oblique(20.0, 20.0),
            oblique(30.0, 60.0),
            oblique(40.0, 50.0),
            oblique(10.0, 10.0),
            REGULAR,
            backward[0],
            backward[1],
        ],
    );
    prefers_in_order(
        styled(FontStyle::Oblique(Some(10.0))),
        &[
            oblique(10.0, 10.0),
            oblique(5.0, 5.0),
            oblique(15.0, 20.0),
            oblique(30.0, 60.0),
            oblique(40.0, 50.0),
            REGULAR,
            backward[0],
            backward[1],
        ],
    );
    prefers_in_order(
        styled(FontStyle::Oblique(Some(0.0))),
        &[
            REGULAR,
            oblique(5.0, 5.0),
            oblique(15.0, 20.0),
            oblique(30.0, 60.0),
            oblique(40.0, 50.0),
            backward[0],
            backward[1],
        ],
    );
    prefers_in_order(
        styled(FontStyle::Oblique(Some(-10.0))),
        &[
            oblique(-10.0, -10.0),
            oblique(-5.0, -5.0),
            oblique(-1.0, 0.0),
            oblique(-20.0, -15.0),
            oblique(-60.0, -30.0),
            oblique(-50.0, -40.0),
            oblique(0.0, 10.0),
            oblique(40.0, 50.0),
        ],
    );
    prefers_in_order(
        styled(FontStyle::Oblique(Some(-20.0))),
        &[
            oblique(-20.0, -20.0),
            oblique(-60.0, -40.0),
            oblique(-10.0, -10.0),
            REGULAR,
            oblique(30.0, 60.0),
            oblique(40.0, 50.0),
        ],
    );
}

#[test]
fn oblique_text_takes_an_italic_face_last() {
    for angle in [-21.0, -10.0, 0.0, 10.0, 14.0, 20.0] {
        for other in [
            REGULAR,
            oblique(-50.0, -20.0),
            oblique(5.0, 5.0),
            oblique(40.0, 50.0),
        ] {
            prefers_in_order(styled(FontStyle::Oblique(Some(angle))), &[other, ITALIC]);
        }
    }
}

#[test]
fn italic_text_leaves_slanted_faces_alone_when_only_oblique_may_be_synthesized() {
    let request = Attributes {
        synthesis: AllowedSynthesis {
            style: StyleSynthesis::ObliqueOnly,
            ..AllowedSynthesis::default()
        },
        ..styled(FontStyle::Italic)
    };
    prefers_in_order(request, &[ITALIC, REGULAR, oblique(14.0, 14.0)]);
    let bold = Traits {
        weight: Span::at(700.0),
        ..oblique(5.0, 14.0)
    };
    prefers_in_order(request, &[oblique(14.0, 30.0), bold]);
}

#[test]
fn width_outranks_style_and_style_outranks_weight() {
    let request = Attributes {
        width: FontWidth::from_percentage(125.0),
        weight: FontWeight::new(350.0),
        style: FontStyle::Italic,
        ..Attributes::default()
    };
    let wide = width(125.0, 125.0);
    let light_italic = Traits {
        weight: Span::at(350.0),
        ..ITALIC
    };
    prefers_in_order(request, &[wide, light_italic]);
    prefers_in_order(request, &[ITALIC, weight(350.0, 350.0)]);
}

#[test]
fn faces_that_match_equally_well_all_stay() {
    let set = [REGULAR, weight(700.0, 700.0), REGULAR, weight(300.0, 400.0)];
    assert_eq!(winners(&set, Attributes::default()), [0, 2, 3]);
    let mut faces: Faces = [0, 2].into_iter().collect();
    keep_composite_face(&set, &mut faces);
    assert_eq!(faces.as_slice(), [2, 0]);
    let mut faces: Faces = [0, 2, 3].into_iter().collect();
    keep_composite_face(&set, &mut faces);
    assert_eq!(faces.as_slice(), [3]);
}

#[test]
fn coverage_joins_overlapping_and_adjacent_ranges() {
    let coverage = crate::Coverage::new([(0x61, 0x7a), (0x41, 0x50), (0x51, 0x5a), (0x58, 0x5b)]);
    assert_eq!(coverage.ranges(), [(0x41, 0x5b), (0x61, 0x7a)]);
    for inside in ['A', 'P', 'Q', '[', 'a', 'z'] {
        assert!(coverage.contains(inside), "{inside}");
    }
    for outside in ['@', '\\', '`', '{', '\u{10ffff}'] {
        assert!(!coverage.contains(outside), "{outside}");
    }
    assert!(!crate::Coverage::new([]).contains('a'));
}
