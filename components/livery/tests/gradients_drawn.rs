use livery::values::{ComputedColor, DrawnGradient, Gradient, GradientRay, RampStop};

fn drawn(value: &str, width: f32, height: f32) -> DrawnGradient {
    value
        .parse::<Gradient<ComputedColor>>()
        .unwrap()
        .drawn(16.0, width, height)
        .unwrap()
}

fn ramp(value: &str, width: f32, height: f32) -> (GradientRay, bool, Vec<RampStop>) {
    match drawn(value, width, height) {
        DrawnGradient::Ramp {
            ray,
            repeats,
            stops,
        } => (ray, repeats, stops),
        solid => panic!("{value} is {solid:?}"),
    }
}

fn near(left: f32, right: f32) -> bool {
    (left - right).abs() < 0.002 * right.abs().max(1.0)
}

fn all_near(left: &[f32], right: &[f32]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(left, right)| near(*left, *right))
}

fn offsets(stops: &[RampStop]) -> Vec<f32> {
    stops.iter().map(|stop| stop.offset).collect()
}

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

#[test]
fn a_line_runs_between_the_corners_it_names() {
    let line = |value: &str| match ramp(value, 200.0, 100.0).0 {
        GradientRay::Line { from, to } => [from[0], from[1], to[0], to[1]],
        ray => panic!("{ray:?}"),
    };
    assert!(all_near(
        &line("linear-gradient(red, blue)"),
        &[100.0, 0.0, 100.0, 100.0]
    ));
    assert!(all_near(
        &line("linear-gradient(90deg, red, blue)"),
        &[0.0, 50.0, 200.0, 50.0]
    ));
    assert!(all_near(
        &line("linear-gradient(to left, red, blue)"),
        &[200.0, 50.0, 0.0, 50.0]
    ));
    assert!(all_near(
        &line("linear-gradient(to right bottom, red, blue)"),
        &[60.0, -30.0, 140.0, 130.0]
    ));
    assert!(all_near(
        &line("linear-gradient(90deg, red 50px, blue 150px)"),
        &[50.0, 50.0, 150.0, 50.0]
    ));
}

#[test]
fn stops_without_a_place_share_the_gap_and_none_goes_back() {
    let places = |value: &str| offsets(&ramp(value, 100.0, 100.0).2);
    assert!(all_near(
        &places("linear-gradient(red, green, blue, white)"),
        &[0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0]
    ));
    assert!(all_near(
        &places("linear-gradient(red, green 60%, blue 20%, white)"),
        &[0.0, 0.6, 0.6, 1.0]
    ));
    assert!(all_near(
        &places("linear-gradient(red 20% 40%, blue 60% 120%)"),
        &[0.0, 0.2, 0.4, 1.0]
    ));
}

#[test]
fn a_hint_moves_the_middle_color() {
    let (_, _, stops) = ramp("linear-gradient(red, 25%, blue)", 100.0, 100.0);
    let middle = stops.iter().find(|stop| near(stop.offset, 0.25)).unwrap();
    assert!(all_near(&middle.color, &[0.5, 0.0, 0.5, 1.0]), "{middle:?}");
    let hard = |value: &str| {
        let (_, _, stops) = ramp(value, 100.0, 100.0);
        stops[stops.len() / 2].color
    };
    assert_eq!(hard("linear-gradient(red, 0%, blue)"), BLUE);
    assert_eq!(hard("linear-gradient(red, 100%, blue)"), RED);
}

#[test]
fn other_color_spaces_are_drawn_through_colors_between() {
    let (_, _, stops) = ramp("linear-gradient(in hsl, red, blue)", 100.0, 100.0);
    let middle = stops.iter().find(|stop| near(stop.offset, 0.5)).unwrap();
    assert!(all_near(&middle.color, &[1.0, 0.0, 1.0, 1.0]), "{middle:?}");
    let (_, _, stops) = ramp(
        "linear-gradient(in hsl longer hue, red, blue)",
        100.0,
        100.0,
    );
    let middle = stops.iter().find(|stop| near(stop.offset, 0.5)).unwrap();
    assert!(all_near(&middle.color, &[0.0, 1.0, 0.0, 1.0]), "{middle:?}");
    assert_eq!(
        ramp("linear-gradient(red, transparent)", 100.0, 100.0)
            .2
            .len(),
        2
    );
}

#[test]
fn stops_at_one_place_make_a_hard_edge_there() {
    let (ray, _, stops) = ramp("linear-gradient(90deg, red 30px, blue 30px)", 100.0, 100.0);
    let GradientRay::Line { from, to } = ray else {
        panic!("{ray:?}");
    };
    assert!(from[0] < 30.0 && to[0] > 30.0, "{ray:?}");
    assert_eq!((stops[0].color, stops[stops.len() - 1].color), (RED, BLUE));
    let (ray, _, stops) = ramp(
        "linear-gradient(90deg, red, blue 70px, red 0)",
        100.0,
        100.0,
    );
    let GradientRay::Line { to, .. } = ray else {
        panic!("{ray:?}");
    };
    assert!(to[0] > 70.0, "{ray:?}");
    let ends: Vec<_> = stops[stops.len() - 3..]
        .iter()
        .map(|stop| stop.color)
        .collect();
    assert_eq!(ends, [BLUE, RED, RED]);
    assert_eq!(
        drawn(
            "repeating-linear-gradient(red 30px, blue 30px)",
            100.0,
            100.0
        ),
        DrawnGradient::Solid([0.5, 0.0, 0.5, 1.0])
    );
}

#[test]
fn rings_reach_the_sides_or_corners() {
    let radii = |value: &str| match ramp(value, 200.0, 100.0).0 {
        GradientRay::Ring { radii, .. } => radii,
        ray => panic!("{ray:?}"),
    };
    let root = std::f32::consts::SQRT_2;
    for (value, expected) in [
        ("radial-gradient(red, blue)", [100.0 * root, 50.0 * root]),
        ("radial-gradient(closest-side, red, blue)", [100.0, 50.0]),
        (
            "radial-gradient(circle closest-side, red, blue)",
            [50.0, 50.0],
        ),
        (
            "radial-gradient(circle farthest-side at 20px 50px, red, blue)",
            [180.0, 180.0],
        ),
        (
            "radial-gradient(circle closest-corner at 30px 40px, red, blue)",
            [50.0, 50.0],
        ),
        ("radial-gradient(20px 10px, red, blue)", [20.0, 10.0]),
        ("radial-gradient(50px, red, blue 200%)", [100.0, 100.0]),
    ] {
        assert!(
            all_near(&radii(value), &expected),
            "{value}: {:?}",
            radii(value)
        );
    }
}

#[test]
fn a_ring_begins_at_its_center_whatever_its_stops_say() {
    let (_, _, stops) = ramp(
        "radial-gradient(100px, red -100px, blue 100px)",
        200.0,
        200.0,
    );
    assert!(
        all_near(&stops[0].color, &[0.5, 0.0, 0.5, 1.0]),
        "{stops:?}"
    );
    assert_eq!(
        drawn(
            "radial-gradient(100px, red -100px, blue -50px)",
            200.0,
            200.0
        ),
        DrawnGradient::Solid(BLUE)
    );
    let (ray, repeats, stops) = ramp(
        "repeating-radial-gradient(100px, red 10px, blue 30px)",
        200.0,
        200.0,
    );
    assert!(repeats);
    assert_eq!(
        ray,
        GradientRay::Ring {
            center: [100.0, 100.0],
            radii: [20.0, 20.0]
        }
    );
    assert!(
        all_near(&offsets(&stops), &[0.0, 0.5, 0.5, 1.0]),
        "{stops:?}"
    );
    assert!(
        all_near(&stops[0].color, &[0.5, 0.0, 0.5, 1.0]),
        "{stops:?}"
    );
    assert_eq!((stops[1].color, stops[2].color), (BLUE, RED));
}

#[test]
fn a_turn_covers_the_whole_circle_once() {
    let (ray, repeats, stops) = ramp("conic-gradient(from 90deg, red, blue)", 200.0, 100.0);
    assert_eq!(
        ray,
        GradientRay::Turn {
            center: [100.0, 50.0],
            from_degrees: 90.0
        }
    );
    assert!(!repeats);
    assert!(all_near(&offsets(&stops), &[0.0, 1.0]));
    let (_, repeats, stops) = ramp(
        "repeating-conic-gradient(red 0 25%, blue 0 50%)",
        100.0,
        100.0,
    );
    assert!(!repeats);
    assert!(
        all_near(
            &offsets(&stops),
            &[0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0, 1.0]
        ),
        "{stops:?}"
    );
    let (_, _, stops) = ramp("conic-gradient(red -180deg, blue 180deg)", 100.0, 100.0);
    assert!(
        all_near(&stops[0].color, &[0.5, 0.0, 0.5, 1.0]),
        "{stops:?}"
    );
}
